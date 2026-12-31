use crate::ast::Building;
use crate::geom3d::wall_miter_quad;
use std::fmt::Write;
use std::fs;

fn dxf_line(out: &mut String, layer: &str, x1: f64, y1: f64, x2: f64, y2: f64) {
    let _ = writeln!(
        out,
        "0\nLINE\n8\n{layer}\n10\n{x1:.4}\n20\n{y1:.4}\n30\n0.0\n11\n{x2:.4}\n21\n{y2:.4}\n31\n0.0"
    );
}

fn dxf_text(out: &mut String, layer: &str, x: f64, y: f64, h: f64, text: &str) {
    let _ = writeln!(
        out,
        "0\nTEXT\n8\n{layer}\n10\n{x:.4}\n20\n{y:.4}\n30\n0.0\n40\n{h:.3}\n1\n{text}"
    );
}

/// Exports all levels of a Building to an AutoCAD-compatible ASCII DXF (meters, Y-up).
pub fn export_dxf(b: &Building, out_path: &str) {
    let mut dxf = String::from("0\nSECTION\n2\nHEADER\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n");
    let (plot_w, plot_d) = b.site.as_ref().map(|s| (s.width_m, s.depth_m)).unwrap_or((15.0, 20.0));
    let (sb_l, sb_f) = b.site.as_ref().map(|s| (s.setback_left, s.setback_front)).unwrap_or((1.5, 3.0));

    for (idx, lvl) in b.levels.iter().enumerate() {
        let bx = (idx as f64) * (plot_w + 4.0);
        // Flip Y for CAD coordinates (North = +Y)
        let y_cad = |y_plan: f64| plot_d - y_plan;

        // Site boundary
        dxf_line(&mut dxf, "SITE", bx, 0.0, bx + plot_w, 0.0);
        dxf_line(&mut dxf, "SITE", bx + plot_w, 0.0, bx + plot_w, plot_d);
        dxf_line(&mut dxf, "SITE", bx + plot_w, plot_d, bx, plot_d);
        dxf_line(&mut dxf, "SITE", bx, plot_d, bx, 0.0);
        dxf_text(&mut dxf, "TEXT", bx, plot_d + 0.8, 0.45, &format!("{} - LEVEL: {}", b.name, lvl.name));

        // Rooms
        for r in &lvl.rooms {
            let rx = bx + sb_l + r.x + 0.3;
            let ry = y_cad(sb_f + r.y + 0.6);
            dxf_text(&mut dxf, "TEXT", rx, ry, 0.25, &format!("{} ({:.1} m2)", r.name, r.area_m2()));
        }

        // Walls (arc-sampled for curved walls, mitered quads for straight/diagonal walls)
        for w in &lvl.walls {
            if w.bulge.abs() > 1e-4 {
                let steps = 24usize;
                let h = w.thickness_m * 0.5;
                let mut outer = Vec::with_capacity(steps + 1);
                let mut inner = Vec::with_capacity(steps + 1);
                for i in 0..=steps {
                    let t = i as f64 / steps as f64;
                    let ((px, py), (tx, ty)) = crate::csg::wall_point_at(w, t);
                    let (nx, ny) = (-ty * h, tx * h);
                    outer.push((bx + sb_l + px + nx, y_cad(sb_f + py + ny)));
                    inner.push((bx + sb_l + px - nx, y_cad(sb_f + py - ny)));
                }
                for i in 0..steps {
                    dxf_line(&mut dxf, "WALLS", outer[i].0, outer[i].1, outer[i + 1].0, outer[i + 1].1);
                    dxf_line(&mut dxf, "WALLS", inner[i].0, inner[i].1, inner[i + 1].0, inner[i + 1].1);
                }
                dxf_line(&mut dxf, "WALLS", outer[0].0, outer[0].1, inner[0].0, inner[0].1);
                dxf_line(&mut dxf, "WALLS", outer[steps].0, outer[steps].1, inner[steps].0, inner[steps].1);
            } else {
                let quad = wall_miter_quad(w, &lvl.walls);
                for i in 0..4 {
                    let p1 = quad[i];
                    let p2 = quad[(i + 1) % 4];
                    dxf_line(
                        &mut dxf,
                        "WALLS",
                        bx + sb_l + p1.0,
                        y_cad(sb_f + p1.1),
                        bx + sb_l + p2.0,
                        y_cad(sb_f + p2.1),
                    );
                }
            }
        }
    }

    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    if let Some(p) = std::path::Path::new(out_path).parent() {
        let _ = fs::create_dir_all(p);
    }
    if fs::write(out_path, dxf).is_ok() {
        println!("  Exported CAD DXF       -> {}", out_path);
    }
}
