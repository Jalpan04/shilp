use crate::ast::{Building, DoorPlacement, Level, Room, WallSegment};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Solid3D {
    pub id: String,
    pub category: String, // "Wall", "Slab", "Column", "Beam", "Door", "Window", "Stair", "Roof"
    pub level: String,
    pub x1: f64,
    pub y1: f64,
    pub z1: f64,
    pub x2: f64,
    pub y2: f64,
    pub z2: f64,
    pub is_exterior: bool,
    pub poly: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Serialize)]
pub struct CutPrimitive2D {
    pub id: String,
    pub category: String,
    pub cut_state: String, // "Cut" (heavy pen), "Below" (medium pen), "Overhead" (dashed pen)
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectedFace2D {
    pub id: String,
    pub category: String,
    pub depth: f64, // Distance from camera for painter's algorithm / depth line-weight
    pub u1: f64,
    pub v1: f64,
    pub u2: f64,
    pub v2: f64,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub enum CardinalView {
    North, // Looking South (-Y)
    South, // Looking North (+Y)
    East,  // Looking West (-X)
    West,  // Looking East (+X)
}

/// Computes the 4 mitered footprint corners of a wall segment against connected walls.
pub fn wall_miter_quad(w: &WallSegment, all_walls: &[WallSegment]) -> [(f64, f64); 4] {
    let dx = w.x2 - w.x1;
    let dy = w.y2 - w.y1;
    let len = dx.hypot(dy);
    if len <= 1e-6 {
        return [(w.x1, w.y1); 4];
    }
    let ux = dx / len;
    let uy = dy / len;
    let nx = -uy;
    let ny = ux;
    let h = w.thickness_m / 2.0;

    let miter_at = |end_pt: (f64, f64), out_dir: (f64, f64), side_n: (f64, f64)| -> (f64, f64) {
        let p1 = (end_pt.0 + side_n.0 * h, end_pt.1 + side_n.1 * h);
        for other in all_walls {
            if other.id == w.id { continue; }
            let d1 = (other.x1 - end_pt.0).hypot(other.y1 - end_pt.1);
            let d2 = (other.x2 - end_pt.0).hypot(other.y2 - end_pt.1);
            let (vx, vy) = if d1 < 1e-3 {
                (other.x2 - other.x1, other.y2 - other.y1)
            } else if d2 < 1e-3 {
                (other.x1 - other.x2, other.y1 - other.y2)
            } else {
                continue;
            };
            let vlen = vx.hypot(vy);
            if vlen <= 1e-6 { continue; }
            let vx = vx / vlen;
            let vy = vy / vlen;
            let denom = out_dir.0 * vy - out_dir.1 * vx;
            if denom.abs() < 1e-3 { continue; }

            let h2 = other.thickness_m / 2.0;
            // n_out is 90 deg CCW from out_dir (which points away from end_pt, just like v)
            let n_out_x = -out_dir.1;
            let n_out_y = out_dir.0;
            let s_other = if (side_n.0 * n_out_x + side_n.1 * n_out_y) > 0.0 { -1.0 } else { 1.0 };
            let mx = -vy * s_other;
            let my = vx * s_other;
            let p2 = (end_pt.0 + mx * h2, end_pt.1 + my * h2);
            let t = ((p2.0 - p1.0) * vy - (p2.1 - p1.1) * vx) / denom;
            if t.abs() <= 3.0 * h {
                return (p1.0 + out_dir.0 * t, p1.1 + out_dir.1 * t);
            }
        }
        p1
    };

    let a = (w.x1, w.y1);
    let b = (w.x2, w.y2);
    [
        miter_at(a, (ux, uy), (-nx, -ny)),
        miter_at(b, (-ux, -uy), (-nx, -ny)),
        miter_at(b, (-ux, -uy), (nx, ny)),
        miter_at(a, (ux, uy), (nx, ny)),
    ]
}

fn room_wall_mid(r: &Room, dir: &str) -> Option<(f64, f64)> {
    match dir {
        "North" => Some((r.x + r.width_m / 2.0, r.y)),
        "South" => Some((r.x + r.width_m / 2.0, r.y + r.depth_m)),
        "West" => Some((r.x, r.y + r.depth_m / 2.0)),
        "East" => Some((r.x + r.width_m, r.y + r.depth_m / 2.0)),
        _ => None,
    }
}

fn collect_openings(lvl: &Level, z_floor: f64) -> Vec<(f64, f64, f64, f64, f64)> {
    let mut ops = Vec::new();
    for d in &lvl.doors {
        let pt = match &d.placement {
            DoorPlacement::ExteriorWall(rname, dir) => {
                lvl.rooms.iter().find(|r| r.name == *rname).and_then(|r| room_wall_mid(r, dir))
            }
            DoorPlacement::Between(a, b) => {
                let ra = lvl.rooms.iter().find(|r| r.name == *a);
                let rb = lvl.rooms.iter().find(|r| r.name == *b);
                match (ra, rb) {
                    (Some(ra), Some(rb)) => {
                        if (ra.x + ra.width_m - rb.x).abs() < 0.05 || (rb.x + rb.width_m - ra.x).abs() < 0.05 {
                            let x = if (ra.x + ra.width_m - rb.x).abs() < 0.05 { rb.x } else { ra.x };
                            let y = (ra.y.max(rb.y) + (ra.y + ra.depth_m).min(rb.y + rb.depth_m)) / 2.0;
                            Some((x, y))
                        } else if (ra.y + ra.depth_m - rb.y).abs() < 0.05 || (rb.y + rb.depth_m - ra.y).abs() < 0.05 {
                            let y = if (ra.y + ra.depth_m - rb.y).abs() < 0.05 { rb.y } else { ra.y };
                            let x = (ra.x.max(rb.x) + (ra.x + ra.width_m).min(rb.x + rb.width_m)) / 2.0;
                            Some((x, y))
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            }
            DoorPlacement::OnWall { .. } => None,
        };
        if let Some((cx, cy)) = pt {
            ops.push((cx, cy, d.width_m, z_floor, z_floor + d.height_m));
        }
    }
    for win in &lvl.windows {
        if win.wall_dir == "ON_WALL" { continue; }
        if let Some((cx, cy)) = lvl.rooms.iter().find(|r| r.name == win.room).and_then(|r| room_wall_mid(r, &win.wall_dir)) {
            ops.push((cx, cy, win.width_m, z_floor + win.sill_m, z_floor + win.sill_m + win.height_m));
        }
    }
    ops
}

/// Lowers an evaluated Building AST into watertight 3D bounding solids.
pub fn build_3d_solids(b: &Building) -> Vec<Solid3D> {
    let mut solids = Vec::new();

    for lvl in &b.levels {
        let z_floor = lvl.elevation_m;
        let z_ceil = lvl.elevation_m + lvl.height_m;
        let slab_thick = 0.25;

        // 1. Structural Floor Slabs (per room footprint)
        for r in &lvl.rooms {
            solids.push(Solid3D {
                id: format!("Slab_{}_{}", lvl.name, r.name),
                category: "Slab".into(),
                level: lvl.name.clone(),
                x1: r.x,
                y1: r.y,
                z1: z_floor - slab_thick,
                x2: r.x + r.width_m,
                y2: r.y + r.depth_m,
                z2: z_floor,
                is_exterior: false,
                poly: r.points.clone(),
            });
        }

        let openings = collect_openings(lvl, z_floor);

        // 2. Walls (extruded from z_floor to z_ceil with mitered corner joins, smooth arcs, and true 3D cutouts)
        for w in &lvl.walls {
            // Check for explicit arc-length CSG openings attached directly via `on WallName`
            let mut csg_ops: Vec<crate::csg::WallOpening> = Vec::new();
            let w_arc_len = crate::csg::wall_arc_length(w);
            for d in &lvl.doors {
                if let DoorPlacement::OnWall { wall, offset_m } = &d.placement {
                    if w.id == *wall || w.id.ends_with(&format!("_{}", wall)) {
                        let off = offset_m.unwrap_or_else(|| ((w_arc_len - d.width_m) * 0.5).max(0.0));
                        csg_ops.push(crate::csg::WallOpening {
                            id: d.name.clone(),
                            offset_m: off,
                            width_m: d.width_m,
                            sill_m: 0.0,
                            height_m: d.height_m,
                        });
                    }
                }
            }
            for win in &lvl.windows {
                if win.wall_dir == "ON_WALL" && (w.id == win.room || w.id.ends_with(&format!("_{}", win.room))) {
                    let off = win.wall_offset_m.unwrap_or_else(|| ((w_arc_len - win.width_m) * 0.5).max(0.0));
                    csg_ops.push(crate::csg::WallOpening {
                        id: win.name.clone(),
                        offset_m: off,
                        width_m: win.width_m,
                        sill_m: win.sill_m,
                        height_m: win.height_m,
                    });
                }
            }
            if !csg_ops.is_empty() {
                solids.extend(crate::csg::subtract_openings(w, &lvl.name, z_floor, &csg_ops));
                continue;
            }
            let half_t = w.thickness_m / 2.0;
            if w.bulge.abs() <= 1e-4 {
                let (dx, dy) = (w.x2 - w.x1, w.y2 - w.y1);
                let len = dx.hypot(dy);
                if len > 1e-4 {
                    let (ux, uy) = (dx / len, dy / len);
                    let (nx, ny) = (-uy * half_t, ux * half_t);
                    let mut wall_ops: Vec<(f64, f64, f64, f64)> = openings.iter().filter_map(|&(cx, cy, ow, zb, zt)| {
                        let t = (cx - w.x1) * ux + (cy - w.y1) * uy;
                        let perp = ((cx - w.x1) * (-uy) + (cy - w.y1) * ux).abs();
                        if perp < 0.15 && t > 0.0 && t < len {
                            Some(((t - ow / 2.0).max(0.02), (t + ow / 2.0).min(len - 0.02), zb, zt))
                        } else {
                            None
                        }
                    }).collect();
                    wall_ops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

                    if !wall_ops.is_empty() {
                        let full_quad = wall_miter_quad(w, &lvl.walls);
                        let seg_poly = |t0: f64, t1: f64| -> Vec<(f64, f64)> {
                            let p0 = if t0 <= 1e-4 { full_quad[0] } else { (w.x1 + ux * t0 - nx, w.y1 + uy * t0 - ny) };
                            let p1 = if t1 >= len - 1e-4 { full_quad[1] } else { (w.x1 + ux * t1 - nx, w.y1 + uy * t1 - ny) };
                            let p2 = if t1 >= len - 1e-4 { full_quad[2] } else { (w.x1 + ux * t1 + nx, w.y1 + uy * t1 + ny) };
                            let p3 = if t0 <= 1e-4 { full_quad[3] } else { (w.x1 + ux * t0 + nx, w.y1 + uy * t0 + ny) };
                            vec![p0, p1, p2, p3]
                        };
                        let mut push_seg = |suffix: &str, t0: f64, t1: f64, z_a: f64, z_b: f64| {
                            if t1 - t0 < 0.01 || z_b - z_a < 0.01 { return; }
                            let poly = seg_poly(t0, t1);
                            let x1 = poly.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                            let x2 = poly.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
                            let y1 = poly.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                            let y2 = poly.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
                            solids.push(Solid3D {
                                id: format!("{}_{}", w.id, suffix),
                                category: "Wall".into(),
                                level: lvl.name.clone(),
                                x1, y1, z1: z_a, x2, y2, z2: z_b,
                                is_exterior: w.is_exterior,
                                poly,
                            });
                        };
                        let mut cursor = 0.0;
                        for (idx, (t0, t1, zb, zt)) in wall_ops.into_iter().enumerate() {
                            if t0 > cursor {
                                push_seg(&format!("s{}", idx), cursor, t0, z_floor, z_ceil);
                            }
                            if zb > z_floor + 0.01 {
                                push_seg(&format!("sill{}", idx), t0, t1, z_floor, zb);
                            }
                            if zt < z_ceil - 0.01 {
                                push_seg(&format!("hdr{}", idx), t0, t1, zt, z_ceil);
                            }
                            cursor = cursor.max(t1);
                        }
                        if cursor < len {
                            push_seg("end", cursor, len, z_floor, z_ceil);
                        }
                        continue;
                    }
                }
            }
            let poly = if w.bulge.abs() > 1e-4 {
                let (dx, dy) = (w.x2 - w.x1, w.y2 - w.y1);
                let len = dx.hypot(dy);
                if len > 1e-4 {
                    let (mx, my) = ((w.x1 + w.x2) / 2.0, (w.y1 + w.y2) / 2.0);
                    let (nx, ny) = (-dy / len, dx / len);
                    let c = len / 2.0;
                    let b = w.bulge.abs();
                    let r = (c * c + b * b) / (2.0 * b);
                    let sign = w.bulge.signum();
                    let cx = mx - nx * sign * (r - b);
                    let cy = my - ny * sign * (r - b);
                    let a1 = (w.y1 - cy).atan2(w.x1 - cx);
                    let a2 = (w.y2 - cy).atan2(w.x2 - cx);
                    let mut da = a2 - a1;
                    while da > std::f64::consts::PI { da -= 2.0 * std::f64::consts::PI; }
                    while da < -std::f64::consts::PI { da += 2.0 * std::f64::consts::PI; }
                    let (r_out, r_in) = (r + half_t, (r - half_t).max(0.01));
                    let steps = 48usize;
                    let mut pts = Vec::with_capacity(2 * (steps + 1));
                    for i in 0..=steps {
                        let t = a1 + da * (i as f64 / steps as f64);
                        pts.push((cx + r_out * t.cos(), cy + r_out * t.sin()));
                    }
                    for i in (0..=steps).rev() {
                        let t = a1 + da * (i as f64 / steps as f64);
                        pts.push((cx + r_in * t.cos(), cy + r_in * t.sin()));
                    }
                    pts
                } else {
                    vec![]
                }
            } else {
                wall_miter_quad(w, &lvl.walls).to_vec()
            };
            let (min_x, max_x, min_y, max_y) = if !poly.is_empty() {
                (
                    poly.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
                    poly.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max),
                    poly.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
                    poly.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max),
                )
            } else {
                (
                    w.x1.min(w.x2) - half_t,
                    w.x1.max(w.x2) + half_t,
                    w.y1.min(w.y2) - half_t,
                    w.y1.max(w.y2) + half_t,
                )
            };

            solids.push(Solid3D {
                id: w.id.clone(),
                category: "Wall".into(),
                level: lvl.name.clone(),
                x1: min_x,
                y1: min_y,
                z1: z_floor,
                x2: max_x,
                y2: max_y,
                z2: z_ceil,
                is_exterior: w.is_exterior,
                poly,
            });
        }

        // 3. Columns
        for c in &lvl.columns {
            solids.push(Solid3D {
                id: c.name.clone(),
                category: "Column".into(),
                level: lvl.name.clone(),
                x1: c.x - c.width_m / 2.0,
                y1: c.y - c.depth_m / 2.0,
                z1: z_floor,
                x2: c.x + c.width_m / 2.0,
                y2: c.y + c.depth_m / 2.0,
                z2: z_ceil,
                is_exterior: false,
                poly: vec![],
            });
        }

        // 3b. Structural Beams (at ceiling soffit)
        for bm in &lvl.beams {
            let (dx, dy) = (bm.x2 - bm.x1, bm.y2 - bm.y1);
            let len = dx.hypot(dy);
            let half_w = bm.width_m / 2.0;
            let poly = if len > 1e-4 {
                let (nx, ny) = (-dy / len * half_w, dx / len * half_w);
                vec![
                    (bm.x1 - nx, bm.y1 - ny), (bm.x2 - nx, bm.y2 - ny),
                    (bm.x2 + nx, bm.y2 + ny), (bm.x1 + nx, bm.y1 + ny),
                ]
            } else { vec![] };
            let _ = &bm.material;
            solids.push(Solid3D {
                id: bm.name.clone(),
                category: "Beam".into(),
                level: lvl.name.clone(),
                x1: bm.x1.min(bm.x2) - half_w, y1: bm.y1.min(bm.y2) - half_w, z1: z_ceil - bm.depth_m,
                x2: bm.x1.max(bm.x2) + half_w, y2: bm.y1.max(bm.y2) + half_w, z2: z_ceil,
                is_exterior: false,
                poly,
            });
        }

        // 4. Windows (positioned at exact sill_m to sill_m + height_m)
        for win in &lvl.windows {
            if let Some(r) = lvl.rooms.iter().find(|r| r.name == win.room) {
                let (x1, y1, x2, y2) = match win.wall_dir.as_str() {
                    "North" => (r.x + r.width_m / 2.0 - win.width_m / 2.0, r.y - 0.12, r.x + r.width_m / 2.0 + win.width_m / 2.0, r.y + 0.12),
                    "South" => (r.x + r.width_m / 2.0 - win.width_m / 2.0, r.y + r.depth_m - 0.12, r.x + r.width_m / 2.0 + win.width_m / 2.0, r.y + r.depth_m + 0.12),
                    "West"  => (r.x - 0.12, r.y + r.depth_m / 2.0 - win.width_m / 2.0, r.x + 0.12, r.y + r.depth_m / 2.0 + win.width_m / 2.0),
                    "East"  => (r.x + r.width_m - 0.12, r.y + r.depth_m / 2.0 - win.width_m / 2.0, r.x + r.width_m + 0.12, r.y + r.depth_m / 2.0 + win.width_m / 2.0),
                    _ => continue,
                };
                solids.push(Solid3D {
                    id: win.name.clone(),
                    category: "Window".into(),
                    level: lvl.name.clone(),
                    x1,
                    y1,
                    z1: z_floor + win.sill_m,
                    x2,
                    y2,
                    z2: z_floor + win.sill_m + win.height_m,
                    is_exterior: true,
                    poly: vec![],
                });
            }
        }
    }

    // 5. Stair Treads (Straight, L-shaped, or U-shaped multi-flight with landing)
    for s in &b.stairs {
        if let Some(lvl) = b.levels.iter().find(|l| l.name == s.from_lvl) {
            let steps = (lvl.height_m / s.riser_m).ceil() as usize;
            let split = if s.shape == "L" || s.shape == "U" { steps / 2 } else { steps };
            for i in 0..split {
                let z_step_top = lvl.elevation_m + ((i + 1) as f64) * s.riser_m;
                let y_step = s.y + (i as f64) * s.tread_m;
                solids.push(Solid3D {
                    id: format!("{}_step_{}", s.name, i + 1),
                    category: "Stair".into(),
                    level: lvl.name.clone(),
                    x1: s.x, y1: y_step, z1: z_step_top - s.riser_m,
                    x2: s.x + s.width_m, y2: y_step + s.tread_m, z2: z_step_top,
                    is_exterior: false,
                    poly: vec![],
                });
            }
            if split < steps {
                let land_y = s.y + (split as f64) * s.tread_m;
                let land_z = lvl.elevation_m + (split as f64) * s.riser_m;
                let land_w = if s.shape == "U" { s.width_m * 2.0 + 0.15 } else { s.width_m };
                solids.push(Solid3D {
                    id: format!("{}_landing", s.name),
                    category: "Stair".into(),
                    level: lvl.name.clone(),
                    x1: s.x, y1: land_y, z1: land_z - 0.15,
                    x2: s.x + land_w, y2: land_y + s.width_m, z2: land_z,
                    is_exterior: false,
                    poly: vec![],
                });
                for i in split..steps {
                    let k = i - split;
                    let z_step_top = lvl.elevation_m + ((i + 1) as f64) * s.riser_m;
                    let (sx1, sy1, sx2, sy2) = if s.shape == "U" {
                        let y_back = land_y - ((k + 1) as f64) * s.tread_m;
                        (s.x + s.width_m + 0.15, y_back, s.x + 2.0 * s.width_m + 0.15, y_back + s.tread_m)
                    } else {
                        let x_turn = s.x + s.width_m + (k as f64) * s.tread_m;
                        (x_turn, land_y, x_turn + s.tread_m, land_y + s.width_m)
                    };
                    solids.push(Solid3D {
                        id: format!("{}_step_{}", s.name, i + 1),
                        category: "Stair".into(),
                        level: lvl.name.clone(),
                        x1: sx1, y1: sy1, z1: z_step_top - s.riser_m,
                        x2: sx2, y2: sy2, z2: z_step_top,
                        is_exterior: false,
                        poly: vec![],
                    });
                }
            }
        }
    }

    // 5c. Cantilevered Balconies + 900mm Parapet Railings
    for bal in &b.balconies {
        solids.push(Solid3D {
            id: format!("Balcony_{}", bal.name),
            category: "Slab".into(),
            level: "Balcony".into(),
            x1: bal.x, y1: bal.y, z1: bal.z_m - 0.15,
            x2: bal.x + bal.width_m, y2: bal.y + bal.depth_m, z2: bal.z_m,
            is_exterior: true,
            poly: vec![],
        });
        solids.push(Solid3D {
            id: format!("BalconyRail_{}", bal.name),
            category: "Wall".into(),
            level: "Balcony".into(),
            x1: bal.x, y1: bal.y + bal.depth_m - 0.08, z1: bal.z_m,
            x2: bal.x + bal.width_m, y2: bal.y + bal.depth_m, z2: bal.z_m + 0.9,
            is_exterior: true,
            poly: vec![],
        });
    }

    // 6. Roofs (pitched/overhang cap over top level)
    if let (Some(roof), Some(top)) = (b.roofs.first(), b.levels.last()) {
        if !top.rooms.is_empty() {
            let min_x = top.rooms.iter().map(|r| r.x).fold(f64::INFINITY, f64::min) - roof.overhang_m;
            let max_x = top.rooms.iter().map(|r| r.x + r.width_m).fold(f64::NEG_INFINITY, f64::max) + roof.overhang_m;
            let min_y = top.rooms.iter().map(|r| r.y).fold(f64::INFINITY, f64::min) - roof.overhang_m;
            let max_y = top.rooms.iter().map(|r| r.y + r.depth_m).fold(f64::NEG_INFINITY, f64::max) + roof.overhang_m;
            let z_base = top.elevation_m + top.height_m;
            let rise = ((max_y - min_y) / 2.0) * roof.slope_deg.to_radians().tan().max(0.15);
            solids.push(Solid3D {
                id: roof.name.clone(),
                category: "Roof".into(),
                level: top.name.clone(),
                x1: min_x, y1: min_y, z1: z_base,
                x2: max_x, y2: max_y, z2: z_base + rise.max(0.25),
                is_exterior: true,
                poly: vec![],
            });
        }
    }

    solids
}

/// Slices 3D solids at a horizontal floor-plan cut plane (typically FFL + 1.20m)
/// classifying every solid into Cut, Below (projection), or Overhead (dashed).
pub fn slice_horizontal_plan(solids: &[Solid3D], level_name: &str, cut_z: f64) -> Vec<CutPrimitive2D> {
    let mut out = Vec::new();
    for s in solids {
        if s.level != level_name {
            continue;
        }
        let cut_state = if s.z1 <= cut_z && s.z2 >= cut_z {
            "Cut"
        } else if s.z2 < cut_z {
            "Below"
        } else {
            "Overhead"
        };
        out.push(CutPrimitive2D {
            id: s.id.clone(),
            category: s.category.clone(),
            cut_state: cut_state.into(),
            x1: s.x1,
            y1: s.y1,
            x2: s.x2,
            y2: s.y2,
        });
    }
    out
}

/// Slices 3D solids along a vertical architectural section plane (axis = "X" or "Y").
pub fn slice_vertical_section(solids: &[Solid3D], axis: &str, cut_pos: f64) -> Vec<CutPrimitive2D> {
    let mut out = Vec::new();
    for s in solids {
        if axis == "Y" {
            // Section looking North along Y = cut_pos -> projects (X, Z)
            if s.y1 <= cut_pos && s.y2 >= cut_pos {
                out.push(CutPrimitive2D {
                    id: s.id.clone(),
                    category: s.category.clone(),
                    cut_state: "Cut".into(),
                    x1: s.x1,
                    y1: s.z1,
                    x2: s.x2,
                    y2: s.z2,
                });
            } else if s.y1 > cut_pos {
                out.push(CutPrimitive2D {
                    id: s.id.clone(),
                    category: s.category.clone(),
                    cut_state: "Below".into(), // Elevation beyond cut line
                    x1: s.x1,
                    y1: s.z1,
                    x2: s.x2,
                    y2: s.z2,
                });
            }
        } else {
            // Section looking East along X = cut_pos -> projects (Y, Z)
            if s.x1 <= cut_pos && s.x2 >= cut_pos {
                out.push(CutPrimitive2D {
                    id: s.id.clone(),
                    category: s.category.clone(),
                    cut_state: "Cut".into(),
                    x1: s.y1,
                    y1: s.z1,
                    x2: s.y2,
                    y2: s.z2,
                });
            } else if s.x1 > cut_pos {
                out.push(CutPrimitive2D {
                    id: s.id.clone(),
                    category: s.category.clone(),
                    cut_state: "Below".into(),
                    x1: s.y1,
                    y1: s.z1,
                    x2: s.y2,
                    y2: s.z2,
                });
            }
        }
    }
    out
}

/// Projects 3D solids onto an exterior orthographic elevation plane with back-to-front depth sorting.
pub fn project_elevation(solids: &[Solid3D], view: CardinalView) -> Vec<ProjectedFace2D> {
    let mut faces = Vec::new();
    for s in solids {
        if !s.is_exterior && s.category != "Slab" && s.category != "Roof" {
            continue;
        }
        let (u1, u2, depth) = match view {
            CardinalView::South => (s.x1, s.x2, -s.y2), // Looking North (+Y); larger Y is further away
            CardinalView::North => (-s.x2, -s.x1, s.y1),
            CardinalView::East  => (s.y1, s.y2, -s.x2),
            CardinalView::West  => (-s.y2, -s.y1, s.x1),
        };
        faces.push(ProjectedFace2D {
            id: s.id.clone(),
            category: s.category.clone(),
            depth,
            u1,
            v1: s.z1,
            u2,
            v2: s.z2,
        });
    }
    // Sort back-to-front so foreground walls/windows naturally occlude background elements
    faces.sort_by(|a, b| b.depth.partial_cmp(&a.depth).unwrap_or(std::cmp::Ordering::Equal));
    faces
}

fn triangulate_poly(pts: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 { return vec![]; }
    let area2: f64 = (0..n).map(|i| {
        let j = (i + 1) % n;
        pts[i].0 * pts[j].1 - pts[j].0 * pts[i].1
    }).sum();
    let mut idx: Vec<usize> = if area2 >= 0.0 { (0..n).collect() } else { (0..n).rev().collect() };
    let mut tris = Vec::new();
    let cross = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let in_tri = |p: (f64, f64), a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
        cross(a, b, p) >= -1e-9 && cross(b, c, p) >= -1e-9 && cross(c, a, p) >= -1e-9
    };

    let mut guard = 0;
    while idx.len() > 3 && guard < n * n {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for i in 0..m {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            if cross(pts[ia], pts[ib], pts[ic]) <= 1e-9 { continue; }
            let empty = idx.iter().all(|&k| k == ia || k == ib || k == ic || !in_tri(pts[k], pts[ia], pts[ib], pts[ic]));
            if empty {
                tris.push([ia, ib, ic]);
                idx.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped { break; }
    }
    if idx.len() == 3 {
        tris.push([idx[0], idx[1], idx[2]]);
    }
    tris
}

/// Exports compiled 3D solids, domes, ramps, and sloped site terrain as a Wavefront OBJ mesh.
pub fn export_obj(building: &Building, solids: &[Solid3D], out_path: &str) {
    let domes = &building.domes;
    use std::fmt::Write;
    let mut obj = String::from("# Shilp 3D Model Export\n");
    let mut v_offset = 1usize;

    for s in solids {
        let _ = writeln!(obj, "o {}_{}", s.category, s.id);
        let (z1, z2) = (s.z1.min(s.z2), s.z1.max(s.z2));

        if s.category == "Roof" {
            let (x1, x2) = (s.x1.min(s.x2), s.x1.max(s.x2));
            let (y1, y2) = (s.y1.min(s.y2), s.y1.max(s.y2));
            let ym = (y1 + y2) / 2.0;
            let verts = [
                (x1, y1, z1), (x2, y1, z1), (x2, y2, z1), (x1, y2, z1),
                (x1, ym, z2), (x2, ym, z2),
            ];
            for (x, y, z) in verts {
                let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z, y);
            }
            for (a, b, c, d) in [(0, 1, 5, 4), (2, 3, 4, 5), (0, 3, 2, 1)] {
                let _ = writeln!(obj, "f {} {} {} {}", v_offset + a, v_offset + b, v_offset + c, v_offset + d);
            }
            for (a, b, c) in [(0, 4, 3), (1, 2, 5)] {
                let _ = writeln!(obj, "f {} {} {}", v_offset + a, v_offset + b, v_offset + c);
            }
            v_offset += 6;
            continue;
        }

        if s.poly.len() >= 3 {
            let n = s.poly.len();
            for &(x, y) in &s.poly {
                let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z1, y);
            }
            for &(x, y) in &s.poly {
                let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z2, y);
            }
            for [a, b, c] in triangulate_poly(&s.poly) {
                let _ = writeln!(obj, "f {} {} {}", v_offset + c, v_offset + b, v_offset + a);
                let _ = writeln!(obj, "f {} {} {}", v_offset + n + a, v_offset + n + b, v_offset + n + c);
            }
            for i in 0..n {
                let j = (i + 1) % n;
                let _ = writeln!(
                    obj,
                    "f {} {} {} {}",
                    v_offset + i, v_offset + j, v_offset + n + j, v_offset + n + i
                );
            }
            v_offset += 2 * n;
        } else {
            let (x1, x2) = (s.x1.min(s.x2), s.x1.max(s.x2));
            let (y1, y2) = (s.y1.min(s.y2), s.y1.max(s.y2));
            let verts = [
                (x1, y1, z1), (x2, y1, z1), (x2, y2, z1), (x1, y2, z1),
                (x1, y1, z2), (x2, y1, z2), (x2, y2, z2), (x1, y2, z2),
            ];
            for (x, y, z) in verts {
                let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z, y);
            }
            let faces = [
                (0, 3, 2, 1), (4, 5, 6, 7),
                (0, 1, 5, 4), (2, 3, 7, 6),
                (0, 4, 7, 3), (1, 2, 6, 5),
            ];
            for (a, b, c, d) in faces {
                let _ = writeln!(
                    obj,
                    "f {} {} {} {}",
                    v_offset + a, v_offset + b, v_offset + c, v_offset + d
                );
            }
            v_offset += 8;
        }
    }

