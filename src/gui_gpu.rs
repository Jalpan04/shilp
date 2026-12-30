use crate::stdlib::next_handle;
use crate::vm_ast::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use tao::dpi::LogicalSize;
use tao::event::{Event, KeyEvent, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::platform::windows::WindowExtWindows;
use tao::window::{Window, WindowBuilder};
use windows::core::PCSTR;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Gdi::{
    GetDC, ReleaseDC, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, SRCCOPY,
};

struct WinState {
    event_loop: EventLoop<()>,
    window: Window,
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    keys: HashSet<String>,
    mouse_x: f64,
    mouse_y: f64,
    closed: bool,
}

unsafe impl Send for WinState {}

struct GpuShader {
    #[allow(dead_code)]
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    cs: ID3D11ComputeShader,
}

struct GpuBuf {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    buf: ID3D11Buffer,
    uav: ID3D11UnorderedAccessView,
    len: usize,
}

unsafe impl Send for GpuShader {}
unsafe impl Send for GpuBuf {}

fn wins() -> &'static Mutex<HashMap<u64, WinState>> {
    static S: OnceLock<Mutex<HashMap<u64, WinState>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn gpu_ctx() -> &'static Mutex<Option<(ID3D11Device, ID3D11DeviceContext)>> {
    static S: OnceLock<Mutex<Option<(ID3D11Device, ID3D11DeviceContext)>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

fn gpu_shaders() -> &'static Mutex<HashMap<u64, GpuShader>> {
    static S: OnceLock<Mutex<HashMap<u64, GpuShader>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn gpu_bufs() -> &'static Mutex<HashMap<u64, GpuBuf>> {
    static S: OnceLock<Mutex<HashMap<u64, GpuBuf>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_or_init_d3d11() -> Result<(ID3D11Device, ID3D11DeviceContext), String> {
    let mut guard = gpu_ctx().lock().unwrap();
    if let Some((dev, ctx)) = guard.as_ref() {
        return Ok((dev.clone(), ctx.clone()));
    }
    unsafe {
        let mut dev: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .map_err(|e| format!("D3D11CreateDevice failed: {}", e))?;
        let pair = (dev.ok_or("No D3D11 device")?, ctx.ok_or("No D3D11 context")?);
        *guard = Some(pair.clone());
        Ok(pair)
    }
}

fn parse_color_u32(hex: &str) -> u32 {
    let h = hex.trim_start_matches('#');
    let r = u32::from_str_radix(h.get(0..2).unwrap_or("ff"), 16).unwrap_or(255);
    let g = u32::from_str_radix(h.get(2..4).unwrap_or("ff"), 16).unwrap_or(255);
    let b = u32::from_str_radix(h.get(4..6).unwrap_or("ff"), 16).unwrap_or(255);
    (0xff << 24) | (r << 16) | (g << 8) | b
}

pub fn call_gui_gpu(name: &str, args: Vec<Value>) -> Option<Result<Value, String>> {
    match name {
        "win_open" => Some((|| {
            let title = args.first().map(|v| v.display()).unwrap_or_else(|| "Shilp Window".into());
            let w = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(800);
            let h = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(600);
            let event_loop = EventLoop::new();
            let window = WindowBuilder::new()
                .with_title(title)
                .with_inner_size(LogicalSize::new(w as f64, h as f64))
                .build(&event_loop)
                .map_err(|e| format!("win_open: {}", e))?;
            let id = next_handle();
            wins().lock().unwrap().insert(
                id,
                WinState {
                    event_loop,
                    window,
                    width: w,
                    height: h,
                    pixels: vec![0xff141414; (w * h) as usize],
                    keys: HashSet::new(),
                    mouse_x: 0.0,
                    mouse_y: 0.0,
                    closed: false,
                },
            );
            Ok(Value::Handle(id))
        })()),
        "win_poll" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("win_poll expects Handle".into()); };
            let mut map = wins().lock().unwrap();
            let ws = map.get_mut(id).ok_or("Invalid window handle")?;
            if ws.closed {
                return Ok(Value::Bool(false));
            }
            let keys = &mut ws.keys;
            let mx = &mut ws.mouse_x;
            let my = &mut ws.mouse_y;
            let closed = &mut ws.closed;
            ws.event_loop.run_return(|ev, _, control_flow| {
                *control_flow = ControlFlow::Poll;
                match ev {
                    Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                        *closed = true;
                        *control_flow = ControlFlow::Exit;
                    }
                    Event::WindowEvent { event: WindowEvent::CursorMoved { position, .. }, .. } => {
                        *mx = position.x;
                        *my = position.y;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::KeyboardInput { event: KeyEvent { logical_key, state, .. }, .. },
                        ..
                    } => {
                        let kstr = format!("{:?}", logical_key);
                        match state {
                            tao::event::ElementState::Pressed => { keys.insert(kstr); }
                            tao::event::ElementState::Released => { keys.remove(&kstr); }
                            _ => {}
                        }
                    }
                    Event::MainEventsCleared => {
                        *control_flow = ControlFlow::Exit;
                    }
                    _ => {}
                }
            });
            Ok(Value::Bool(!ws.closed))
        })()),
        "win_clear" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("win_clear expects Handle".into()); };
            let col = parse_color_u32(&args.get(1).map(|v| v.display()).unwrap_or_else(|| "#000000".into()));
            let mut map = wins().lock().unwrap();
            let ws = map.get_mut(id).ok_or("Invalid window handle")?;
            ws.pixels.fill(col);
            Ok(Value::Null)
        })()),
        "win_rect" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("win_rect expects Handle".into()); };
            let rx = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(0);
            let ry = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(0);
            let rw = args.get(3).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(10);
            let rh = args.get(4).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(10);
            let col = parse_color_u32(&args.get(5).map(|v| v.display()).unwrap_or_else(|| "#ffffff".into()));
            let mut map = wins().lock().unwrap();
            let ws = map.get_mut(id).ok_or("Invalid window handle")?;
            let (w, h) = (ws.width as i32, ws.height as i32);
            for y in ry.max(0)..(ry + rh).min(h) {
                for x in rx.max(0)..(rx + rw).min(w) {
                    ws.pixels[(y * w + x) as usize] = col;
                }
            }
            Ok(Value::Null)
        })()),
        "win_line" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("win_line expects Handle".into()); };
            let x1 = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let y1 = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let x2 = args.get(3).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let y2 = args.get(4).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let col = parse_color_u32(&args.get(5).map(|v| v.display()).unwrap_or_else(|| "#ffffff".into()));
            let mut map = wins().lock().unwrap();
            let ws = map.get_mut(id).ok_or("Invalid window handle")?;
            let steps = (x2 - x1).hypot(y2 - y1).ceil().max(1.0) as i32;
            let (w, h) = (ws.width as i32, ws.height as i32);
            for i in 0..=steps {
                let t = i as f64 / steps as f64;
                let px = (x1 + (x2 - x1) * t).round() as i32;
                let py = (y1 + (y2 - y1) * t).round() as i32;
                if px >= 0 && px < w && py >= 0 && py < h {
                    ws.pixels[(py * w + px) as usize] = col;
                }
            }
            Ok(Value::Null)
        })()),
        "win_circle" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("win_circle expects Handle".into()); };
            let cx = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(0);
            let cy = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(0);
            let rad = args.get(3).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(10);
            let col = parse_color_u32(&args.get(4).map(|v| v.display()).unwrap_or_else(|| "#ffffff".into()));
            let mut map = wins().lock().unwrap();
            let ws = map.get_mut(id).ok_or("Invalid window handle")?;
            let (w, h) = (ws.width as i32, ws.height as i32);
            for y in (cy - rad).max(0)..=(cy + rad).min(h - 1) {
                for x in (cx - rad).max(0)..=(cx + rad).min(w - 1) {
                    if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= rad * rad {
                        ws.pixels[(y * w + x) as usize] = col;
                    }
                }
            }
            Ok(Value::Null)
        })()),
        "win_present" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("win_present expects Handle".into()); };
            let map = wins().lock().unwrap();
            let ws = map.get(id).ok_or("Invalid window handle")?;
            let hwnd = HWND(ws.window.hwnd() as *mut _);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: ws.width as i32,
                    biHeight: -(ws.height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            unsafe {
                let hdc = GetDC(Some(hwnd));
                StretchDIBits(
                    hdc,
                    0, 0, ws.width as i32, ws.height as i32,
                    0, 0, ws.width as i32, ws.height as i32,
                    Some(ws.pixels.as_ptr() as *const _),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
                ReleaseDC(Some(hwnd), hdc);
            }
            Ok(Value::Null)
        })()),
        "key_down" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("key_down expects Handle".into()); };
            let k = args.get(1).map(|v| v.display()).unwrap_or_default();
            let map = wins().lock().unwrap();
            let ws = map.get(id).ok_or("Invalid window handle")?;
            Ok(Value::Bool(ws.keys.iter().any(|x| x.contains(&k))))
        })()),
        "mouse_pos" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("mouse_pos expects Handle".into()); };
            let map = wins().lock().unwrap();
            let ws = map.get(id).ok_or("Invalid window handle")?;
            Ok(Value::List(Rc::new(RefCell::new(vec![Value::Num(ws.mouse_x), Value::Num(ws.mouse_y)]))))
        })()),
        "gpu_compile" => Some((|| {
            let src = args.first().map(|v| v.display()).unwrap_or_default();
            let entry = args.get(1).map(|v| v.display()).unwrap_or_else(|| "main".into());
            let (dev, ctx) = get_or_init_d3d11()?;
            let entry_c = std::ffi::CString::new(entry).map_err(|e| e.to_string())?;
            let target_c = std::ffi::CString::new("cs_5_0").unwrap();
            unsafe {
                let mut blob = None;
                let mut err_blob = None;
                let hr = D3DCompile(
                    src.as_ptr() as *const _,
                    src.len(),
                    PCSTR::null(),
                    None,
                    None,
                    PCSTR(entry_c.as_ptr() as *const _),
                    PCSTR(target_c.as_ptr() as *const _),
                    0,
                    0,
                    &mut blob,
                    Some(&mut err_blob),
                );
                if let Err(e) = hr {
                    let msg = err_blob
                        .map(|eb| {
                            let ptr = eb.GetBufferPointer() as *const u8;
                            let sz = eb.GetBufferSize();
                            String::from_utf8_lossy(std::slice::from_raw_parts(ptr, sz)).to_string()
                        })
                        .unwrap_or_else(|| e.to_string());
                    return Err(format!("HLSL compile error: {}", msg));
                }
                let code = blob.ok_or("Missing compiled shader blob")?;
                let slice = std::slice::from_raw_parts(code.GetBufferPointer() as *const u8, code.GetBufferSize());
                let mut cs = None;
                dev.CreateComputeShader(slice, None, Some(&mut cs)).map_err(|e| format!("CreateComputeShader: {}", e))?;
                let id = next_handle();
                gpu_shaders().lock().unwrap().insert(id, GpuShader { device: dev, ctx, cs: cs.ok_or("No CS")? });
                Ok(Value::Handle(id))
            }
        })()),
        "gpu_buffer" => Some((|| {
            let Some(Value::List(l)) = args.first() else { return Err("gpu_buffer expects List<Num>".into()); };
            let data: Vec<f32> = l.borrow().iter().map(|v| if let Value::Num(n) = v { *n as f32 } else { 0.0 }).collect();
            let len = data.len().max(1);
            let (dev, ctx) = get_or_init_d3d11()?;
            unsafe {
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: (len * 4) as u32,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                    MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
                    StructureByteStride: 4,
                    ..Default::default()
                };
                let init = D3D11_SUBRESOURCE_DATA {
                    pSysMem: if data.is_empty() { std::ptr::null() } else { data.as_ptr() as *const _ },
                    ..Default::default()
                };
                let mut buf = None;
                dev.CreateBuffer(&desc, if data.is_empty() { None } else { Some(&init) }, Some(&mut buf))
                    .map_err(|e| format!("CreateBuffer: {}", e))?;
                let buf = buf.ok_or("No buffer")?;
                let uav_desc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
                    Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_UNKNOWN,
                    ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
                    Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Buffer: D3D11_BUFFER_UAV { FirstElement: 0, NumElements: len as u32, Flags: 0 },
                    },
                };
                let mut uav = None;
                dev.CreateUnorderedAccessView(&buf, Some(&uav_desc), Some(&mut uav))
                    .map_err(|e| format!("CreateUAV: {}", e))?;
                let id = next_handle();
                gpu_bufs().lock().unwrap().insert(id, GpuBuf { device: dev, ctx, buf, uav: uav.ok_or("No UAV")?, len });
                Ok(Value::Handle(id))
            }
        })()),
        "gpu_dispatch" => Some((|| {
            let Some(Value::Handle(sid)) = args.first() else { return Err("gpu_dispatch expects shader Handle".into()); };
            let Some(Value::List(blist)) = args.get(1) else { return Err("gpu_dispatch expects buffer list".into()); };
            let gx = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(1);
            let gy = args.get(3).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(1);
            let gz = args.get(4).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(1);

            let smap = gpu_shaders().lock().unwrap();
            let sh = smap.get(sid).ok_or("Invalid shader handle")?;
            let bmap = gpu_bufs().lock().unwrap();
            let mut uavs: Vec<Option<ID3D11UnorderedAccessView>> = Vec::new();
            for bv in blist.borrow().iter() {
                if let Value::Handle(bid) = bv {
                    let b = bmap.get(bid).ok_or("Invalid buffer handle")?;
                    uavs.push(Some(b.uav.clone()));
                }
            }
            unsafe {
                sh.ctx.CSSetShader(&sh.cs, None);
                sh.ctx.CSSetUnorderedAccessViews(0, uavs.len() as u32, Some(uavs.as_ptr()), None);
                sh.ctx.Dispatch(gx, gy, gz);
                let empty: Vec<Option<ID3D11UnorderedAccessView>> = vec![None; uavs.len()];
                sh.ctx.CSSetUnorderedAccessViews(0, empty.len() as u32, Some(empty.as_ptr()), None);
                sh.ctx.Flush();
            }
            Ok(Value::Null)
        })()),
        "gpu_read" => Some((|| {
            let Some(Value::Handle(bid)) = args.first() else { return Err("gpu_read expects buffer Handle".into()); };
            let bmap = gpu_bufs().lock().unwrap();
            let b = bmap.get(bid).ok_or("Invalid buffer handle")?;
            unsafe {
                let desc = D3D11_BUFFER_DESC {
                    ByteWidth: (b.len * 4) as u32,
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                };
                let mut staging = None;
                b.device.CreateBuffer(&desc, None, Some(&mut staging)).map_err(|e| format!("Staging: {}", e))?;
                let staging = staging.ok_or("No staging")?;
                b.ctx.CopyResource(&staging, &b.buf);
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                b.ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| format!("Map: {}", e))?;
                let slice = std::slice::from_raw_parts(mapped.pData as *const f32, b.len);
                let out: Vec<Value> = slice.iter().map(|&f| Value::Num(f as f64)).collect();
                b.ctx.Unmap(&staging, 0);
                Ok(Value::List(Rc::new(RefCell::new(out))))
            }
        })()),
        _ => None,
    }
}
