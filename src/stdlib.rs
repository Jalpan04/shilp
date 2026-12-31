use crate::ast::{Building, Door, DoorPlacement, Level, Room, Site, WallSegment, Window};
use crate::vm_ast::Value;
use flate2::read::{DeflateDecoder, GzDecoder};
use flate2::write::{DeflateEncoder, GzEncoder};
use flate2::{Compression, Crc};
use image::{DynamicImage, GenericImageView, ImageBuffer, Rgba};
use libloading::Library;
use regex::Regex;
use rusqlite::{types::ValueRef, Connection};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, UdpSocket};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

pub fn next_handle() -> u64 {
    NEXT_HANDLE.fetch_add(1, Ordering::Relaxed)
}

lazy_static_stores!();

macro_rules! lazy_static_stores {
    () => {
        use std::sync::OnceLock;
        fn dbs() -> &'static Mutex<HashMap<u64, Connection>> {
            static S: OnceLock<Mutex<HashMap<u64, Connection>>> = OnceLock::new();
            S.get_or_init(|| Mutex::new(HashMap::new()))
        }
        fn udps() -> &'static Mutex<HashMap<u64, UdpSocket>> {
            static S: OnceLock<Mutex<HashMap<u64, UdpSocket>>> = OnceLock::new();
            S.get_or_init(|| Mutex::new(HashMap::new()))
        }
        fn wss() -> &'static Mutex<HashMap<u64, TcpStream>> {
            static S: OnceLock<Mutex<HashMap<u64, TcpStream>>> = OnceLock::new();
            S.get_or_init(|| Mutex::new(HashMap::new()))
        }
        fn imgs() -> &'static Mutex<HashMap<u64, DynamicImage>> {
            static S: OnceLock<Mutex<HashMap<u64, DynamicImage>>> = OnceLock::new();
            S.get_or_init(|| Mutex::new(HashMap::new()))
        }
        fn libs() -> &'static Mutex<HashMap<u64, Library>> {
            static S: OnceLock<Mutex<HashMap<u64, Library>>> = OnceLock::new();
            S.get_or_init(|| Mutex::new(HashMap::new()))
        }
        fn archs() -> &'static Mutex<HashMap<u64, Building>> {
            static S: OnceLock<Mutex<HashMap<u64, Building>>> = OnceLock::new();
            S.get_or_init(|| Mutex::new(HashMap::new()))
        }
    };
}
use lazy_static_stores;

fn to_bytes(v: &Value) -> Vec<u8> {
    match v {
        Value::Bytes(b) => b.borrow().clone(),
        Value::Str(s) => s.as_bytes().to_vec(),
        Value::List(l) => l
            .borrow()
            .iter()
            .map(|x| if let Value::Num(n) = x { *n as u8 } else { 0 })
            .collect(),
        other => other.display().into_bytes(),
    }
}

fn to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{:02x}", b);
    }
    s
}

