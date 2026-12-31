use crate::ast::{Building, DoorPlacement};
use std::fs;

pub fn render_svg(b: &Building, out_path: &str) {
    let scale = 45.0;
    let pad = 45.0;
    let (plot_w, plot_d) = b.site.as_ref().map(|s| (s.width_m, s.depth_m)).unwrap_or((15.0, 20.0));
    let (sb_f, sb_l) = b.site.as_ref().map(|s| (s.setback_front, s.setback_left)).unwrap_or((3.0, 1.5));

    let num_levels = b.levels.len().max(1) as f64;
    let svg_w = (plot_w * scale + pad * 2.0) * num_levels;
    let svg_h = plot_d * scale + pad * 2.0;

    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{svg_w}" height="{svg_h}" style="background:#f8fafc;font-family:sans-serif"><defs><pattern id="brickHatch" width="6" height="6" patternTransform="rotate(45 0 0)" patternUnits="userSpaceOnUse"><rect width="6" height="6" fill="#e2e8f0"/><line x1="0" y1="0" x2="0" y2="6" stroke="#334155" stroke-width="1.2"/></pattern></defs>"##
    );

    for (idx, lvl) in b.levels.iter().enumerate() {
        let base_x = pad + (idx as f64) * (plot_w * scale + pad);
        let base_y = pad;

        // Site Topography Contours (when slope_x or slope_y is set)
        if let Some(site) = &b.site {
            if site.slope_x.abs() > 1e-4 || site.slope_y.abs() > 1e-4 {
                for step in 1..=5 {
                    let frac = step as f64 / 6.0;
                    let cy = base_y + frac * plot_d * scale;
                    svg.push_str(&format!(
                        r##"<path d="M {base_x:.1} {cy:.1} Q {:.1} {:.1} {:.1} {cy:.1}" fill="none" stroke="#cbd5e1" stroke-width="1" stroke-dasharray="3 3"/>"##,
                        base_x + plot_w * scale * 0.5,
                        cy - site.slope_x * 6.0,
                        base_x + plot_w * scale
                    ));
                }
            }
        }

        // Plot boundary
        svg.push_str(&format!(
            r##"<rect x="{base_x}" y="{base_y}" width="{}" height="{}" fill="none" stroke="#94a3b8" stroke-dasharray="6,4" stroke-width="2"/>"##,
            plot_w * scale,
            plot_d * scale
        ));
        svg.push_str(&format!(
            r##"<text x="{base_x}" y="{}" font-size="12" font-weight="bold" fill="#334155">{} — LEVEL: {} (elev: {:.1}m, h: {:.1}m)</text>"##,
            base_y - 12.0,
            b.name,
            lvl.name,
            lvl.elevation_m,
            lvl.height_m
        ));

        let origin_x = base_x + sb_l * scale;
        let origin_y = base_y + sb_f * scale;

        // Structural Axis Grid
        if let Some(grid) = &b.grid {
            for (i, gx) in grid.x_axes.iter().enumerate() {
                let x_px = origin_x + gx * scale;
                svg.push_str(&format!(
                    r##"<line x1="{x_px}" y1="{}" x2="{x_px}" y2="{}" stroke="#cbd5e1" stroke-dasharray="4,4" stroke-width="1"/>"##,
                    origin_y - 18.0,
                    origin_y + (plot_d - sb_f - 1.5) * scale
                ));
                let label = (b'A' + i as u8) as char;
                svg.push_str(&format!(
                    r##"<circle cx="{x_px}" cy="{}" r="9" fill="#ffffff" stroke="#64748b" stroke-width="1.5"/>"##,
                    origin_y - 22.0
                ));
                svg.push_str(&format!(
                    r##"<text x="{}" y="{}" font-size="10" font-weight="bold" fill="#475569">{label}</text>"##,
                    x_px - 3.5,
                    origin_y - 18.5
                ));
            }
            for (j, gy) in grid.y_axes.iter().enumerate() {
                let y_px = origin_y + gy * scale;
                svg.push_str(&format!(
                    r##"<line x1="{}" y1="{y_px}" x2="{}" y2="{y_px}" stroke="#cbd5e1" stroke-dasharray="4,4" stroke-width="1"/>"##,
                    origin_x - 18.0,
                    origin_x + (plot_w - sb_l - 1.5) * scale
                ));
                svg.push_str(&format!(
                    r##"<circle cx="{}" cy="{y_px}" r="9" fill="#ffffff" stroke="#64748b" stroke-width="1.5"/>"##,
                    origin_x - 22.0
                ));
                svg.push_str(&format!(
                    r##"<text x="{}" y="{}" font-size="10" font-weight="bold" fill="#475569">{}</text>"##,
                    origin_x - 25.0,
                    y_px + 3.5,
                    j + 1
                ));
            }
        }

        // Room Zones (fills & auto-fitted labels that stay cleanly inside walls)
        for r in &lvl.rooms {
            let rx = origin_x + r.x * scale;
            let ry = origin_y + r.y * scale;
            let rw = r.width_m * scale;
            let rd = r.depth_m * scale;
            let area = r.area_m2();

            if r.points.is_empty() {
                svg.push_str(&format!(
                    r##"<rect x="{rx}" y="{ry}" width="{rw}" height="{rd}" fill="#ffffff" stroke="none"/>"##
                ));
            } else {
                let pts: Vec<String> = r.points.iter()
                    .map(|(px, py)| format!("{:.2},{:.2}", origin_x + px * scale, origin_y + py * scale))
                    .collect();
                svg.push_str(&format!(
                    r##"<polygon points="{}" fill="#ffffff" stroke="none"/>"##,
                    pts.join(" ")
                ));
            }

            let title = if r.name.eq_ignore_ascii_case(&r.kind) {
                r.name.clone()
            } else {
                format!("{} [{}]", r.name, r.kind)
            };
            let title_size = if rw < 130.0 { 10.0 } else { 11.5 };
            let sub_size = if rw < 130.0 { 9.0 } else { 10.0 };

            svg.push_str(&format!(
                r##"<text x="{}" y="{}" font-size="{title_size}" font-weight="bold" fill="#0f172a">{title}</text>"##,
                rx + 8.0,
                ry + 20.0
            ));
            svg.push_str(&format!(
                r##"<text x="{}" y="{}" font-size="{sub_size}" fill="#475569">{:.2}m x {:.2}m</text>"##,
                rx + 8.0,
                ry + 33.0,
                r.width_m,
                r.depth_m
            ));
            svg.push_str(&format!(
                r##"<text x="{}" y="{}" font-size="{sub_size}" font-weight="bold" fill="#334155">{:.1} m²</text>"##,
                rx + 8.0,
                ry + 45.0,
                area
            ));
        }

        // Shared-Wall Graph (rendered as one smooth SVG arc path for curved walls, or mitered polygons)
        for w in &lvl.walls {
            let color = if w.is_exterior { "#0f172a" } else { "#475569" };
            if w.bulge.abs() > 1e-4 {
                let (x1, y1) = (origin_x + w.x1 * scale, origin_y + w.y1 * scale);
                let (x2, y2) = (origin_x + w.x2 * scale, origin_y + w.y2 * scale);
                let (dx, dy) = (x2 - x1, y2 - y1);
                let len = dx.hypot(dy);
                if len > 1e-4 {
                    let (mx, my) = ((x1 + x2) / 2.0, (y1 + y2) / 2.0);
                    let (nx, ny) = (-dy / len, dx / len);
                    let b = w.bulge.abs() * scale;
                    let c = len / 2.0;
                    let r = (c * c + b * b) / (2.0 * b);
                    let sign = w.bulge.signum();
                    let cx = mx - nx * sign * (r - b);
                    let cy = my - ny * sign * (r - b);
                    let half_t = (w.thickness_m * scale).max(2.5) / 2.0;
                    let (r_out, r_in) = (r + half_t, (r - half_t).max(0.5));
                    let a1 = (y1 - cy).atan2(x1 - cx);
                    let a2 = (y2 - cy).atan2(x2 - cx);
                    let mut da = a2 - a1;
                    while da > std::f64::consts::PI { da -= 2.0 * std::f64::consts::PI; }
                    while da < -std::f64::consts::PI { da += 2.0 * std::f64::consts::PI; }
                    let large = if da.abs() > std::f64::consts::PI { 1 } else { 0 };
                    let sweep_out = if da >= 0.0 { 1 } else { 0 };
                    let sweep_in = 1 - sweep_out;
                    let (ox1, oy1) = (cx + r_out * a1.cos(), cy + r_out * a1.sin());
                    let (ox2, oy2) = (cx + r_out * a2.cos(), cy + r_out * a2.sin());
                    let (ix2, iy2) = (cx + r_in * a2.cos(), cy + r_in * a2.sin());
                    let (ix1, iy1) = (cx + r_in * a1.cos(), cy + r_in * a1.sin());
                    svg.push_str(&format!(
                        r##"<path d="M {ox1:.2} {oy1:.2} A {r_out:.2} {r_out:.2} 0 {large} {sweep_out} {ox2:.2} {oy2:.2} L {ix2:.2} {iy2:.2} A {r_in:.2} {r_in:.2} 0 {large} {sweep_in} {ix1:.2} {iy1:.2} Z" fill="{color}" stroke="none"/>"##
                    ));
                }
                continue;
            }
            let quad = crate::geom3d::wall_miter_quad(w, &lvl.walls);
            let pts: Vec<String> = quad.iter()
                .map(|(wx, wy)| format!("{:.2},{:.2}", origin_x + wx * scale, origin_y + wy * scale))
                .collect();
            svg.push_str(&format!(
                r##"<polygon points="{}" fill="url(#brickHatch)" stroke="{color}" stroke-width="1.4"/>"##,
                pts.join(" ")
            ));
        }

        // Slab Voids
        for v in &lvl.voids {
            let vx = origin_x + v.x * scale;
            let vy = origin_y + v.y * scale;
            let vw = v.width_m * scale;
            let vd = v.depth_m * scale;
            svg.push_str(&format!(
                r##"<rect x="{vx}" y="{vy}" width="{vw}" height="{vd}" fill="#f1f5f9" stroke="#64748b" stroke-dasharray="4,2" stroke-width="1.5"/>"##
            ));
            svg.push_str(&format!(
                r##"<line x1="{vx}" y1="{vy}" x2="{}" y2="{}" stroke="#94a3b8" stroke-width="1"/>"##,
                vx + vw,
                vy + vd
            ));
            svg.push_str(&format!(
                r##"<line x1="{}" y1="{vy}" x2="{vx}" y2="{}" stroke="#94a3b8" stroke-width="1"/>"##,
                vx + vw,
                vy + vd
            ));
        }

        // Beams
        for bm in &lvl.beams {
            let x1 = origin_x + bm.x1 * scale;
            let y1 = origin_y + bm.y1 * scale;
            let x2 = origin_x + bm.x2 * scale;
            let y2 = origin_y + bm.y2 * scale;
            svg.push_str(&format!(
                r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#dc2626" stroke-dasharray="5,3" stroke-width="1.5"/>"##
            ));
        }

        // Columns
        for c in &lvl.columns {
            let cx = origin_x + c.x * scale - (c.width_m * scale) / 2.0;
            let cy = origin_y + c.y * scale - (c.depth_m * scale) / 2.0;
            svg.push_str(&format!(
                r##"<rect x="{cx}" y="{cy}" width="{}" height="{}" fill="#0f172a"/>"##,
                c.width_m * scale,
                c.depth_m * scale
            ));
        }

        // Ramps (inclined plan with directional arrow)
        for rp in &b.ramps {
            let (dx, dy) = (rp.x2 - rp.x1, rp.y2 - rp.y1);
            let len = dx.hypot(dy);
            if len > 1e-4 {
                let (nx, ny) = (-dy / len * (rp.width_m / 2.0), dx / len * (rp.width_m / 2.0));
                let pts = [
                    (origin_x + (rp.x1 - nx) * scale, origin_y + (rp.y1 - ny) * scale),
                    (origin_x + (rp.x2 - nx) * scale, origin_y + (rp.y2 - ny) * scale),
                    (origin_x + (rp.x2 + nx) * scale, origin_y + (rp.y2 + ny) * scale),
                    (origin_x + (rp.x1 + nx) * scale, origin_y + (rp.y1 + ny) * scale),
                ];
                svg.push_str(&format!(
                    r##"<polygon points="{:.1},{:.1} {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}" fill="#f1f5f9" stroke="#64748b" stroke-width="1.2"/>"##,
                    pts[0].0, pts[0].1, pts[1].0, pts[1].1, pts[2].0, pts[2].1, pts[3].0, pts[3].1
                ));
                svg.push_str(&format!(
                    r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#0f172a" stroke-width="1.5"/>"##,
                    origin_x + rp.x1 * scale, origin_y + rp.y1 * scale,
                    origin_x + rp.x2 * scale, origin_y + rp.y2 * scale
                ));
            }
        }

        // Balconies
        for bal in &b.balconies {
            if (bal.z_m - lvl.elevation_m).abs() < 0.2 {
                svg.push_str(&format!(
                    r##"<rect x="{:.1}" y="{:.1}" width="{:.1}" height="{:.1}" fill="#f1f5f9" stroke="#475569" stroke-width="1.2" stroke-dasharray="4 2"/>"##,
                    origin_x + bal.x * scale, origin_y + bal.y * scale, bal.width_m * scale, bal.depth_m * scale
                ));
            }
        }

        // Roof Domes (dashed overhead circle)
        for d in &b.domes {
            let cx = origin_x + d.x * scale;
            let cy = origin_y + d.y * scale;
            let r = d.radius_m * scale;
            svg.push_str(&format!(
                r##"<circle cx="{cx}" cy="{cy}" r="{r}" fill="none" stroke="#64748b" stroke-width="1.2" stroke-dasharray="4 3"/>"##
            ));
        }

        // Stairs connected to this level
        for s in &b.stairs {
            if s.from_lvl == lvl.name {
                let sx = origin_x + s.x * scale;
                let sy = origin_y + s.y * scale;
                let sw = s.width_m * scale;
                let steps = (lvl.height_m / s.riser_m).ceil() as usize;
                let run_m = (steps.saturating_sub(1)) as f64 * s.tread_m;
                let sh = run_m * scale;

                svg.push_str(&format!(
                    r##"<rect x="{sx}" y="{sy}" width="{sw}" height="{sh}" fill="#fefce8" stroke="#ca8a04" stroke-width="2"/>"##
                ));
                for st in 1..steps {
                    let ty = sy + (st as f64) * s.tread_m * scale;
                    svg.push_str(&format!(
                        r##"<line x1="{sx}" y1="{ty}" x2="{}" y2="{ty}" stroke="#ca8a04" stroke-width="1"/>"##,
                        sx + sw
                    ));
                }
                svg.push_str(&format!(
                    r##"<text x="{}" y="{}" font-size="9" font-weight="bold" fill="#854d0e">UP ({}R)</text>"##,
                    sx + 4.0,
                    sy + 12.0,
                    steps
                ));
            }
        }

        // Doors
        for d in &lvl.doors {
            let dw = d.width_m * scale;
            match &d.placement {
                DoorPlacement::Between(ra, rb) => {
                    if let (Some(a), Some(b_room)) = (
                        lvl.rooms.iter().find(|r| r.name == *ra),
                        lvl.rooms.iter().find(|r| r.name == *rb),
                    ) {
                        if (a.x + a.width_m - b_room.x).abs() < 0.01 {
                            let wall_x = origin_x + b_room.x * scale;
                            let mid_y = origin_y + ((a.y.max(b_room.y) + (a.y + a.depth_m).min(b_room.y + b_room.depth_m)) / 2.0) * scale;
                            svg.push_str(&format!(r##"<line x1="{wall_x}" y1="{}" x2="{wall_x}" y2="{}" stroke="#ffffff" stroke-width="6"/>"##, mid_y - dw / 2.0, mid_y + dw / 2.0));
                            svg.push_str(&format!(r##"<path d="M {wall_x} {} A {dw} {dw} 0 0 1 {} {}" fill="none" stroke="#2563eb" stroke-width="1.5" stroke-dasharray="3,2"/>"##, mid_y - dw / 2.0, wall_x + dw, mid_y + dw / 2.0));
                        } else if (a.y + a.depth_m - b_room.y).abs() < 0.01 {
                            let wall_y = origin_y + b_room.y * scale;
                            let mid_x = origin_x + ((a.x.max(b_room.x) + (a.x + a.width_m).min(b_room.x + b_room.width_m)) / 2.0) * scale;
                            svg.push_str(&format!(r##"<line x1="{}" y1="{wall_y}" x2="{}" y2="{wall_y}" stroke="#ffffff" stroke-width="6"/>"##, mid_x - dw / 2.0, mid_x + dw / 2.0));
                            svg.push_str(&format!(r##"<path d="M {} {wall_y} A {dw} {dw} 0 0 1 {} {}" fill="none" stroke="#2563eb" stroke-width="1.5" stroke-dasharray="3,2"/>"##, mid_x - dw / 2.0, mid_x + dw / 2.0, wall_y + dw));
                        }
                    }
                }
                DoorPlacement::ExteriorWall(room_name, dir) => {
                    if let Some(r) = lvl.rooms.iter().find(|r| r.name == *room_name) {
                        let rx = origin_x + r.x * scale;
                        let ry = origin_y + r.y * scale;
                        let rw = r.width_m * scale;
                        let rd = r.depth_m * scale;
                        match dir.as_str() {
                            "North" => {
                                let mx = rx + rw / 2.0;
                                svg.push_str(&format!(r##"<line x1="{}" y1="{ry}" x2="{}" y2="{ry}" stroke="#ffffff" stroke-width="10"/>"##, mx - dw / 2.0, mx + dw / 2.0));
                                svg.push_str(&format!(r##"<path d="M {} {ry} A {dw} {dw} 0 0 1 {} {}" fill="none" stroke="#16a34a" stroke-width="2"/>"##, mx - dw / 2.0, mx + dw / 2.0, ry + dw));
                            }
                            "South" => {
                                let mx = rx + rw / 2.0;
                                let sy = ry + rd;
                                svg.push_str(&format!(r##"<line x1="{}" y1="{sy}" x2="{}" y2="{sy}" stroke="#ffffff" stroke-width="10"/>"##, mx - dw / 2.0, mx + dw / 2.0));
                                svg.push_str(&format!(r##"<path d="M {} {sy} A {dw} {dw} 0 0 0 {} {}" fill="none" stroke="#16a34a" stroke-width="2"/>"##, mx - dw / 2.0, mx + dw / 2.0, sy - dw));
                            }
                            "West" => {
                                let my = ry + rd / 2.0;
                                svg.push_str(&format!(r##"<line x1="{rx}" y1="{}" x2="{rx}" y2="{}" stroke="#ffffff" stroke-width="10"/>"##, my - dw / 2.0, my + dw / 2.0));
                                svg.push_str(&format!(r##"<path d="M {rx} {} A {dw} {dw} 0 0 0 {} {}" fill="none" stroke="#16a34a" stroke-width="2"/>"##, my - dw / 2.0, rx + dw, my + dw / 2.0));
                            }
                            "East" => {
                                let ex = rx + rw;
                                let my = ry + rd / 2.0;
                                svg.push_str(&format!(r##"<line x1="{ex}" y1="{}" x2="{ex}" y2="{}" stroke="#ffffff" stroke-width="10"/>"##, my - dw / 2.0, my + dw / 2.0));
                                svg.push_str(&format!(r##"<path d="M {ex} {} A {dw} {dw} 0 0 1 {} {}" fill="none" stroke="#16a34a" stroke-width="2"/>"##, my - dw / 2.0, ex - dw, my + dw / 2.0));
                            }
                            _ => {}
                        }
                    }
                }
                DoorPlacement::OnWall { wall, offset_m } => {
                    if let Some(w) = lvl.walls.iter().find(|w| w.id == *wall || w.id.ends_with(&format!("_{}", wall))) {
                        let len = crate::csg::wall_arc_length(w).max(1e-6);
                        let off = offset_m.unwrap_or_else(|| ((len - d.width_m) * 0.5).max(0.0));
                        let ((x0, y0), _) = crate::csg::wall_point_at(w, off / len);
                        let ((x1, y1), _) = crate::csg::wall_point_at(w, (off + d.width_m) / len);
                        svg.push_str(&format!(
                            r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#ffffff" stroke-width="10"/>"##,
                            origin_x + x0 * scale, origin_y + y0 * scale, origin_x + x1 * scale, origin_y + y1 * scale
                        ));
                        svg.push_str(&format!(
                            r##"<line x1="{:.1}" y1="{:.1}" x2="{:.1}" y2="{:.1}" stroke="#16a34a" stroke-width="2"/>"##,
                            origin_x + x0 * scale, origin_y + y0 * scale, origin_x + x1 * scale, origin_y + y1 * scale
                        ));
                    }
                }
            }
        }

        // Windows & Curtain Walls
        for w in &lvl.windows {
            if let Some(r) = lvl.rooms.iter().find(|r| r.name == w.room) {
                let ww = w.width_m * scale;
                let rx = origin_x + r.x * scale;
                let ry = origin_y + r.y * scale;
                let rw = r.width_m * scale;
                let rd = r.depth_m * scale;

                let (x1, y1, x2, y2) = match w.wall_dir.as_str() {
                    "North" => (rx + rw / 2.0 - ww / 2.0, ry, rx + rw / 2.0 + ww / 2.0, ry),
                    "South" => (rx + rw / 2.0 - ww / 2.0, ry + rd, rx + rw / 2.0 + ww / 2.0, ry + rd),
                    "West"  => (rx, ry + rd / 2.0 - ww / 2.0, rx, ry + rd / 2.0 + ww / 2.0),
                    "East"  => (rx + rw, ry + rd / 2.0 - ww / 2.0, rx + rw, ry + rd / 2.0 + ww / 2.0),
                    _ => continue,
                };
                svg.push_str(&format!(r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#0ea5e9" stroke-width="9"/>"##));
                svg.push_str(&format!(r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#ffffff" stroke-width="2.5"/>"##));
            }
        }

        for cw in &lvl.curtain_walls {
            if let Some(r) = lvl.rooms.iter().find(|r| r.name == cw.room) {
                let rx = origin_x + r.x * scale;
                let ry = origin_y + r.y * scale;
                let rw = r.width_m * scale;
                let rd = r.depth_m * scale;
                let (x1, y1, x2, y2) = match cw.wall_dir.as_str() {
                    "North" => (rx, ry, rx + rw, ry),
                    "South" => (rx, ry + rd, rx + rw, ry + rd),
                    "West"  => (rx, ry, rx, ry + rd),
                    "East"  => (rx + rw, ry, rx + rw, ry + rd),
                    _ => continue,
                };
                svg.push_str(&format!(r##"<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="#38bdf8" stroke-width="8" stroke-dasharray="6,2"/>"##));
            }
        }
    }

    svg.push_str("</svg>");
    if let Some(p) = std::path::Path::new(out_path).parent() {
        let _ = fs::create_dir_all(p);
    }
    fs::write(out_path, svg).expect("Failed to write SVG");
    println!("Compiled 2D plan ({} levels) -> {out_path}", b.levels.len());
}

pub fn export_schedule_csv(b: &Building, out_path: &str) {
    let mut csv = String::from("Category,Level,Name,TypeOrMaterial,Width_m,DepthOrHeight_m,AreaOrVolume\n");

    for lvl in &b.levels {
        for r in &lvl.rooms {
            let area = r.area_m2();
            csv.push_str(&format!(
                "Zone/Room,{},{},{} ({}),{:.2},{:.2},{:.2} m2\n",
                lvl.name, r.name, r.kind, r.finish, r.width_m, r.depth_m, area
            ));
        }
        for w in &lvl.walls {
            let len = crate::csg::wall_arc_length(w);
            let vol = len * w.thickness_m * w.height_m;
            csv.push_str(&format!(
                "Wall,{},{},{} ({}),{:.2},{:.3},{:.2} m3\n",
                lvl.name, w.id, w.role, w.material, len, w.thickness_m, vol
            ));
        }
        for d in &lvl.doors {
            csv.push_str(&format!(
                "Door,{},{},{},{:.2},{:.2},{:.2} m2\n",
                lvl.name, d.name, d.material, d.width_m, d.height_m, d.width_m * d.height_m
            ));
        }
        for w in &lvl.windows {
            csv.push_str(&format!(
                "Window,{},{},Glazing (sill {:.2}m),{:.2},{:.2},{:.2} m2\n",
                lvl.name, w.name, w.sill_m, w.width_m, w.height_m, w.width_m * w.height_m
            ));
        }
        for c in &lvl.columns {
            let vol = c.width_m * c.depth_m * lvl.height_m;
            csv.push_str(&format!(
                "Column,{},{},{},{:.2},{:.2},{:.2} m3\n",
                lvl.name, c.name, c.material, c.width_m, c.depth_m, vol
            ));
        }
    }

    if let Some(p) = std::path::Path::new(out_path).parent() {
        let _ = fs::create_dir_all(p);
    }
    fs::write(out_path, csv).expect("Failed to write schedule CSV");
    println!("Compiled BIM Schedule -> {out_path}");
}

/// Renders an Elevation SVG for any CardinalView (North, South, East, West).
pub fn render_elevation_svg_view(solids: &[crate::geom3d::Solid3D], view: crate::geom3d::CardinalView, title: &str, out_path: &str) {
    let faces = crate::geom3d::project_elevation(solids, view);
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 900 500" style="background:#f8fafc;font-family:sans-serif">"##,
    );
    svg.push_str(&format!(r##"<text x="30" y="30" font-size="15" font-weight="bold" fill="#0f172a">{title}</text>"##));
    let scale = 45.0;
    let (ox, oy) = (80.0, 420.0);
    svg.push_str(&format!(r##"<line x1="30" y1="{oy}" x2="870" y2="{oy}" stroke="#0f172a" stroke-width="2"/>"##));
    for f in faces {
        let x = ox + f.u1.min(f.u2) * scale;
        let w = (f.u2 - f.u1).abs() * scale;
        let y = oy - f.v1.max(f.v2) * scale;
        let h = (f.v2 - f.v1).abs() * scale;
        let fill = match f.category.as_str() {
            "Window" => "#bae6fd",
            "Roof" => "#cbd5e1",
            "Slab" => "#94a3b8",
            _ => "#e2e8f0",
        };
        svg.push_str(&format!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="{fill}" stroke="#0f172a" stroke-width="1"/>"##
        ));
    }
    svg.push_str("</svg>");
    if let Some(p) = std::path::Path::new(out_path).parent() { let _ = std::fs::create_dir_all(p); }
    if std::fs::write(out_path, svg).is_ok() { println!("  Exported Elevation SVG -> {}", out_path); }
}

pub fn render_elevation_svg(solids: &[crate::geom3d::Solid3D], out_path: &str) {
    render_elevation_svg_view(solids, crate::geom3d::CardinalView::South, "South Elevation", out_path);
}

/// Renders a Vertical Section SVG at Y = 2.0m.
pub fn render_section_svg(solids: &[crate::geom3d::Solid3D], out_path: &str) {
    let cuts = crate::geom3d::slice_vertical_section(solids, "Y", 2.0);
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 900 500" style="background:#f8fafc;font-family:sans-serif">"##,
    );
    svg.push_str(r##"<text x="30" y="30" font-size="15" font-weight="bold" fill="#0f172a">Section A-A (Y = 2.0m)</text>"##);
    let scale = 45.0;
    let (ox, oy) = (80.0, 420.0);
    svg.push_str(&format!(r##"<line x1="30" y1="{oy}" x2="870" y2="{oy}" stroke="#0f172a" stroke-width="2"/>"##));
    for c in cuts {
        let x = ox + c.x1.min(c.x2) * scale;
        let w = (c.x2 - c.x1).abs().max(0.05) * scale;
        let y = oy - c.y1.max(c.y2) * scale;
        let h = (c.y2 - c.y1).abs().max(0.05) * scale;
        let fill = if c.cut_state == "Cut" { "#0f172a" } else { "#cbd5e1" };
        svg.push_str(&format!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="{w:.1}" height="{h:.1}" fill="{fill}" stroke="#0f172a" stroke-width="1"/>"##
        ));
    }
    svg.push_str("</svg>");
    if let Some(p) = std::path::Path::new(out_path).parent() { let _ = std::fs::create_dir_all(p); }
    if std::fs::write(out_path, svg).is_ok() { println!("  Exported Section SVG   -> {}", out_path); }
}

/// Exports a CPWD/DSR-style Cost Bill of Quantities (BOQ) to CSV.
pub fn export_boq_csv(b: &Building, out_path: &str) {
    let mut csv = String::from("Item,Description,Quantity,Unit,Rate_INR,Amount_INR,Embodied_kgCO2e\n");
    let mut total = 0.0;
    let mut total_carbon = 0.0;

    let mut wall_vol = 0.0;
    let mut floor_area = 0.0;
    let mut door_cnt = 0usize;
    let mut win_cnt = 0usize;

    for lvl in &b.levels {
        for w in &lvl.walls {
            let len = (w.x2 - w.x1).hypot(w.y2 - w.y1);
            wall_vol += len * w.thickness_m * w.height_m;
        }
        for r in &lvl.rooms {
            floor_area += r.area_m2();
        }
        door_cnt += lvl.doors.len();
        win_cnt += lvl.windows.len();
    }

    let items = [
        ("1", "Brickwork in Superstructure (Masonry U=2.1 W/m2K)", wall_vol, "m3", 6850.0, 240.0),
        ("2", "Flooring & Finishing", floor_area, "m2", 1450.0, 18.0),
        ("3", "RCC Slab & Structural Frame", floor_area * 0.15, "m3", 8200.0, 360.0),
        ("4", "Timber/Flush Doors with Frames", door_cnt as f64, "nos", 14500.0, 45.0),
        ("5", "Glazed Aluminum/UPVC Windows", win_cnt as f64, "nos", 9800.0, 62.0),
    ];

    for (code, desc, qty, unit, rate, co2_per_unit) in items {
        let amt = qty * rate;
        let co2 = qty * co2_per_unit;
        total += amt;
        total_carbon += co2;
        csv.push_str(&format!("{code},{desc},{qty:.2},{unit},{rate:.2},{amt:.2},{co2:.1}\n"));
    }
    csv.push_str(&format!(",TOTAL ESTIMATED COST & CARBON,,,INR,{total:.2},{total_carbon:.1} kgCO2e\n"));

    if let Some(p) = std::path::Path::new(out_path).parent() {
        let _ = fs::create_dir_all(p);
    }
    if fs::write(out_path, csv).is_ok() {
        println!("  Exported Cost BOQ CSV  -> {} (Total: INR {:.0})", out_path, total);
    }
}

/// Exports a composed A2 Architectural Sheet (Plan + Elevation + Section + North Arrow + Scale Bar + Title Block).
pub fn export_sheet_svg(b: &Building, out_path: &str) {
    let total_area: f64 = b.levels.iter().flat_map(|l| l.rooms.iter()).map(|r| r.area_m2()).sum();
    let plan_raw = fs::read_to_string("out/plan.svg").unwrap_or_default();
    let elev_raw = fs::read_to_string("out/elevation.svg").unwrap_or_default();
    let sec_raw = fs::read_to_string("out/section.svg").unwrap_or_default();

    let mut sheet = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1680 1188" style="background:#ffffff;font-family:monospace">"##,
    );
    // Outer sheet border & inner frame
    sheet.push_str(r##"<rect x="20" y="20" width="1640" height="1148" fill="none" stroke="#0f172a" stroke-width="2.5"/>"##);
    sheet.push_str(r##"<rect x="28" y="28" width="1624" height="1132" fill="none" stroke="#0f172a" stroke-width="0.8"/>"##);

    // Embedded viewports (Plan left, Elevation top-right, Section mid-right)
    sheet.push_str(&format!(r##"<svg x="40" y="40" width="940" height="1080">{}</svg>"##, plan_raw));
    sheet.push_str(&format!(r##"<svg x="1000" y="40" width="640" height="440">{}</svg>"##, elev_raw));
    sheet.push_str(&format!(r##"<svg x="1000" y="500" width="640" height="440">{}</svg>"##, sec_raw));

    // North Arrow
    sheet.push_str(r##"<g transform="translate(1580,990)">
        <circle cx="0" cy="0" r="24" fill="none" stroke="#0f172a" stroke-width="1.5"/>
        <polygon points="0,-20 6,8 0,2 -6,8" fill="#0f172a"/>
        <text x="-4" y="-28" font-size="12" font-weight="bold" fill="#0f172a">N</text>
    </g>"##);

    // Scale Bar (0..5m)
    sheet.push_str(r##"<g transform="translate(1010,985)">
        <rect x="0" y="0" width="45" height="8" fill="#0f172a"/><rect x="45" y="0" width="45" height="8" fill="#fff" stroke="#0f172a"/>
        <rect x="90" y="0" width="45" height="8" fill="#0f172a"/><rect x="135" y="0" width="45" height="8" fill="#fff" stroke="#0f172a"/>
        <text x="0" y="24" font-size="11" fill="#0f172a">0m</text><text x="85" y="24" font-size="11" fill="#0f172a">2m</text><text x="172" y="24" font-size="11" fill="#0f172a">4m</text>
    </g>"##);

    // Title Block
    sheet.push_str(&format!(
        r##"<g transform="translate(1000,1030)">
            <rect x="0" y="0" width="640" height="120" fill="#f8fafc" stroke="#0f172a" stroke-width="1.5"/>
            <line x1="0" y1="40" x2="640" y2="40" stroke="#0f172a" stroke-width="1"/>
            <line x1="420" y1="40" x2="420" y2="120" stroke="#0f172a" stroke-width="1"/>
            <text x="16" y="26" font-size="16" font-weight="bold" fill="#0f172a">PROJECT: {} — ARCHITECTURAL WORKING SHEET (A2)</text>
            <text x="16" y="68" font-size="12" fill="#334155">DRAWING: FLOOR PLAN, SOUTH ELEVATION &amp; SECTION A-A</text>
            <text x="16" y="96" font-size="12" fill="#334155">TOTAL FLOOR AREA: {:.1} m² | LEVELS: {}</text>
            <text x="436" y="68" font-size="12" fill="#0f172a">SCALE: 1:100</text>
            <text x="436" y="96" font-size="12" fill="#0f172a">SHEET: A-101</text>
        </g>"##,
        b.name, total_area, b.levels.len()
    ));

    // Door & Window Schedule Table on Sheet
    let mut sy = 960.0;
    sheet.push_str(r##"<text x="40" y="942" font-size="12" font-weight="bold" fill="#0f172a">OPENINGS SCHEDULE (DOORS &amp; WINDOWS)</text>"##);
    for lvl in &b.levels {
        for d in &lvl.doors {
            if sy > 1140.0 { break; }
            sheet.push_str(&format!(
                r##"<text x="40" y="{sy:.0}" font-size="11" fill="#334155">{} | Door {} | {:.2}m x {:.2}m | {}</text>"##,
                lvl.name, d.name, d.width_m, d.height_m, d.material
            ));
            sy += 16.0;
        }
        for w in &lvl.windows {
            if sy > 1140.0 { break; }
            sheet.push_str(&format!(
                r##"<text x="480" y="{sy:.0}" font-size="11" fill="#334155">{} | Window {} | {:.2}m x {:.2}m (Sill {:.2}m)</text>"##,
                lvl.name, w.name, w.width_m, w.height_m, w.sill_m
            ));
            sy += 16.0;
        }
    }

    sheet.push_str("</svg>");
    if let Some(p) = std::path::Path::new(out_path).parent() {
        let _ = fs::create_dir_all(p);
    }
    if fs::write(out_path, sheet).is_ok() {
        println!("  Exported A2 Sheet SVG  -> {}", out_path);
    }
}
