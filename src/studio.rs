use crate::ast::{Building, DoorPlacement};
use serde::Serialize;
use std::fs;
use tiny_http::{Header, Method, Response, Server};

#[derive(Serialize)]
struct StudioPayload {
    ok: bool,
    errors: Vec<String>,
    source: String,
    building: Option<BuildingDto>,
}

#[derive(Serialize)]
struct BuildingDto {
    name: String,
    site_w: f64,
    site_d: f64,
    sb_f: f64,
    sb_l: f64,
    grid_x: Vec<f64>,
    grid_y: Vec<f64>,
    levels: Vec<LevelDto>,
    stairs: Vec<StairDto>,
}

#[derive(Serialize)]
struct LevelDto {
    name: String,
    elevation_m: f64,
    height_m: f64,
    rooms: Vec<RoomDto>,
    walls: Vec<WallDto>,
    doors: Vec<DoorDto>,
    windows: Vec<WindowDto>,
    columns: Vec<ColDto>,
    voids: Vec<VoidDto>,
}

#[derive(Serialize)]
struct RoomDto {
    name: String,
    kind: String,
    finish: String,
    x: f64,
    y: f64,
    width_m: f64,
    depth_m: f64,
}

#[derive(Serialize)]
struct WallDto {
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    thickness_m: f64,
    is_exterior: bool,
}

#[derive(Serialize)]
struct DoorDto {
    name: String,
    x: f64,
    y: f64,
    width_m: f64,
    orientation: String, // "H" or "V"
    is_exterior: bool,
}

#[derive(Serialize)]
struct WindowDto {
    name: String,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
}

#[derive(Serialize)]
struct ColDto {
    x: f64,
    y: f64,
    w: f64,
    d: f64,
}

#[derive(Serialize)]
struct VoidDto {
    x: f64,
    y: f64,
    w: f64,
    d: f64,
}

#[derive(Serialize)]
struct StairDto {
    from_lvl: String,
    x: f64,
    y: f64,
    w: f64,
    steps: usize,
    tread_m: f64,
}