    for d in domes {
        let _ = writeln!(obj, "o Dome_{}", d.name);
        let (rings, segs) = (8usize, 20usize);
        for i in 0..=rings {
            let phi = (std::f64::consts::FRAC_PI_2) * (i as f64 / rings as f64);
            let r_ring = d.radius_m * phi.cos();
            let z = d.z_base_m + d.height_m * phi.sin();
            for j in 0..segs {
                let theta = 2.0 * std::f64::consts::PI * (j as f64 / segs as f64);
                let x = d.x + r_ring * theta.cos();
                let y = d.y + r_ring * theta.sin();
                let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z, y);
            }
        }
        for i in 0..rings {
            for j in 0..segs {
                let j_next = (j + 1) % segs;
                let a = v_offset + i * segs + j;
                let b = v_offset + i * segs + j_next;
                let c = v_offset + (i + 1) * segs + j_next;
                let d_idx = v_offset + (i + 1) * segs + j;
                let _ = writeln!(obj, "f {} {} {} {}", d_idx, c, b, a);
            }
        }
        v_offset += (rings + 1) * segs;
    }

    // Sloped Site Topography Mesh
    if let Some(site) = &building.site {
        if site.slope_x.abs() > 1e-4 || site.slope_y.abs() > 1e-4 {
            let _ = writeln!(obj, "o Terrain_{}", site.name);
            let (nx, ny) = (8usize, 8usize);
            for iy in 0..=ny {
                for ix in 0..=nx {
                    let u = ix as f64 / nx as f64;
                    let v = iy as f64 / ny as f64;
                    let x = u * site.width_m;
                    let y = v * site.depth_m;
                    let z = u * site.slope_x + v * site.slope_y - 0.25;
                    let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z, y);
                }
            }
            for iy in 0..ny {
                for ix in 0..nx {
                    let a = v_offset + iy * (nx + 1) + ix;
                    let b = a + 1;
                    let c = a + (nx + 1) + 1;
                    let d = a + (nx + 1);
                    let _ = writeln!(obj, "f {} {} {} {}", a, d, c, b);
                }
            }
            v_offset += (nx + 1) * (ny + 1);
        }
    }

    // 3D Ramps (inclined slab wedge)
    for r in &building.ramps {
        let (dx, dy) = (r.x2 - r.x1, r.y2 - r.y1);
        let len = dx.hypot(dy);
        if len > 1e-4 {
            let _ = writeln!(obj, "o Ramp_{}", r.name);
            let (px, py) = (-dy / len * (r.width_m / 2.0), dx / len * (r.width_m / 2.0));
            let t = 0.15;
            let verts = [
                (r.x1 - px, r.y1 - py, r.z1 - t), (r.x2 - px, r.y2 - py, r.z2 - t),
                (r.x2 + px, r.y2 + py, r.z2 - t), (r.x1 + px, r.y1 + py, r.z1 - t),
                (r.x1 - px, r.y1 - py, r.z1),     (r.x2 - px, r.y2 - py, r.z2),
                (r.x2 + px, r.y2 + py, r.z2),     (r.x1 + px, r.y1 + py, r.z1),
            ];
            for (x, y, z) in verts {
                let _ = writeln!(obj, "v {:.4} {:.4} {:.4}", x, z, y);
            }
            for (a, b, c, d) in [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (2, 3, 7, 6), (0, 4, 7, 3), (1, 2, 6, 5)] {
                let _ = writeln!(obj, "f {} {} {} {}", v_offset + a, v_offset + b, v_offset + c, v_offset + d);
            }
            v_offset += 8;
        }
    }

    if let Some(parent) = std::path::Path::new(out_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::write(out_path, obj).is_ok() {
        println!("  Exported 3D OBJ mesh   -> {}", out_path);
    }
}