pub fn hmac_sha256_bytes(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        let h = Sha256::digest(key);
        k[..32].copy_from_slice(&h);
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(input: &[u8]) -> String {
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { B64[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn b64_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut lut = [255u8; 256];
    for (i, &c) in B64.iter().enumerate() {
        lut[c as usize] = i as u8;
    }
    let clean: Vec<u8> = input.bytes().filter(|&b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        if chunk.len() < 4 {
            return Err("Invalid base64 length".into());
        }
        let v0 = lut[chunk[0] as usize];
        let v1 = lut[chunk[1] as usize];
        if v0 == 255 || v1 == 255 {
            return Err("Invalid base64 char".into());
        }
        let v2 = if chunk[2] == b'=' { 0 } else { lut[chunk[2] as usize] };
        let v3 = if chunk[3] == b'=' { 0 } else { lut[chunk[3] as usize] };
        let n = ((v0 as u32) << 18) | ((v1 as u32) << 12) | ((v2 as u32) << 6) | (v3 as u32);
        out.push(((n >> 16) & 0xff) as u8);
        if chunk[2] != b'=' { out.push(((n >> 8) & 0xff) as u8); }
        if chunk[3] != b'=' { out.push((n & 0xff) as u8); }
    }
    Ok(out)
}

fn winhttp_request(method: &str, url: &str, body: Option<&str>) -> Result<String, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Networking::WinHttp::*;

    let (is_https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("Unsupported URL scheme: {}", url));
    };
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = match host_port.find(':') {
        Some(idx) => (&host_port[..idx], host_port[idx + 1..].parse::<u16>().unwrap_or(if is_https { 443 } else { 80 })),
        None => (host_port, if is_https { 443 } else { 80 }),
    };

    let to_w = |s: &str| -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() };
    let w_agent = to_w("Shilp/1.0");
    let w_host = to_w(host);
    let w_method = to_w(method);
    let w_path = to_w(path);

    unsafe {
        let h_sess = WinHttpOpen(PCWSTR(w_agent.as_ptr()), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if h_sess.is_null() {
            return Err("WinHttpOpen failed".into());
        }
        let h_conn = WinHttpConnect(h_sess, PCWSTR(w_host.as_ptr()), port, 0);
        if h_conn.is_null() {
            let _ = WinHttpCloseHandle(h_sess);
            return Err("WinHttpConnect failed".into());
        }
        let flags = if is_https { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let h_req = WinHttpOpenRequest(h_conn, PCWSTR(w_method.as_ptr()), PCWSTR(w_path.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags);
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_conn);
            let _ = WinHttpCloseHandle(h_sess);
            return Err("WinHttpOpenRequest failed".into());
        }

        let body_bytes = body.map(|b| b.as_bytes()).unwrap_or(&[]);
        let opt_ptr = if body_bytes.is_empty() { None } else { Some(body_bytes.as_ptr() as *const core::ffi::c_void) };
        let send_res = WinHttpSendRequest(h_req, None, opt_ptr, body_bytes.len() as u32, body_bytes.len() as u32, 0);
        if let Err(e) = send_res {
            let _ = WinHttpCloseHandle(h_req); let _ = WinHttpCloseHandle(h_conn); let _ = WinHttpCloseHandle(h_sess);
            return Err(format!("WinHttpSendRequest: {}", e));
        }
        if let Err(e) = WinHttpReceiveResponse(h_req, std::ptr::null_mut()) {
            let _ = WinHttpCloseHandle(h_req); let _ = WinHttpCloseHandle(h_conn); let _ = WinHttpCloseHandle(h_sess);
            return Err(format!("WinHttpReceiveResponse: {}", e));
        }
        let mut resp = Vec::new();
        loop {
            let mut avail = 0u32;
            if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 { break; }
            let mut buf = vec![0u8; avail as usize];
            let mut read = 0u32;
            if WinHttpReadData(h_req, buf.as_mut_ptr() as *mut _, avail, &mut read).is_err() || read == 0 { break; }
            resp.extend_from_slice(&buf[..read as usize]);
        }
        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_conn);
        let _ = WinHttpCloseHandle(h_sess);
        Ok(String::from_utf8_lossy(&resp).to_string())
    }
}

fn zip_write_archive(zip_path: &str, files: &[String]) -> Result<(), String> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for path in files {
        let data = fs::read(path).map_err(|e| format!("zip_create read '{}': {}", path, e))?;
        let name = std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path);
        let mut crc = Crc::new();
        crc.update(&data);
        let crc32 = crc.sum();
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&data).map_err(|e| e.to_string())?;
        let comp = enc.finish().map_err(|e| e.to_string())?;
        let offset = out.len() as u32;

        // Local file header
        out.extend_from_slice(&0x04034b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes()); // Deflate
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc32.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&comp);

        // Central directory header
        cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&8u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc32.to_le_bytes());
        cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(name.as_bytes());
    }
    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x06054b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    if let Some(p) = std::path::Path::new(zip_path).parent() { let _ = fs::create_dir_all(p); }
    fs::write(zip_path, out).map_err(|e| format!("zip_create write: {}", e))
}