fn to_dto(b: &Building) -> BuildingDto {
    let (site_w, site_d, sb_f, sb_l) = b.site.as_ref()
        .map(|s| (s.width_m, s.depth_m, s.setback_front, s.setback_left))
        .unwrap_or((14.0, 18.0, 3.0, 1.5));
    let (grid_x, grid_y) = b.grid.as_ref()
        .map(|g| (g.x_axes.clone(), g.y_axes.clone()))
        .unwrap_or_default();

    let mut levels = Vec::new();
    for lvl in &b.levels {
        let rooms = lvl.rooms.iter().map(|r| RoomDto {
            name: r.name.clone(),
            kind: r.kind.clone(),
            finish: r.finish.clone(),
            x: r.x,
            y: r.y,
            width_m: r.width_m,
            depth_m: r.depth_m,
        }).collect();

        let walls = lvl.walls.iter().map(|w| WallDto {
            x1: w.x1, y1: w.y1, x2: w.x2, y2: w.y2,
            thickness_m: w.thickness_m,
            is_exterior: w.is_exterior,
        }).collect();

        let mut doors = Vec::new();
        for d in &lvl.doors {
            match &d.placement {
                DoorPlacement::Between(ra, rb) => {
                    if let (Some(a), Some(br)) = (
                        lvl.rooms.iter().find(|r| r.name == *ra),
                        lvl.rooms.iter().find(|r| r.name == *rb),
                    ) {
                        if (a.x + a.width_m - br.x).abs() < 0.02 {
                            let mid_y = (a.y.max(br.y) + (a.y + a.depth_m).min(br.y + br.depth_m)) / 2.0;
                            doors.push(DoorDto { name: d.name.clone(), x: br.x, y: mid_y, width_m: d.width_m, orientation: "V".into(), is_exterior: false });
                        } else if (a.y + a.depth_m - br.y).abs() < 0.02 {
                            let mid_x = (a.x.max(br.x) + (a.x + a.width_m).min(br.x + br.width_m)) / 2.0;
                            doors.push(DoorDto { name: d.name.clone(), x: mid_x, y: br.y, width_m: d.width_m, orientation: "H".into(), is_exterior: false });
                        }
                    }
                }
                DoorPlacement::ExteriorWall(rn, dir) => {
                    if let Some(r) = lvl.rooms.iter().find(|r| r.name == *rn) {
                        match dir.as_str() {
                            "North" => doors.push(DoorDto { name: d.name.clone(), x: r.x + r.width_m / 2.0, y: r.y, width_m: d.width_m, orientation: "H".into(), is_exterior: true }),
                            "South" => doors.push(DoorDto { name: d.name.clone(), x: r.x + r.width_m / 2.0, y: r.y + r.depth_m, width_m: d.width_m, orientation: "H".into(), is_exterior: true }),
                            "West"  => doors.push(DoorDto { name: d.name.clone(), x: r.x, y: r.y + r.depth_m / 2.0, width_m: d.width_m, orientation: "V".into(), is_exterior: true }),
                            "East"  => doors.push(DoorDto { name: d.name.clone(), x: r.x + r.width_m, y: r.y + r.depth_m / 2.0, width_m: d.width_m, orientation: "V".into(), is_exterior: true }),
                            _ => {}
                        }
                    }
                }
                DoorPlacement::OnWall { wall, offset_m } => {
                    if let Some(w) = lvl.walls.iter().find(|w| w.id == *wall || w.id.ends_with(&format!("_{}", wall))) {
                        let len = crate::csg::wall_arc_length(w).max(1e-6);
                        let off = offset_m.unwrap_or_else(|| ((len - d.width_m) * 0.5).max(0.0));
                        let ((px, py), (tx, ty)) = crate::csg::wall_point_at(w, (off + d.width_m * 0.5) / len);
                        let orient = if tx.abs() >= ty.abs() { "H" } else { "V" };
                        doors.push(DoorDto { name: d.name.clone(), x: px, y: py, width_m: d.width_m, orientation: orient.into(), is_exterior: w.is_exterior });
                    }
                }
            }
        }

        let mut windows = Vec::new();
        for w in &lvl.windows {
            if let Some(r) = lvl.rooms.iter().find(|r| r.name == w.room) {
                let (x1, y1, x2, y2) = match w.wall_dir.as_str() {
                    "North" => (r.x + r.width_m / 2.0 - w.width_m / 2.0, r.y, r.x + r.width_m / 2.0 + w.width_m / 2.0, r.y),
                    "South" => (r.x + r.width_m / 2.0 - w.width_m / 2.0, r.y + r.depth_m, r.x + r.width_m / 2.0 + w.width_m / 2.0, r.y + r.depth_m),
                    "West"  => (r.x, r.y + r.depth_m / 2.0 - w.width_m / 2.0, r.x, r.y + r.depth_m / 2.0 + w.width_m / 2.0),
                    "East"  => (r.x + r.width_m, r.y + r.depth_m / 2.0 - w.width_m / 2.0, r.x + r.width_m, r.y + r.depth_m / 2.0 + w.width_m / 2.0),
                    _ => continue,
                };
                windows.push(WindowDto { name: w.name.clone(), x1, y1, x2, y2 });
            }
        }

        let columns = lvl.columns.iter().map(|c| ColDto { x: c.x, y: c.y, w: c.width_m, d: c.depth_m }).collect();
        let voids = lvl.voids.iter().map(|v| VoidDto { x: v.x, y: v.y, w: v.width_m, d: v.depth_m }).collect();

        levels.push(LevelDto {
            name: lvl.name.clone(),
            elevation_m: lvl.elevation_m,
            height_m: lvl.height_m,
            rooms, walls, doors, windows, columns, voids,
        });
    }

    let stairs = b.stairs.iter().map(|s| {
        let h = b.levels.iter().find(|l| l.name == s.from_lvl).map(|l| l.height_m).unwrap_or(3.0);
        let steps = (h / s.riser_m).ceil() as usize;
        StairDto { from_lvl: s.from_lvl.clone(), x: s.x, y: s.y, w: s.width_m, steps, tread_m: s.tread_m }
    }).collect();

    BuildingDto { name: b.name.clone(), site_w, site_d, sb_f, sb_l, grid_x, grid_y, levels, stairs }
}

/// Syncs visual drag/resize edits from the architectural canvas back into the .slp source code
fn patch_room_in_source(src: &str, room_name: &str, new_w: f64, new_d: f64, new_x: Option<f64>, new_y: Option<f64>) -> String {
    if let Some(out) = patch_room_via_ast(src, room_name, new_w, new_d, new_x, new_y) {
        return out;
    }
    patch_room_fallback(src, room_name, new_w, new_d, new_x, new_y)
}