/// Exports compiled 3D solids as a glTF 2.0 (.gltf + .bin) web-ready 3D asset.
pub fn export_gltf(solids: &[Solid3D], out_gltf: &str) {
    let mut positions: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut base: u32 = 0;

    for s in solids {
        let (z1, z2) = (s.z1.min(s.z2) as f32, s.z1.max(s.z2) as f32);
        if s.poly.len() >= 3 {
            let n = s.poly.len() as u32;
            for &(x, y) in &s.poly { positions.extend_from_slice(&[x as f32, z1, y as f32]); }
            for &(x, y) in &s.poly { positions.extend_from_slice(&[x as f32, z2, y as f32]); }
            for [a, b, c] in triangulate_poly(&s.poly) {
                indices.extend_from_slice(&[base + c as u32, base + b as u32, base + a as u32]);
                indices.extend_from_slice(&[base + n + a as u32, base + n + b as u32, base + n + c as u32]);
            }
            for i in 0..n {
                let j = (i + 1) % n;
                indices.extend_from_slice(&[base + i, base + j, base + n + j, base + i, base + n + j, base + n + i]);
            }
            base += 2 * n;
        } else {
            let (x1, x2) = (s.x1.min(s.x2) as f32, s.x1.max(s.x2) as f32);
            let (y1, y2) = (s.y1.min(s.y2) as f32, s.y1.max(s.y2) as f32);
            let verts = [
                [x1, z1, y1], [x2, z1, y1], [x2, z1, y2], [x1, z1, y2],
                [x1, z2, y1], [x2, z2, y1], [x2, z2, y2], [x1, z2, y2],
            ];
            for v in verts { positions.extend_from_slice(&v); }
            let tris: [u32; 36] = [
                0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7,
                0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6,
                0, 4, 7, 0, 7, 3, 1, 2, 6, 1, 6, 5,
            ];
            for idx in tris { indices.push(base + idx); }
            base += 8;
        }
    }

    let mut bin: Vec<u8> = Vec::with_capacity(positions.len() * 4 + indices.len() * 4);
    for p in &positions { bin.extend_from_slice(&p.to_le_bytes()); }
    for i in &indices { bin.extend_from_slice(&i.to_le_bytes()); }

    let pos_bytes = positions.len() * 4;
    let idx_bytes = indices.len() * 4;
    let bin_path = std::path::Path::new(out_gltf).with_extension("bin");
    let bin_name = bin_path.file_name().and_then(|s| s.to_str()).unwrap_or("model.bin");

    let gltf = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"Shilp\"}},\"scene\":0,\"scenes\":[{{\"nodes\":[0]}}],\"nodes\":[{{\"mesh\":0}}],\"meshes\":[{{\"primitives\":[{{\"attributes\":{{\"POSITION\":0}},\"indices\":1}}]}}],\"buffers\":[{{\"uri\":\"{bin_name}\",\"byteLength\":{}}}],\"bufferViews\":[{{\"buffer\":0,\"byteOffset\":0,\"byteLength\":{pos_bytes},\"target\":34962}},{{\"buffer\":0,\"byteOffset\":{pos_bytes},\"byteLength\":{idx_bytes},\"target\":34963}}],\"accessors\":[{{\"bufferView\":0,\"componentType\":5126,\"count\":{},\"type\":\"VEC3\"}},{{\"bufferView\":1,\"componentType\":5125,\"count\":{},\"type\":\"SCALAR\"}}]}}",
        bin.len(),
        positions.len() / 3,
        indices.len()
    );

    if let Some(p) = std::path::Path::new(out_gltf).parent() { let _ = std::fs::create_dir_all(p); }
    if std::fs::write(&bin_path, bin).is_ok() && std::fs::write(out_gltf, gltf).is_ok() {
        println!("  Exported 3D glTF 2.0   -> {}", out_gltf);
    }
}