fn zip_extract_archive(zip_path: &str, dest_dir: &str) -> Result<(), String> {
    let data = fs::read(zip_path).map_err(|e| format!("zip_extract read: {}", e))?;
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let mut i = 0usize;
    while i + 30 <= data.len() {
        if u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) != 0x04034b50 {
            break;
        }
        let method = u16::from_le_bytes([data[i + 8], data[i + 9]]);
        let comp_sz = u32::from_le_bytes([data[i + 18], data[i + 19], data[i + 20], data[i + 21]]) as usize;
        let name_len = u16::from_le_bytes([data[i + 26], data[i + 27]]) as usize;
        let extra_len = u16::from_le_bytes([data[i + 28], data[i + 29]]) as usize;
        let name_start = i + 30;
        let data_start = name_start.checked_add(name_len).and_then(|v| v.checked_add(extra_len)).ok_or("zip_extract: header overflow")?;
        let data_end = data_start.checked_add(comp_sz).ok_or("zip_extract: size overflow")?;
        if data_end > data.len() {
            return Err("zip_extract: truncated archive entry".into());
        }
        let fname = String::from_utf8_lossy(&data[name_start..name_start + name_len]).to_string();
        let fpath = std::path::Path::new(&fname);
        if fpath.is_absolute() || fpath.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::Prefix(_))) {
            return Err(format!("zip_extract: unsafe entry path '{}'", fname));
        }
        let payload = &data[data_start..data_end];
        let out_bytes = if method == 8 {
            let mut dec = DeflateDecoder::new(payload);
            let mut buf = Vec::new();
            dec.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            buf
        } else {
            payload.to_vec()
        };
        let target = std::path::Path::new(dest_dir).join(fpath);
        if let Some(p) = target.parent() { let _ = fs::create_dir_all(p); }
        fs::write(target, out_bytes).map_err(|e| e.to_string())?;
        i = data_end;
    }
    Ok(())
}

fn parse_hex_rgba(hex: &str) -> Rgba<u8> {
    let h = hex.trim_start_matches('#');
    let r = u8::from_str_radix(h.get(0..2).unwrap_or("00"), 16).unwrap_or(0);
    let g = u8::from_str_radix(h.get(2..4).unwrap_or("00"), 16).unwrap_or(0);
    let b = u8::from_str_radix(h.get(4..6).unwrap_or("00"), 16).unwrap_or(0);
    let a = u8::from_str_radix(h.get(6..8).unwrap_or("ff"), 16).unwrap_or(255);
    Rgba([r, g, b, a])
}