fn patch_room_via_ast(src: &str, room_name: &str, new_w: f64, new_d: f64, new_x: Option<f64>, new_y: Option<f64>) -> Option<String> {
    let tokens = crate::lexer::lex(src).ok()?;
    let stmts = crate::parser::Parser::new(tokens, "<studio>", src).parse_program().ok()?;
    let mut updates: Vec<(&str, String)> = vec![
        ("width", format!("{:.2}m", new_w)),
        ("depth", format!("{:.2}m", new_d)),
    ];
    if let (Some(x), Some(y)) = (new_x, new_y) {
        updates.push(("x", format!("{:.2}m", x)));
        updates.push(("y", format!("{:.2}m", y)));
    }
    let edits = crate::patcher::build_room_edits(&stmts, src, room_name, &updates)?;
    Some(crate::patcher::apply_edits(src, edits))
}

fn patch_room_fallback(src: &str, room_name: &str, new_w: f64, new_d: f64, new_x: Option<f64>, new_y: Option<f64>) -> String {
    let mut out_lines = Vec::new();
    let needle = format!("room {}(", room_name);

    for line in src.lines() {
        if let Some(pos) = line.find(&needle) {
            let indent = &line[..pos];
            let inside_start = pos + needle.len();
            if let Some(end_paren) = line[inside_start..].find(')') {
                let args_str = &line[inside_start..inside_start + end_paren];
                let mut kept_args = Vec::new();
                for part in args_str.split(',') {
                    let p = part.trim();
                    if p.starts_with("width") || p.starts_with("depth") || p.starts_with("x ") || p.starts_with("x=") || p.starts_with("y ") || p.starts_with("y=") {
                        continue;
                    }
                    if !p.is_empty() {
                        kept_args.push(p.to_string());
                    }
                }
                kept_args.push(format!("width = {:.2}m", new_w));
                kept_args.push(format!("depth = {:.2}m", new_d));
                if let (Some(x), Some(y)) = (new_x, new_y) {
                    // Only inject explicit x/y if the room had no relative constraint (right_of/below/etc.)
                    let has_rel = kept_args.iter().any(|a| a.starts_with("right_of") || a.starts_with("left_of") || a.starts_with("below") || a.starts_with("above"));
                    if !has_rel {
                        kept_args.push(format!("x = {:.2}m", x));
                        kept_args.push(format!("y = {:.2}m", y));
                    }
                }
                out_lines.push(format!("{}room {}({})", indent, room_name, kept_args.join(", ")));
                continue;
            }
        }
        out_lines.push(line.to_string());
    }
    out_lines.join("\n") + "\n"
}

pub fn run_studio<F>(file_path: &str, compile_fn: F)
where
    F: Fn(&str) -> Result<Building, Vec<String>>,
{
    let server = Server::http("127.0.0.1:4173").expect("Failed to start Shilp Studio on port 4173");
    println!("\n  Shilp Live Architectural Studio running at: http://127.0.0.1:4173");
    println!("  Editing '{}' <-> Canvas in real time. Press Ctrl+C to stop.\n", file_path);

    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "http://127.0.0.1:4173"])
        .spawn();

    for mut request in server.incoming_requests() {
        let url = request.url().to_string();
        let method = request.method().clone();

        if method == Method::Get && url == "/" {
            let mut resp = Response::from_string(STUDIO_HTML);
            resp.add_header(Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..]).unwrap());
            let _ = request.respond(resp);
        } else if method == Method::Get && url == "/api/state" {
            let src = fs::read_to_string(file_path).unwrap_or_default();
            let payload = match compile_fn(file_path) {
                Ok(b) => StudioPayload { ok: true, errors: vec![], source: src, building: Some(to_dto(&b)) },
                Err(errs) => StudioPayload { ok: false, errors: errs, source: src, building: None },
            };
            let json = serde_json::to_string(&payload).unwrap();
            let mut resp = Response::from_string(json);
            resp.add_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap());
            let _ = request.respond(resp);
        } else if method == Method::Post && url == "/api/code" {
            let mut body = String::new();
            let _ = request.as_reader().read_to_string(&mut body);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                if let Some(new_src) = v.get("source").and_then(|s| s.as_str()) {
                    let _ = fs::write(file_path, new_src);
                }
            }
            let src = fs::read_to_string(file_path).unwrap_or_default();
            let payload = match compile_fn(file_path) {
                Ok(b) => StudioPayload { ok: true, errors: vec![], source: src, building: Some(to_dto(&b)) },
                Err(errs) => StudioPayload { ok: false, errors: errs, source: src, building: None },
            };
            let json = serde_json::to_string(&payload).unwrap();
            let mut resp = Response::from_string(json);
            resp.add_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap());
            let _ = request.respond(resp);
        } else if method == Method::Post && url == "/api/patch-room" {
            let mut body = String::new();
            let _ = request.as_reader().read_to_string(&mut body);
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                let name = v["name"].as_str().unwrap_or("");
                let w = v["width_m"].as_f64().unwrap_or(3.0);
                let d = v["depth_m"].as_f64().unwrap_or(3.0);
                let x = v.get("x").and_then(|val| val.as_f64());
                let y = v.get("y").and_then(|val| val.as_f64());

                let src = fs::read_to_string(file_path).unwrap_or_default();
                let updated = patch_room_in_source(&src, name, w, d, x, y);
                let _ = fs::write(file_path, &updated);
            }
            let src = fs::read_to_string(file_path).unwrap_or_default();
            let payload = match compile_fn(file_path) {
                Ok(b) => StudioPayload { ok: true, errors: vec![], source: src, building: Some(to_dto(&b)) },
                Err(errs) => StudioPayload { ok: false, errors: errs, source: src, building: None },
            };
            let json = serde_json::to_string(&payload).unwrap();
            let mut resp = Response::from_string(json);
            resp.add_header(Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap());
            let _ = request.respond(resp);
        } else {
            let _ = request.respond(Response::from_string("Not found").with_status_code(404));
        }
    }
}