/// Exports compiled 3D solids as an ASCII STL mesh for 3D printing & CAD fabrication.
pub fn export_stl(solids: &[Solid3D], out_path: &str) {
    use std::fmt::Write;
    let mut stl = String::from("solid shilp\n");
    let push_tri = |buf: &mut String, a: [f64; 3], b: [f64; 3], c: [f64; 3]| {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let nx = u[1] * v[2] - u[2] * v[1];
        let ny = u[2] * v[0] - u[0] * v[2];
        let nz = u[0] * v[1] - u[1] * v[0];
        let len = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-9);
        let _ = writeln!(buf, "  facet normal {:.5} {:.5} {:.5}\n    outer loop", nx / len, ny / len, nz / len);
        let _ = writeln!(buf, "      vertex {:.4} {:.4} {:.4}", a[0], a[1], a[2]);
        let _ = writeln!(buf, "      vertex {:.4} {:.4} {:.4}", b[0], b[1], b[2]);
        let _ = writeln!(buf, "      vertex {:.4} {:.4} {:.4}", c[0], c[1], c[2]);
        let _ = writeln!(buf, "    endloop\n  endfacet");
    };

    for s in solids {
        let (z1, z2) = (s.z1.min(s.z2), s.z1.max(s.z2));
        if s.poly.len() >= 3 {
            let n = s.poly.len();
            for [ia, ib, ic] in triangulate_poly(&s.poly) {
                let (pa, pb, pc) = (s.poly[ia], s.poly[ib], s.poly[ic]);
                push_tri(&mut stl, [pc.0, pc.1, z1], [pb.0, pb.1, z1], [pa.0, pa.1, z1]);
                push_tri(&mut stl, [pa.0, pa.1, z2], [pb.0, pb.1, z2], [pc.0, pc.1, z2]);
            }
            for i in 0..n {
                let j = (i + 1) % n;
                let (p0, p1) = (s.poly[i], s.poly[j]);
                push_tri(&mut stl, [p0.0, p0.1, z1], [p1.0, p1.1, z1], [p1.0, p1.1, z2]);
                push_tri(&mut stl, [p0.0, p0.1, z1], [p1.0, p1.1, z2], [p0.0, p0.1, z2]);
            }
        } else {
            let (x1, x2) = (s.x1.min(s.x2), s.x1.max(s.x2));
            let (y1, y2) = (s.y1.min(s.y2), s.y1.max(s.y2));
            let v = [
                [x1, y1, z1], [x2, y1, z1], [x2, y2, z1], [x1, y2, z1],
                [x1, y1, z2], [x2, y1, z2], [x2, y2, z2], [x1, y2, z2],
            ];
            let tris = [
                (0, 2, 1), (0, 3, 2), (4, 5, 6), (4, 6, 7),
                (0, 1, 5), (0, 5, 4), (2, 3, 7), (2, 7, 6),
                (0, 4, 7), (0, 7, 3), (1, 2, 6), (1, 6, 5),
            ];
            for (a, b, c) in tris { push_tri(&mut stl, v[a], v[b], v[c]); }
        }
    }
    stl.push_str("endsolid shilp\n");
    if let Some(p) = std::path::Path::new(out_path).parent() { let _ = std::fs::create_dir_all(p); }
    if std::fs::write(out_path, stl).is_ok() {
        println!("  Exported 3D STL mesh   -> {}", out_path);
    }
}