pub fn call_stdlib(name: &str, args: Vec<Value>) -> Option<Result<Value, String>> {
    match name {
        "http_get" => Some((|| {
            let url = args.first().map(|v| v.display()).unwrap_or_default();
            winhttp_request("GET", &url, None).map(Value::Str)
        })()),
        "http_post" => Some((|| {
            let url = args.first().map(|v| v.display()).unwrap_or_default();
            let body = args.get(1).map(|v| v.display()).unwrap_or_default();
            winhttp_request("POST", &url, Some(&body)).map(Value::Str)
        })()),
        "udp_bind" => Some((|| {
            let addr = args.first().map(|v| v.display()).unwrap_or_else(|| "127.0.0.1:0".into());
            let sock = UdpSocket::bind(&addr).map_err(|e| format!("udp_bind: {}", e))?;
            let id = next_handle();
            udps().lock().unwrap().insert(id, sock);
            Ok(Value::Handle(id))
        })()),
        "udp_send" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("udp_send expects Handle".into()); };
            let addr = args.get(1).map(|v| v.display()).unwrap_or_default();
            let data = to_bytes(args.get(2).unwrap_or(&Value::Null));
            let map = udps().lock().unwrap();
            let sock = map.get(id).ok_or("Invalid UDP handle")?;
            sock.send_to(&data, &addr).map_err(|e| format!("udp_send: {}", e))?;
            Ok(Value::Null)
        })()),
        "udp_recv" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("udp_recv expects Handle".into()); };
            let mut buf = [0u8; 4096];
            let map = udps().lock().unwrap();
            let sock = map.get(id).ok_or("Invalid UDP handle")?;
            let (n, _) = sock.recv_from(&mut buf).map_err(|e| format!("udp_recv: {}", e))?;
            Ok(Value::Str(String::from_utf8_lossy(&buf[..n]).to_string()))
        })()),
        "ws_connect" => Some((|| {
            let url = args.first().map(|v| v.display()).unwrap_or_default();
            let rest = url.strip_prefix("ws://").ok_or("ws_connect requires ws://host:port/path")?;
            let (host_port, path) = match rest.find('/') {
                Some(i) => (&rest[..i], &rest[i..]),
                None => (rest, "/"),
            };
            let mut stream = TcpStream::connect(host_port).map_err(|e| format!("ws_connect: {}", e))?;
            let req = format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
                path, host_port
            );
            stream.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
            let mut hdr = [0u8; 1024];
            let _ = stream.read(&mut hdr);
            let id = next_handle();
            wss().lock().unwrap().insert(id, stream);
            Ok(Value::Handle(id))
        })()),
        "ws_send" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("ws_send expects Handle".into()); };
            let msg = args.get(1).map(|v| v.display()).unwrap_or_default();
            let bytes = msg.as_bytes();
            let mut frame = vec![0x81u8];
            let mask = [0x12u8, 0x34, 0x56, 0x78];
            if bytes.len() < 126 {
                frame.push(0x80 | (bytes.len() as u8));
            } else {
                frame.push(0x80 | 126);
                frame.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
            }
            frame.extend_from_slice(&mask);
            for (i, &b) in bytes.iter().enumerate() { frame.push(b ^ mask[i % 4]); }
            let mut map = wss().lock().unwrap();
            let stream = map.get_mut(id).ok_or("Invalid WebSocket handle")?;
            stream.write_all(&frame).map_err(|e| e.to_string())?;
            Ok(Value::Null)
        })()),
        "ws_recv" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("ws_recv expects Handle".into()); };
            let mut map = wss().lock().unwrap();
            let stream = map.get_mut(id).ok_or("Invalid WebSocket handle")?;
            let mut hdr = [0u8; 2];
            stream.read_exact(&mut hdr).map_err(|e| e.to_string())?;
            let masked = (hdr[1] & 0x80) != 0;
            let len_code = hdr[1] & 0x7f;
            let len: usize = if len_code == 126 {
                let mut ext = [0u8; 2];
                stream.read_exact(&mut ext).map_err(|e| e.to_string())?;
                u16::from_be_bytes(ext) as usize
            } else if len_code == 127 {
                let mut ext = [0u8; 8];
                stream.read_exact(&mut ext).map_err(|e| e.to_string())?;
                let full = u64::from_be_bytes(ext);
                if full > 64 * 1024 * 1024 {
                    return Err("ws_recv: frame exceeds 64 MiB limit".into());
                }
                full as usize
            } else {
                len_code as usize
            };
            let mask = if masked {
                let mut m = [0u8; 4];
                stream.read_exact(&mut m).map_err(|e| e.to_string())?;
                Some(m)
            } else {
                None
            };
            let mut buf = vec![0u8; len];
            stream.read_exact(&mut buf).map_err(|e| e.to_string())?;
            if let Some(m) = mask {
                for (i, b) in buf.iter_mut().enumerate() { *b ^= m[i % 4]; }
            }
            Ok(Value::Str(String::from_utf8_lossy(&buf).to_string()))
        })()),
        "sql_open" => Some((|| {
            let path = args.first().map(|v| v.display()).unwrap_or_else(|| ":memory:".into());
            let conn = Connection::open(&path).map_err(|e| format!("sql_open: {}", e))?;
            let id = next_handle();
            dbs().lock().unwrap().insert(id, conn);
            Ok(Value::Handle(id))
        })()),
        "sql_exec" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("sql_exec expects DB Handle".into()); };
            let sql = args.get(1).map(|v| v.display()).unwrap_or_default();
            let params: Vec<String> = match args.get(2) {
                Some(Value::List(l)) => l.borrow().iter().map(|v| v.display()).collect(),
                _ => vec![],
            };
            let map = dbs().lock().unwrap();
            let conn = map.get(id).ok_or("Invalid DB handle")?;
            let rows = conn.execute(&sql, rusqlite::params_from_iter(params.iter())).map_err(|e| format!("sql_exec: {}", e))?;
            Ok(Value::Num(rows as f64))
        })()),
        "sql_query" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("sql_query expects DB Handle".into()); };
            let sql = args.get(1).map(|v| v.display()).unwrap_or_default();
            let params: Vec<String> = match args.get(2) {
                Some(Value::List(l)) => l.borrow().iter().map(|v| v.display()).collect(),
                _ => vec![],
            };
            let map = dbs().lock().unwrap();
            let conn = map.get(id).ok_or("Invalid DB handle")?;
            let mut stmt = conn.prepare(&sql).map_err(|e| format!("sql_query: {}", e))?;
            let col_names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
            let mut rows = stmt.query(rusqlite::params_from_iter(params.iter())).map_err(|e| format!("sql_query: {}", e))?;
            let mut out = Vec::new();
            while let Some(row) = rows.next().map_err(|e| e.to_string())? {
                let mut obj = serde_json::Map::new();
                for (i, cname) in col_names.iter().enumerate() {
                    let jv = match row.get_ref(i).unwrap_or(ValueRef::Null) {
                        ValueRef::Null => serde_json::Value::Null,
                        ValueRef::Integer(n) => serde_json::json!(n),
                        ValueRef::Real(f) => serde_json::json!(f),
                        ValueRef::Text(t) => serde_json::Value::String(String::from_utf8_lossy(t).to_string()),
                        ValueRef::Blob(b) => serde_json::Value::String(b64_encode(b)),
                    };
                    obj.insert(cname.clone(), jv);
                }
                out.push(Value::Json(serde_json::Value::Object(obj)));
            }
            Ok(Value::List(Rc::new(RefCell::new(out))))
        })()),
        "regex_match" => Some((|| {
            let pat = args.first().map(|v| v.display()).unwrap_or_default();
            let txt = args.get(1).map(|v| v.display()).unwrap_or_default();
            let re = Regex::new(&pat).map_err(|e| format!("regex: {}", e))?;
            Ok(Value::Bool(re.is_match(&txt)))
        })()),
        "regex_find_all" => Some((|| {
            let pat = args.first().map(|v| v.display()).unwrap_or_default();
            let txt = args.get(1).map(|v| v.display()).unwrap_or_default();
            let re = Regex::new(&pat).map_err(|e| format!("regex: {}", e))?;
            let hits: Vec<Value> = re.find_iter(&txt).map(|m| Value::Str(m.as_str().to_string())).collect();
            Ok(Value::List(Rc::new(RefCell::new(hits))))
        })()),
        "regex_replace" => Some((|| {
            let pat = args.first().map(|v| v.display()).unwrap_or_default();
            let txt = args.get(1).map(|v| v.display()).unwrap_or_default();
            let rep = args.get(2).map(|v| v.display()).unwrap_or_default();
            let re = Regex::new(&pat).map_err(|e| format!("regex: {}", e))?;
            Ok(Value::Str(re.replace_all(&txt, rep.as_str()).to_string()))
        })()),
        "sha256" => Some(Ok(Value::Str(to_hex(&Sha256::digest(&to_bytes(args.first().unwrap_or(&Value::Null))))))),
        "hmac_sha256" => Some(Ok(Value::Str(to_hex(&hmac_sha256_bytes(
            &to_bytes(args.first().unwrap_or(&Value::Null)),
            &to_bytes(args.get(1).unwrap_or(&Value::Null)),
        ))))),
        "base64_encode" => Some(Ok(Value::Str(b64_encode(&to_bytes(args.first().unwrap_or(&Value::Null)))))),
        "base64_decode" => Some(b64_decode(&args.first().map(|v| v.display()).unwrap_or_default()).map(|b| Value::Bytes(Rc::new(RefCell::new(b))))),
        "gzip_compress" => Some((|| {
            let data = to_bytes(args.first().unwrap_or(&Value::Null));
            let mut enc = GzEncoder::new(Vec::new(), Compression::default());
            enc.write_all(&data).map_err(|e| e.to_string())?;
            Ok(Value::Bytes(Rc::new(RefCell::new(enc.finish().map_err(|e| e.to_string())?))))
        })()),
        "gzip_decompress" => Some((|| {
            let data = to_bytes(args.first().unwrap_or(&Value::Null));
            let mut dec = GzDecoder::new(&data[..]);
            let mut out = Vec::new();
            dec.read_to_end(&mut out).map_err(|e| e.to_string())?;
            Ok(Value::Bytes(Rc::new(RefCell::new(out))))
        })()),
        "zip_create" => Some((|| {
            let zp = args.first().map(|v| v.display()).unwrap_or_default();
            let Some(Value::List(l)) = args.get(1) else { return Err("zip_create expects (path, file_list)".into()); };
            let files: Vec<String> = l.borrow().iter().map(|v| v.display()).collect();
            zip_write_archive(&zp, &files)?;
            Ok(Value::Null)
        })()),
        "zip_extract" => Some((|| {
            let zp = args.first().map(|v| v.display()).unwrap_or_default();
            let dir = args.get(1).map(|v| v.display()).unwrap_or_default();
            zip_extract_archive(&zp, &dir)?;
            Ok(Value::Null)
        })()),
        "img_load" => Some((|| {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            let im = image::open(&p).map_err(|e| format!("img_load '{}': {}", p, e))?;
            let id = next_handle();
            imgs().lock().unwrap().insert(id, im);
            Ok(Value::Handle(id))
        })()),
        "img_new" => Some((|| {
            let w = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(100);
            let h = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(100);
            let buf: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::new(w, h);
            let id = next_handle();
            imgs().lock().unwrap().insert(id, DynamicImage::ImageRgba8(buf));
            Ok(Value::Handle(id))
        })()),
        "img_set_pixel" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("img_set_pixel expects Handle".into()); };
            let x = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(0);
            let y = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(0);
            let rgba = parse_hex_rgba(&args.get(3).map(|v| v.display()).unwrap_or_default());
            let mut map = imgs().lock().unwrap();
            let im = map.get_mut(id).ok_or("Invalid image handle")?;
            let mut buf = im.to_rgba8();
            if x < buf.width() && y < buf.height() { buf.put_pixel(x, y, rgba); }
            *im = DynamicImage::ImageRgba8(buf);
            Ok(Value::Null)
        })()),
        "img_get_pixel" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("img_get_pixel expects Handle".into()); };
            let x = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(0);
            let y = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(0);
            let map = imgs().lock().unwrap();
            let im = map.get(id).ok_or("Invalid image handle")?;
            let p = im.get_pixel(x.min(im.width().saturating_sub(1)), y.min(im.height().saturating_sub(1)));
            Ok(Value::Str(format!("#{:02x}{:02x}{:02x}{:02x}", p[0], p[1], p[2], p[3])))
        })()),
        "img_resize" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("img_resize expects Handle".into()); };
            let w = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(100);
            let h = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as u32) } else { None }).unwrap_or(100);
            let map = imgs().lock().unwrap();
            let im = map.get(id).ok_or("Invalid image handle")?;
            let resized = im.resize_exact(w, h, image::imageops::FilterType::Triangle);
            drop(map);
            let nid = next_handle();
            imgs().lock().unwrap().insert(nid, resized);
            Ok(Value::Handle(nid))
        })()),
        "img_save" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("img_save expects Handle".into()); };
            let p = args.get(1).map(|v| v.display()).unwrap_or_default();
            if let Some(parent) = std::path::Path::new(&p).parent() { let _ = fs::create_dir_all(parent); }
            let map = imgs().lock().unwrap();
            let im = map.get(id).ok_or("Invalid image handle")?;
            im.save(&p).map_err(|e| format!("img_save '{}': {}", p, e))?;
            Ok(Value::Null)
        })()),
        "ffi_open" => Some((|| {
            let path = args.first().map(|v| v.display()).unwrap_or_default();
            let lib = unsafe { Library::new(&path) }.map_err(|e| format!("ffi_open '{}': {}", path, e))?;
            let id = next_handle();
            libs().lock().unwrap().insert(id, lib);
            Ok(Value::Handle(id))
        })()),
        "ffi_call" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("ffi_call expects Library Handle".into()); };
            let sym = args.get(1).map(|v| v.display()).unwrap_or_default();
            let sig = args.get(2).map(|v| v.display()).unwrap_or_default();
            let cargs: Vec<u64> = match args.get(3) {
                Some(Value::List(l)) => l.borrow().iter().map(|v| match v {
                    Value::Num(n) => *n as u64,
                    Value::Ptr(p) => *p as u64,
                    Value::Bool(b) => if *b { 1 } else { 0 },
                    _ => 0,
                }).collect(),
                _ => vec![],
            };
            let map = libs().lock().unwrap();
            let lib = map.get(id).ok_or("Invalid library handle")?;
            unsafe {
                let res: u64 = match (sig.as_str(), cargs.as_slice()) {
                    ("() -> i64", _) | ("() -> u32", _) => {
                        let f: libloading::Symbol<unsafe extern "C" fn() -> u64> = lib.get(sym.as_bytes()).map_err(|e| e.to_string())?;
                        f()
                    }
                    ("(i64) -> i64", [a]) | ("(u32) -> u32", [a]) => {
                        let f: libloading::Symbol<unsafe extern "C" fn(u64) -> u64> = lib.get(sym.as_bytes()).map_err(|e| e.to_string())?;
                        f(*a)
                    }
                    ("(i64, i64) -> i64", [a, b]) => {
                        let f: libloading::Symbol<unsafe extern "C" fn(u64, u64) -> u64> = lib.get(sym.as_bytes()).map_err(|e| e.to_string())?;
                        f(*a, *b)
                    }
                    ("(i64, i64, i64) -> i64", [a, b, c]) => {
                        let f: libloading::Symbol<unsafe extern "C" fn(u64, u64, u64) -> u64> = lib.get(sym.as_bytes()).map_err(|e| e.to_string())?;
                        f(*a, *b, *c)
                    }
                    _ => return Err(format!("Unsupported FFI signature '{}' with {} args", sig, cargs.len())),
                };
                Ok(Value::Num(res as f64))
            }
        })()),
        "ptr_alloc" => Some((|| {
            let sz = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(1).max(1);
            let mut boxed = vec![0u8; sz].into_boxed_slice();
            let ptr = boxed.as_mut_ptr() as usize;
            std::mem::forget(boxed);
            Ok(Value::Ptr(ptr))
        })()),
        "ptr_read_u8" => Some((|| {
            let Some(Value::Ptr(p)) = args.first() else { return Err("ptr_read_u8 expects Ptr".into()); };
            let off = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(0);
            let v = unsafe { *((p + off) as *const u8) };
            Ok(Value::Num(v as f64))
        })()),
        "ptr_write_u8" => Some((|| {
            let Some(Value::Ptr(p)) = args.first() else { return Err("ptr_write_u8 expects Ptr".into()); };
            let off = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(0);
            let val = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as u8) } else { None }).unwrap_or(0);
            unsafe { *((p + off) as *mut u8) = val; }
            Ok(Value::Null)
        })()),
        "ptr_read_i32" => Some((|| {
            let Some(Value::Ptr(p)) = args.first() else { return Err("ptr_read_i32 expects Ptr".into()); };
            let off = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(0);
            let v = unsafe { std::ptr::read_unaligned((p + off) as *const i32) };
            Ok(Value::Num(v as f64))
        })()),
        "ptr_write_i32" => Some((|| {
            let Some(Value::Ptr(p)) = args.first() else { return Err("ptr_write_i32 expects Ptr".into()); };
            let off = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(0);
            let val = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(0);
            unsafe { std::ptr::write_unaligned((p + off) as *mut i32, val); }
            Ok(Value::Null)
        })()),
        "ptr_read_f64" => Some((|| {
            let Some(Value::Ptr(p)) = args.first() else { return Err("ptr_read_f64 expects Ptr".into()); };
            let off = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(0);
            let v = unsafe { std::ptr::read_unaligned((p + off) as *const f64) };
            Ok(Value::Num(v))
        })()),
        "ptr_write_f64" => Some((|| {
            let Some(Value::Ptr(p)) = args.first() else { return Err("ptr_write_f64 expects Ptr".into()); };
            let off = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n as usize) } else { None }).unwrap_or(0);
            let val = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            unsafe { std::ptr::write_unaligned((p + off) as *mut f64, val); }
            Ok(Value::Null)
        })()),
        "ptr_free" => Some((|| {
            let Some(Value::Ptr(_p)) = args.first() else { return Err("ptr_free expects Ptr".into()); };
            Ok(Value::Null)
        })()),
        "arch_new" => Some((|| {
            let name = args.first().map(|v| v.display()).unwrap_or_else(|| "Building".into());
            let sw = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(15.0);
            let sd = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(18.0);
            let b = Building {
                name,
                site: Some(Site {
                    name: "Plot".into(), width_m: sw, depth_m: sd,
                    setback_front: 3.0, setback_rear: 2.0, setback_left: 1.5, setback_right: 1.5,
                    north_deg: 0.0, slope_x: 0.0, slope_y: 0.0,
                }),
                grid: None,
                levels: vec![Level {
                    name: "Ground".into(), elevation_m: 0.0, height_m: 3.2,
                    rooms: vec![], walls: vec![], doors: vec![], windows: vec![],
                    curtain_walls: vec![], columns: vec![], beams: vec![], slabs: vec![], voids: vec![],
                }],
                stairs: vec![], railings: vec![], roofs: vec![], domes: vec![],
                ramps: vec![], balconies: vec![], rules: vec![], waivers: vec![], tests: vec![],
            };
            let id = next_handle();
            archs().lock().unwrap().insert(id, b);
            Ok(Value::Handle(id))
        })()),
        "arch_room" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("arch_room expects Handle".into()); };
            let rname = args.get(1).map(|v| v.display()).unwrap_or_else(|| "Room".into());
            let x = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let y = args.get(3).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let w = args.get(4).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(4.0);
            let d = args.get(5).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(4.0);
            let kind = args.get(6).map(|v| v.display()).unwrap_or_else(|| "Living".into());
            let mut map = archs().lock().unwrap();
            let b = map.get_mut(id).ok_or("Invalid arch handle")?;
            if let Some(lvl) = b.levels.last_mut() {
                lvl.rooms.push(Room {
                    name: rname, kind, finish: "Marble".into(),
                    width_m: w, depth_m: d, x, y, points: vec![], span: 0..0,
                });
            }
            Ok(Value::Null)
        })()),
        "arch_wall" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("arch_wall expects Handle".into()); };
            let x1 = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let y1 = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let x2 = args.get(3).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(4.0);
            let y2 = args.get(4).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).unwrap_or(0.0);
            let mut map = archs().lock().unwrap();
            let b = map.get_mut(id).ok_or("Invalid arch handle")?;
            if let Some(lvl) = b.levels.last_mut() {
                let wid = format!("W{}", lvl.walls.len() + 1);
                lvl.walls.push(WallSegment {
                    id: wid, x1, y1, x2, y2, thickness_m: 0.23, bulge: 0.0, height_m: lvl.height_m,
                    is_exterior: true, material: "Brick".into(), role: "LoadBearing".into(),
                });
            }
            Ok(Value::Null)
        })()),
        "arch_door" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("arch_door expects Handle".into()); };
            let rname = args.get(1).map(|v| v.display()).unwrap_or_default();
            let dir = args.get(2).map(|v| v.display()).unwrap_or_else(|| "North".into());
            let mut map = archs().lock().unwrap();
            let b = map.get_mut(id).ok_or("Invalid arch handle")?;
            if let Some(lvl) = b.levels.last_mut() {
                let dname = format!("D{}", lvl.doors.len() + 1);
                lvl.doors.push(Door {
                    name: dname, width_m: 0.9, height_m: 2.1, material: "Teak".into(),
                    placement: DoorPlacement::ExteriorWall(rname, dir), span: 0..0,
                });
            }
            Ok(Value::Null)
        })()),
        "arch_window" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("arch_window expects Handle".into()); };
            let rname = args.get(1).map(|v| v.display()).unwrap_or_default();
            let dir = args.get(2).map(|v| v.display()).unwrap_or_else(|| "West".into());
            let mut map = archs().lock().unwrap();
            let b = map.get_mut(id).ok_or("Invalid arch handle")?;
            if let Some(lvl) = b.levels.last_mut() {
                let wname = format!("Win{}", lvl.windows.len() + 1);
                lvl.windows.push(Window {
                    name: wname, width_m: 1.5, height_m: 1.4, sill_m: 0.9,
                    room: rname, wall_dir: dir, wall_offset_m: None, span: 0..0,
                });
            }
            Ok(Value::Null)
        })()),
        "arch_build" => Some((|| {
            let Some(Value::Handle(id)) = args.first() else { return Err("arch_build expects Handle".into()); };
            let out_dir = args.get(1).map(|v| v.display()).unwrap_or_else(|| "out".into());
            let map = archs().lock().unwrap();
            let mut b = map.get(id).ok_or("Invalid arch handle")?.clone();
            drop(map);
            for lvl in &mut b.levels {
                if lvl.walls.is_empty() && !lvl.rooms.is_empty() {
                    for (idx, r) in lvl.rooms.iter().enumerate() {
                        for (j, (x1, y1, x2, y2)) in [
                            (r.x, r.y, r.x + r.width_m, r.y),
                            (r.x + r.width_m, r.y, r.x + r.width_m, r.y + r.depth_m),
                            (r.x + r.width_m, r.y + r.depth_m, r.x, r.y + r.depth_m),
                            (r.x, r.y + r.depth_m, r.x, r.y),
                        ].into_iter().enumerate() {
                            lvl.walls.push(WallSegment {
                                id: format!("W{}_{}", idx, j), x1, y1, x2, y2, thickness_m: 0.23, bulge: 0.0,
                                height_m: lvl.height_m, is_exterior: true, material: "Brick".into(), role: "LoadBearing".into(),
                            });
                        }
                    }
                }
            }
            let _ = std::fs::create_dir_all(&out_dir);
            crate::svg::render_svg(&b, &format!("{}/plan.svg", out_dir));
            let solids = crate::geom3d::build_3d_solids(&b);
            crate::geom3d::export_obj(&b, &solids, &format!("{}/model.obj", out_dir));
            crate::export_dxf::export_dxf(&b, &format!("{}/plan.dxf", out_dir));
            let mut res = HashMap::new();
            res.insert("building".into(), Value::Str(b.name));
            res.insert("solids".into(), Value::Num(solids.len() as f64));
            res.insert("ok".into(), Value::Bool(true));
            Ok(Value::Map(Rc::new(RefCell::new(res))))
        })()),
        _ => None,
    }
}
