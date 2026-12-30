#![allow(dead_code)]
use crate::ast::WallSegment;
use crate::geom3d::Solid3D;

#[derive(Debug, Clone)]
pub struct WallOpening {
    pub id: String,
    pub offset_m: f64,
    pub width_m: f64,
    pub sill_m: f64,
    pub height_m: f64,
}

/// Evaluates position and unit tangent along a straight or bulge-arc WallSegment
/// at normalized parameter `t` in [0.0, 1.0].
pub fn wall_point_at(w: &WallSegment, t: f64) -> ((f64, f64), (f64, f64)) {
    let t = t.clamp(0.0, 1.0);
    if w.bulge.abs() < 1e-4 {
        let dx = w.x2 - w.x1;
        let dy = w.y2 - w.y1;
        let len = dx.hypot(dy).max(1e-6);
        return ((w.x1 + dx * t, w.y1 + dy * t), (dx / len, dy / len));
    }
    // Circular arc defined by chord (x1,y1)->(x2,y2) and sagitta = bulge
    let dx = w.x2 - w.x1;
    let dy = w.y2 - w.y1;
    let chord = dx.hypot(dy).max(1e-6);
    let ux = dx / chord;
    let uy = dy / chord;
    let nx = -uy;
    let ny = ux;
    let sag = w.bulge;
    let r = (chord * chord) / (8.0 * sag.abs()) + sag.abs() / 2.0;
    let sign = if sag >= 0.0 { 1.0 } else { -1.0 };
    let d_center = r - sag.abs();
    let mid_x = (w.x1 + w.x2) * 0.5;
    let mid_y = (w.y1 + w.y2) * 0.5;
    let cx = mid_x - nx * sign * d_center;
    let cy = mid_y - ny * sign * d_center;
    let a0 = (w.y1 - cy).atan2(w.x1 - cx);
    let a1 = (w.y2 - cy).atan2(w.x2 - cx);
    let mut da = a1 - a0;
    if sign > 0.0 && da > 0.0 {
        da -= std::f64::consts::TAU;
    } else if sign < 0.0 && da < 0.0 {
        da += std::f64::consts::TAU;
    }
    let ang = a0 + da * t;
    let px = cx + r * ang.cos();
    let py = cy + r * ang.sin();
    let dir = if da >= 0.0 { 1.0 } else { -1.0 };
    let tx = -ang.sin() * dir;
    let ty = ang.cos() * dir;
    ((px, py), (tx, ty))
}

pub fn wall_arc_length(w: &WallSegment) -> f64 {
    if w.bulge.abs() < 1e-4 {
        return (w.x2 - w.x1).hypot(w.y2 - w.y1);
    }
    let steps = 32;
    let mut acc = 0.0;
    let mut prev = wall_point_at(w, 0.0).0;
    for i in 1..=steps {
        let cur = wall_point_at(w, i as f64 / steps as f64).0;
        acc += (cur.0 - prev.0).hypot(cur.1 - prev.1);
        prev = cur;
    }
    acc
}

fn sub_prism(w: &WallSegment, level: &str, id: String, cat: &str, t0: f64, t1: f64, z1: f64, z2: f64) -> Solid3D {
    let segs = if w.bulge.abs() < 1e-4 { 1 } else { 8 };
    let h = w.thickness_m * 0.5;
    let mut left = Vec::with_capacity(segs + 1);
    let mut right = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let t = t0 + (t1 - t0) * (i as f64 / segs as f64);
        let ((px, py), (tx, ty)) = wall_point_at(w, t);
        let nx = -ty;
        let ny = tx;
        left.push((px + nx * h, py + ny * h));
        right.push((px - nx * h, py - ny * h));
    }
    right.reverse();
    let mut poly = left;
    poly.extend(right);
    let x1 = poly.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
    let x2 = poly.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
    let y1 = poly.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
    let y2 = poly.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
    Solid3D { id, category: cat.into(), level: level.into(), x1, y1, z1, x2, y2, z2, is_exterior: w.is_exterior, poly }
}

/// Cuts boolean openings (sill, header, jamb-split solid segments) out of any
/// straight, diagonal, or curved wall using arc-length parameterization.
pub fn subtract_openings(w: &WallSegment, level: &str, base_z: f64, openings: &[WallOpening]) -> Vec<Solid3D> {
    let total_len = wall_arc_length(w).max(1e-6);
    let mut sorted = openings.to_vec();
    sorted.sort_by(|a, b| a.offset_m.partial_cmp(&b.offset_m).unwrap_or(std::cmp::Ordering::Equal));

    let mut out = Vec::new();
    let mut cursor = 0.0;
    for (idx, op) in sorted.iter().enumerate() {
        let o0 = op.offset_m.clamp(cursor, total_len);
        let o1 = (o0 + op.width_m).clamp(o0, total_len);
        if o0 - cursor > 0.01 {
            out.push(sub_prism(w, level, format!("{}_S{}", w.id, idx), "Wall", cursor / total_len, o0 / total_len, base_z, base_z + w.height_m));
        }
        if op.sill_m > 0.01 {
            out.push(sub_prism(w, level, format!("{}_Sill{}", w.id, idx), "Wall", o0 / total_len, o1 / total_len, base_z, base_z + op.sill_m));
        }
        let head_z = base_z + op.sill_m + op.height_m;
        if base_z + w.height_m - head_z > 0.01 {
            out.push(sub_prism(w, level, format!("{}_Head{}", w.id, idx), "Wall", o0 / total_len, o1 / total_len, head_z, base_z + w.height_m));
        }
        cursor = o1;
    }
    if total_len - cursor > 0.01 {
        out.push(sub_prism(w, level, format!("{}_Tail", w.id), "Wall", cursor / total_len, 1.0, base_z, base_z + w.height_m));
    }
    out
}