const STUDIO_HTML: &str = r##"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8" />
<title>Shilp Architectural Studio — Live Bidirectional Workspace</title>
<style>
  * { box-sizing: border-box; margin: 0; padding: 0; }
  body { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; height: 100vh; display: flex; flex-direction: column; background: #1e293b; color: #f8fafc; overflow: hidden; }
  header { height: 44px; background: #0f172a; border-bottom: 1px solid #334155; display: flex; align-items: center; justify-content: space-between; padding: 0 16px; font-size: 13px; }
  .badge { background: #0284c7; color: #fff; padding: 2px 8px; border-radius: 4px; font-weight: 600; font-size: 11px; }
  .status-ok { color: #4ade80; font-weight: 600; }
  .status-err { color: #f87171; font-weight: 600; }
  .workspace { flex: 1; display: flex; overflow: hidden; }
  .editor-pane { width: 42%; display: flex; flex-direction: column; border-right: 1px solid #334155; background: #0f172a; }
  .pane-bar { height: 32px; background: #1e293b; border-bottom: 1px solid #334155; display: flex; align-items: center; justify-content: space-between; padding: 0 12px; font-size: 11px; color: #94a3b8; text-transform: uppercase; letter-spacing: 0.05em; }
  textarea { flex: 1; width: 100%; background: #0b1120; color: #e2e8f0; border: none; padding: 14px; font-family: "Cascadia Code", "Fira Code", Consolas, monospace; font-size: 13px; line-height: 1.55; resize: none; outline: none; tab-size: 4; }
  .diagnostics { max-height: 110px; overflow-y: auto; background: #450a0a; color: #fecaca; font-family: monospace; font-size: 12px; padding: 8px 12px; border-top: 1px solid #7f1d1d; display: none; }
  .canvas-pane { flex: 1; display: flex; flex-direction: column; background: #f1f5f9; position: relative; }
  .toolbar { height: 32px; background: #e2e8f0; border-bottom: 1px solid #cbd5e1; display: flex; align-items: center; gap: 14px; padding: 0 12px; font-size: 12px; color: #334155; }
  .toolbar button { background: #fff; border: 1px solid #94a3b8; border-radius: 3px; padding: 2px 8px; font-size: 11px; cursor: pointer; font-weight: 600; color: #1e293b; }
  .toolbar button.active { background: #0f172a; color: #fff; border-color: #0f172a; }
  canvas { flex: 1; width: 100%; height: 100%; cursor: crosshair; }
  .hint { position: absolute; bottom: 12px; right: 14px; background: rgba(15,23,42,0.85); color: #e2e8f0; padding: 6px 10px; border-radius: 4px; font-size: 11px; pointer-events: none; }
</style>
</head>
<body>
<header>
  <div style="display:flex;align-items:center;gap:10px;">
    <strong>SHILP ARCHITECTURAL STUDIO</strong>
    <span class="badge">LIVE BIM SYNC</span>
  </div>
  <div id="status" class="status-ok">● Synchronized (ISO 128 Architectural Drafting)</div>
</header>
<div class="workspace">
  <div class="editor-pane">
    <div class="pane-bar">
      <span>Parametric Source (.slp)</span>
      <span>Auto-compiles on edit</span>
    </div>
    <textarea id="code" spellcheck="false"></textarea>
    <div id="diag" class="diagnostics"></div>
  </div>
  <div class="canvas-pane">
    <div class="toolbar">
      <span>Story / Level:</span>
      <div id="level-tabs" style="display:flex;gap:6px;"></div>
      <span style="margin-left:auto;color:#475569;">Grid Snap: <strong>0.10m</strong></span>
    </div>
    <canvas id="sheet"></canvas>
    <div class="hint">Drag room body to move • Drag bottom-right corner handle to resize (updates .slp live)</div>
  </div>
</div>

<script>
const codeEl = document.getElementById('code');
const diagEl = document.getElementById('diag');
const statusEl = document.getElementById('status');
const tabsEl = document.getElementById('level-tabs');
const canvas = document.getElementById('sheet');
const ctx = canvas.getContext('2d');

let state = null;
let activeLevelIdx = 0;
let lastKnownSource = "";
let typingTimer = null;

// Interactive manipulation state
const SCALE = 54; // px per meter
const MARGIN_X = 95;
const MARGIN_Y = 85;
let dragState = null; // { mode: 'move'|'resize', room, startMx, startMy, origX, origY, origW, origD }

function resizeCanvas() {
  const rect = canvas.parentElement.getBoundingClientRect();
  canvas.width = rect.width * window.devicePixelRatio;
  canvas.height = (rect.height - 32) * window.devicePixelRatio;
  ctx.setTransform(window.devicePixelRatio, 0, 0, window.devicePixelRatio, 0, 0);
  draw();
}
window.addEventListener('resize', resizeCanvas);

async function fetchState() {
  if (dragState || document.activeElement === codeEl) return;
  const res = await fetch('/api/state');
  const data = await res.json();
  if (data.source !== lastKnownSource) {
    lastKnownSource = data.source;
    codeEl.value = data.source;
  }
  applyPayload(data);
}

function applyPayload(data) {
  if (data.ok && data.building) {
    state = data.building;
    statusEl.className = 'status-ok';
    statusEl.textContent = '● Validated & Synchronized';
    diagEl.style.display = 'none';
    renderTabs();
    draw();
  } else {
    statusEl.className = 'status-err';
    statusEl.textContent = '▲ Rule / Type Violation';
    diagEl.style.display = 'block';
    diagEl.textContent = (data.errors || ['Syntax or rule check error']).join('\n');
  }
}

codeEl.addEventListener('input', () => {
  clearTimeout(typingTimer);
  typingTimer = setTimeout(async () => {
    lastKnownSource = codeEl.value;
    const res = await fetch('/api/code', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ source: codeEl.value })
    });
    applyPayload(await res.json());
  }, 220);
});

function renderTabs() {
  if (!state) return;
  tabsEl.innerHTML = '';
  state.levels.forEach((lvl, idx) => {
    const btn = document.createElement('button');
    btn.textContent = `${lvl.name} (${lvl.elevation_m.toFixed(1)}m)`;
    if (idx === activeLevelIdx) btn.classList.add('active');
    btn.onclick = () => { activeLevelIdx = idx; renderTabs(); draw(); };
    tabsEl.appendChild(btn);
  });
}

// Traditional ISO 128 / ArchiCAD Architectural Drafting Renderer
function draw() {
  const W = canvas.width / window.devicePixelRatio;
  const H = canvas.height / window.devicePixelRatio;
  ctx.clearRect(0, 0, W, H);

  // Subtle architectural drafting paper grid
  ctx.strokeStyle = '#e2e8f0';
  ctx.lineWidth = 1;
  for (let x = 0; x < W; x += 27) { ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x, H); ctx.stroke(); }
  for (let y = 0; y < H; y += 27) { ctx.beginPath(); ctx.moveTo(0, y); ctx.lineTo(W, y); ctx.stroke(); }

  if (!state || !state.levels[activeLevelIdx]) return;
  const lvl = state.levels[activeLevelIdx];
  const ox = MARGIN_X + state.sb_l * SCALE;
  const oy = MARGIN_Y + state.sb_f * SCALE;

  // 1. Site Plot Boundary & Setback Envelope
  ctx.save();
  ctx.strokeStyle = '#64748b';
  ctx.setLineDash([8, 4, 2, 4]);
  ctx.lineWidth = 1.2;
  ctx.strokeRect(MARGIN_X, MARGIN_Y, state.site_w * SCALE, state.site_d * SCALE);
  ctx.restore();

  // 2. Structural Axis Grid (Bubbles A, B, C & 1, 2, 3)
  ctx.save();
  ctx.strokeStyle = '#94a3b8';
  ctx.setLineDash([5, 5]);
  ctx.lineWidth = 1;
  state.grid_x.forEach((gx, i) => {
    const px = ox + gx * SCALE;
    ctx.beginPath(); ctx.moveTo(px, oy - 28); ctx.lineTo(px, oy + (state.site_d - state.sb_f - 1.5) * SCALE); ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = '#fff'; ctx.beginPath(); ctx.arc(px, oy - 36, 11, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.fillStyle = '#1e293b'; ctx.font = 'bold 11px sans-serif'; ctx.textAlign = 'center';
    ctx.fillText(String.fromCharCode(65 + i), px, oy - 32);
    ctx.setLineDash([5, 5]);
  });
  state.grid_y.forEach((gy, j) => {
    const py = oy + gy * SCALE;
    ctx.beginPath(); ctx.moveTo(ox - 28, py); ctx.lineTo(ox + (state.site_w - state.sb_l - 1.5) * SCALE, py); ctx.stroke();
    ctx.setLineDash([]);
    ctx.fillStyle = '#fff'; ctx.beginPath(); ctx.arc(ox - 36, py, 11, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
    ctx.fillStyle = '#1e293b'; ctx.font = 'bold 11px sans-serif'; ctx.textAlign = 'center';
    ctx.fillText(String(j + 1), ox - 36, py + 4);
    ctx.setLineDash([5, 5]);
  });
  ctx.restore();

  // 3. Room Floor Fills & ArchiCAD Zone Stamps
  lvl.rooms.forEach(r => {
    const rx = ox + r.x * SCALE;
    const ry = oy + r.y * SCALE;
    const rw = r.width_m * SCALE;
    const rd = r.depth_m * SCALE;

    ctx.fillStyle = '#ffffff';
    ctx.fillRect(rx, ry, rw, rd);

    // Traditional Zone Stamp Box
    ctx.fillStyle = '#0f172a';
    ctx.font = 'bold 12px sans-serif';
    ctx.textAlign = 'left';
    ctx.fillText(r.name.toUpperCase(), rx + 12, ry + 22);

    ctx.fillStyle = '#475569';
    ctx.font = '10px sans-serif';
    ctx.fillText(`${r.finish} • ${(r.width_m * r.depth_m).toFixed(2)} m²`, rx + 12, ry + 36);
    ctx.fillText(`${Math.round(r.width_m * 1000)} × ${Math.round(r.depth_m * 1000)} mm`, rx + 12, ry + 49);

    // Interactive resize grip handle at bottom-right of room
    ctx.fillStyle = '#0284c7';
    ctx.fillRect(rx + rw - 8, ry + rd - 8, 8, 8);
  });

  // 4. Double-Line Masonry Walls with 45° Section Hatching (ISO 128)
  lvl.walls.forEach(w => {
    const x1 = ox + w.x1 * SCALE, y1 = oy + w.y1 * SCALE;
    const x2 = ox + w.x2 * SCALE, y2 = oy + w.y2 * SCALE;
    const t = Math.max(w.thickness_m * SCALE, 6);
    const isHoriz = Math.abs(y1 - y2) < 1;

    ctx.save();
    ctx.fillStyle = w.is_exterior ? '#cbd5e1' : '#e2e8f0';
    ctx.strokeStyle = '#0f172a';
    ctx.lineWidth = 1.5;
    if (isHoriz) {
      const minX = Math.min(x1, x2), len = Math.abs(x2 - x1);
      ctx.fillRect(minX - t/2, y1 - t/2, len + t, t);
      ctx.strokeRect(minX - t/2, y1 - t/2, len + t, t);
      // 45° masonry hatching
      if (w.is_exterior) {
        ctx.beginPath();
        for (let hx = minX; hx < minX + len; hx += 7) {
          ctx.moveTo(hx, y1 - t/2); ctx.lineTo(hx + t/2, y1 + t/2);
        }
        ctx.strokeStyle = '#475569'; ctx.lineWidth = 0.8; ctx.stroke();
      }
    } else {
      const minY = Math.min(y1, y2), len = Math.abs(y2 - y1);
      ctx.fillRect(x1 - t/2, minY - t/2, t, len + t);
      ctx.strokeRect(x1 - t/2, minY - t/2, t, len + t);
      if (w.is_exterior) {
        ctx.beginPath();
        for (let hy = minY; hy < minY + len; hy += 7) {
          ctx.moveTo(x1 - t/2, hy); ctx.lineTo(x1 + t/2, hy + t/2);
        }
        ctx.strokeStyle = '#475569'; ctx.lineWidth = 0.8; ctx.stroke();
      }
    }
    ctx.restore();
  });

  // 5. Slab Voids (Stairwell Cutouts)
  lvl.voids.forEach(v => {
    const vx = ox + v.x * SCALE, vy = oy + v.y * SCALE, vw = v.w * SCALE, vd = v.d * SCALE;
    ctx.save();
    ctx.fillStyle = '#f8fafc';
    ctx.fillRect(vx, vy, vw, vd);
    ctx.strokeStyle = '#64748b';
    ctx.setLineDash([4, 3]);
    ctx.strokeRect(vx, vy, vw, vd);
    ctx.setLineDash([]);
    ctx.beginPath(); ctx.moveTo(vx, vy); ctx.lineTo(vx + vw, vy + vd);
    ctx.moveTo(vx + vw, vy); ctx.lineTo(vx, vy + vd); ctx.stroke();
    ctx.restore();
  });

  // 6. RCC Columns
  lvl.columns.forEach(c => {
    ctx.fillStyle = '#0f172a';
    ctx.fillRect(ox + (c.x - c.w/2)*SCALE, oy + (c.y - c.d/2)*SCALE, c.w*SCALE, c.d*SCALE);
  });

  // 7. Stairs with Treads & UP Direction Arrow
  state.stairs.forEach(s => {
    if (s.from_lvl !== lvl.name) return;
    const sx = ox + s.x * SCALE, sy = oy + s.y * SCALE, sw = s.w * SCALE;
    const sh = (s.steps - 1) * s.tread_m * SCALE;
    ctx.fillStyle = '#fffbeb';
    ctx.strokeStyle = '#0f172a';
    ctx.lineWidth = 1.2;
    ctx.fillRect(sx, sy, sw, sh);
    ctx.strokeRect(sx, sy, sw, sh);
    for (let i = 1; i < s.steps; i++) {
      const ty = sy + i * s.tread_m * SCALE;
      ctx.beginPath(); ctx.moveTo(sx, ty); ctx.lineTo(sx + sw, ty); ctx.stroke();
    }
    // Center walk line + arrow
    ctx.strokeStyle = '#b45309';
    ctx.beginPath(); ctx.moveTo(sx + sw/2, sy + sh - 8); ctx.lineTo(sx + sw/2, sy + 8); ctx.stroke();
    ctx.fillStyle = '#b45309'; ctx.font = 'bold 9px sans-serif'; ctx.textAlign = 'center';
    ctx.fillText('UP', sx + sw/2, sy + 18);
  });

  // 8. Architectural Doors (Wall Break + Leaf + 90° Swing Arc)
  lvl.doors.forEach(d => {
    const px = ox + d.x * SCALE, py = oy + d.y * SCALE, dw = d.width_m * SCALE;
    ctx.save();
    ctx.strokeStyle = '#ffffff'; ctx.lineWidth = 14;
    ctx.beginPath();
    if (d.orientation === 'V') { ctx.moveTo(px, py - dw/2); ctx.lineTo(px, py + dw/2); }
    else { ctx.moveTo(px - dw/2, py); ctx.lineTo(px + dw/2, py); }
    ctx.stroke();

    ctx.strokeStyle = d.is_exterior ? '#15803d' : '#1d4ed8';
    ctx.lineWidth = 1.6;
    if (d.orientation === 'V') {
      ctx.beginPath(); ctx.moveTo(px, py - dw/2); ctx.lineTo(px + dw, py - dw/2); ctx.stroke();
      ctx.setLineDash([3, 2]);
      ctx.beginPath(); ctx.arc(px, py - dw/2, dw, 0, Math.PI/2); ctx.stroke();
    } else {
      ctx.beginPath(); ctx.moveTo(px - dw/2, py); ctx.lineTo(px - dw/2, py + dw); ctx.stroke();
      ctx.setLineDash([3, 2]);
      ctx.beginPath(); ctx.arc(px - dw/2, py, dw, 0, Math.PI/2); ctx.stroke();
    }
    ctx.restore();
  });

  // 9. Double-Line Windows with Center Mullion
  lvl.windows.forEach(w => {
    const x1 = ox + w.x1 * SCALE, y1 = oy + w.y1 * SCALE, x2 = ox + w.x2 * SCALE, y2 = oy + w.y2 * SCALE;
    ctx.save();
    ctx.strokeStyle = '#ffffff'; ctx.lineWidth = 12;
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
    ctx.strokeStyle = '#0284c7'; ctx.lineWidth = 8;
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
    ctx.strokeStyle = '#ffffff'; ctx.lineWidth = 3;
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
    ctx.strokeStyle = '#0f172a'; ctx.lineWidth = 1;
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
    ctx.restore();
  });

  // 10. Traditional North Compass Rose & Title Block
  const nx = W - 55, ny = 55;
  ctx.save();
  ctx.strokeStyle = '#0f172a'; ctx.lineWidth = 1.5;
  ctx.beginPath(); ctx.arc(nx, ny, 18, 0, Math.PI * 2); ctx.stroke();
  ctx.fillStyle = '#0f172a';
  ctx.beginPath(); ctx.moveTo(nx, ny - 18); ctx.lineTo(nx - 5, ny + 4); ctx.lineTo(nx, ny); ctx.closePath(); ctx.fill();
  ctx.font = 'bold 10px sans-serif'; ctx.textAlign = 'center';
  ctx.fillText('N', nx, ny - 22);
  ctx.restore();
}

// Mouse Interaction: Drag Rooms to Move or Resize -> Rewrites .slp Source Live
canvas.addEventListener('mousedown', (e) => {
  if (!state || !state.levels[activeLevelIdx]) return;
  const rect = canvas.getBoundingClientRect();
  const mx = e.clientX - rect.left;
  const my = e.clientY - rect.top;
  const lvl = state.levels[activeLevelIdx];
  const ox = MARGIN_X + state.sb_l * SCALE;
  const oy = MARGIN_Y + state.sb_f * SCALE;

  for (let i = lvl.rooms.length - 1; i >= 0; i--) {
    const r = lvl.rooms[i];
    const rx = ox + r.x * SCALE, ry = oy + r.y * SCALE, rw = r.width_m * SCALE, rd = r.depth_m * SCALE;
    // Check bottom-right resize handle
    if (mx >= rx + rw - 14 && mx <= rx + rw + 6 && my >= ry + rd - 14 && my <= ry + rd + 6) {
      dragState = { mode: 'resize', room: r, startMx: mx, startMy: my, origW: r.width_m, origD: r.depth_m };
      return;
    }
    // Check inside room body
    if (mx >= rx && mx <= rx + rw && my >= ry && my <= ry + rd) {
      dragState = { mode: 'move', room: r, startMx: mx, startMy: my, origX: r.x, origY: r.y, origW: r.width_m, origD: r.depth_m };
      return;
    }
  }
});

canvas.addEventListener('mousemove', (e) => {
  if (!dragState) return;
  const rect = canvas.getBoundingClientRect();
  const dx_m = (e.clientX - rect.left - dragState.startMx) / SCALE;
  const dy_m = (e.clientY - rect.top - dragState.startMy) / SCALE;
  const snap = (v) => Math.max(1.2, Math.round(v * 10) / 10);

  if (dragState.mode === 'resize') {
    dragState.room.width_m = snap(dragState.origW + dx_m);
    dragState.room.depth_m = snap(dragState.origD + dy_m);
  } else if (dragState.mode === 'move') {
    dragState.room.x = Math.max(0, Math.round((dragState.origX + dx_m) * 10) / 10);
    dragState.room.y = Math.max(0, Math.round((dragState.origY + dy_m) * 10) / 10);
  }
  draw();
});

window.addEventListener('mouseup', async () => {
  if (!dragState) return;
  const r = dragState.room;
  const mode = dragState.mode;
  dragState = null;

  const res = await fetch('/api/patch-room', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      name: r.name,
      width_m: r.width_m,
      depth_m: r.depth_m,
      x: mode === 'move' ? r.x : null,
      y: mode === 'move' ? r.y : null
    })
  });
  const data = await res.json();
  lastKnownSource = data.source;
  codeEl.value = data.source;
  applyPayload(data);
});

resizeCanvas();
fetchState();
setInterval(fetchState, 800);
</script>
</body>
</html>
"##;
