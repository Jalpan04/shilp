use crate::ast::{Building, Dim, DoorPlacement, Level, Room};
use ariadne::{Color, Label, Report, ReportKind, Source};

fn compute_egress_distances(lvl: &Level) -> std::collections::HashMap<String, f64> {
    use std::collections::{HashMap, VecDeque};
    let mut dist: HashMap<String, f64> = HashMap::new();
    let mut adj: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    let center = |r: &Room| (r.x + r.width_m / 2.0, r.y + r.depth_m / 2.0);

    for d in &lvl.doors {
        match &d.placement {
            DoorPlacement::ExteriorWall(rname, _) => {
                if let Some(r) = lvl.rooms.iter().find(|rm| rm.name == *rname) {
                    let exit_d = (r.width_m.hypot(r.depth_m)) * 0.5;
                    dist.entry(rname.clone()).and_modify(|v| *v = v.min(exit_d)).or_insert(exit_d);
                }
            }
            DoorPlacement::Between(a, b) => {
                if let (Some(ra), Some(rb)) = (lvl.rooms.iter().find(|r| r.name == *a), lvl.rooms.iter().find(|r| r.name == *b)) {
                    let (ca, cb) = (center(ra), center(rb));
                    let w = (ca.0 - cb.0).hypot(ca.1 - cb.1);
                    adj.entry(a.clone()).or_default().push((b.clone(), w));
                    adj.entry(b.clone()).or_default().push((a.clone(), w));
                }
            }
            DoorPlacement::OnWall { .. } => {}
        }
    }

    let mut q: VecDeque<String> = dist.keys().cloned().collect();
    while let Some(u) = q.pop_front() {
        let du = dist[&u];
        if let Some(neighbors) = adj.get(&u) {
            for (v, w) in neighbors {
                let nd = du + w;
                if dist.get(v).map(|&cur| nd < cur).unwrap_or(true) {
                    dist.insert(v.clone(), nd);
                    q.push_back(v.clone());
                }
            }
        }
    }
    dist
}

fn is_wall_blocked(lvl: &Level, room: &Room, dir: &str) -> bool {
    lvl.rooms.iter().any(|other| {
        if other.name == room.name { return false; }
        match dir {
            "North" => (other.y + other.depth_m - room.y).abs() < 0.01 && other.x < room.x + room.width_m && other.x + other.width_m > room.x,
            "South" => (room.y + room.depth_m - other.y).abs() < 0.01 && other.x < room.x + room.width_m && other.x + other.width_m > room.x,
            "West"  => (other.x + other.width_m - room.x).abs() < 0.01 && other.y < room.y + room.depth_m && other.y + other.depth_m > room.y,
            "East"  => (room.x + room.width_m - other.x).abs() < 0.01 && other.y < room.y + room.depth_m && other.y + other.depth_m > room.y,
            _ => false,
        }
    })
}

pub fn check_rules(file: &str, src: &str, b: &Building) -> bool {
    let mut ok = true;

    for lvl in &b.levels {
        // 1. Overlapping rooms check
        for i in 0..lvl.rooms.len() {
            for j in (i + 1)..lvl.rooms.len() {
                let a = &lvl.rooms[i];
                let c = &lvl.rooms[j];
                let overlap_x = a.x < c.x + c.width_m - 0.01 && a.x + a.width_m > c.x + 0.01;
                let overlap_y = a.y < c.y + c.depth_m - 0.01 && a.y + a.depth_m > c.y + 0.01;
                if overlap_x && overlap_y {
                    ok = false;
                    Report::build(ReportKind::Error, (file, c.span.clone()))
                        .with_code("geometry.room_overlap")
                        .with_message(format!("Room '{}' overlaps with '{}' on level '{}'", c.name, a.name, lvl.name))
                        .with_label(Label::new((file, c.span.clone())).with_color(Color::Red))
                        .finish()
                        .eprint((file, Source::from(src)))
                        .unwrap();
                }
            }
        }

        // 2. Site setbacks check
        if let Some(site) = &b.site {
            let max_w = site.width_m - site.setback_left - site.setback_right;
            let max_d = site.depth_m - site.setback_front - site.setback_rear;
            for r in &lvl.rooms {
                if r.x < -0.01 || r.y < -0.01 || r.x + r.width_m > max_w + 0.01 || r.y + r.depth_m > max_d + 0.01 {
                    ok = false;
                    Report::build(ReportKind::Error, (file, r.span.clone()))
                        .with_code("site.setback_violation")
                        .with_message(format!("Room '{}' extends outside site buildable envelope ({:.2}m x {:.2}m)", r.name, max_w, max_d))
                        .with_label(Label::new((file, r.span.clone())).with_color(Color::Red))
                        .finish()
                        .eprint((file, Source::from(src)))
                        .unwrap();
                }
            }
        }

        // 3. Door hosting checks
        for d in &lvl.doors {
            match &d.placement {
                DoorPlacement::Between(ra, rb) => {
                    let (Some(a), Some(b_room)) = (
                        lvl.rooms.iter().find(|r| r.name == *ra),
                        lvl.rooms.iter().find(|r| r.name == *rb),
                    ) else {
                        ok = false;
                        Report::build(ReportKind::Error, (file, d.span.clone()))
                            .with_code("type.invalid_door")
                            .with_message(format!("Door '{}' references an unknown room", d.name))
                            .with_label(Label::new((file, d.span.clone())).with_color(Color::Red))
                            .finish()
                            .eprint((file, Source::from(src)))
                            .unwrap();
                        continue;
                    };

                    let share_v = ((a.x + a.width_m - b_room.x).abs() < 0.01 || (b_room.x + b_room.width_m - a.x).abs() < 0.01)
                        && (a.y < b_room.y + b_room.depth_m && a.y + a.depth_m > b_room.y);
                    let share_h = ((a.y + a.depth_m - b_room.y).abs() < 0.01 || (b_room.y + b_room.depth_m - a.y).abs() < 0.01)
                        && (a.x < b_room.x + b_room.width_m && a.x + a.width_m > b_room.x);

                    if !share_v && !share_h {
                        ok = false;
                        Report::build(ReportKind::Error, (file, d.span.clone()))
                            .with_code("type.disconnected_door")
                            .with_message(format!("Door '{}' cannot connect '{}' and '{}': they do not share a wall", d.name, ra, rb))
                            .with_label(Label::new((file, d.span.clone())).with_color(Color::Red))
                            .finish()
                            .eprint((file, Source::from(src)))
                            .unwrap();
                    }
                }
                DoorPlacement::OnWall { wall, .. } => {
                    let found = lvl.walls.iter().any(|w| w.id == *wall || w.id.ends_with(&format!("_{}", wall)));
                    if !found {
                        ok = false;
                        Report::build(ReportKind::Error, (file, d.span.clone()))
                            .with_code("type.invalid_door")
                            .with_message(format!("Door '{}' references unknown wall '{}'", d.name, wall))
                            .with_label(Label::new((file, d.span.clone())).with_color(Color::Red))
                            .finish()
                            .eprint((file, Source::from(src)))
                            .unwrap();
                    }
                }
                DoorPlacement::ExteriorWall(room_name, dir) => {
                    let Some(r) = lvl.rooms.iter().find(|r| r.name == *room_name) else {
                        ok = false;
                        Report::build(ReportKind::Error, (file, d.span.clone()))
                            .with_code("type.invalid_door")
                            .with_message(format!("Door '{}' references unknown room '{}'", d.name, room_name))
                            .with_label(Label::new((file, d.span.clone())).with_color(Color::Red))
                            .finish()
                            .eprint((file, Source::from(src)))
                            .unwrap();
                        continue;
                    };
                    if is_wall_blocked(lvl, r, dir) {
                        ok = false;
                        Report::build(ReportKind::Error, (file, d.span.clone()))
                            .with_code("type.blocked_door")
                            .with_message(format!("Exterior door '{}' on {}.wall({}) is blocked by an adjacent room", d.name, room_name, dir))
                            .with_label(Label::new((file, d.span.clone())).with_color(Color::Red))
                            .finish()
                            .eprint((file, Source::from(src)))
                            .unwrap();
                    }
                }
            }
        }

        // 4. Window & CurtainWall exterior checks
        for w in &lvl.windows {
            let Some(room) = lvl.rooms.iter().find(|r| r.name == w.room) else {
                ok = false;
                Report::build(ReportKind::Error, (file, w.span.clone()))
                    .with_code("type.invalid_window")
                    .with_message(format!("Window '{}' references unknown room '{}'", w.name, w.room))
                    .with_label(Label::new((file, w.span.clone())).with_color(Color::Red))
                    .finish()
                    .eprint((file, Source::from(src)))
                    .unwrap();
                continue;
            };
            if is_wall_blocked(lvl, room, &w.wall_dir) {
                ok = false;
                Report::build(ReportKind::Error, (file, w.span.clone()))
                    .with_code("type.blocked_window")
                    .with_message(format!("Window '{}' on {}.wall({}) faces another interior room", w.name, w.room, w.wall_dir))
                    .with_label(Label::new((file, w.span.clone())).with_color(Color::Red))
                    .finish()
                    .eprint((file, Source::from(src)))
                    .unwrap();
            }
        }

        for cw in &lvl.curtain_walls {
            if let Some(room) = lvl.rooms.iter().find(|r| r.name == cw.room) {
                if is_wall_blocked(lvl, room, &cw.wall_dir) {
                    ok = false;
                    Report::build(ReportKind::Error, (file, cw.span.clone()))
                        .with_code("type.blocked_curtain_wall")
                        .with_message(format!("Curtain wall '{}' on {}.wall({}) faces an interior room", cw.name, cw.room, cw.wall_dir))
                        .with_label(Label::new((file, cw.span.clone())).with_color(Color::Red))
                        .finish()
                        .eprint((file, Source::from(src)))
                        .unwrap();
                }
            }
        }
    }

    // 5. Stair connectivity & upper-slab void verification
    for s in &b.stairs {
        let Some(from) = b.levels.iter().find(|l| l.name == s.from_lvl) else {
            ok = false;
            Report::build(ReportKind::Error, (file, s.span.clone()))
                .with_code("type.invalid_stair")
                .with_message(format!("Stair '{}' references unknown level '{}'", s.name, s.from_lvl))
                .with_label(Label::new((file, s.span.clone())).with_color(Color::Red))
                .finish()
                .eprint((file, Source::from(src)))
                .unwrap();
            continue;
        };
        let Some(to) = b.levels.iter().find(|l| l.name == s.to_lvl) else {
            ok = false;
            Report::build(ReportKind::Error, (file, s.span.clone()))
                .with_code("type.invalid_stair")
                .with_message(format!("Stair '{}' references unknown level '{}'", s.name, s.to_lvl))
                .with_label(Label::new((file, s.span.clone())).with_color(Color::Red))
                .finish()
                .eprint((file, Source::from(src)))
                .unwrap();
            continue;
        };
        if (to.elevation_m - (from.elevation_m + from.height_m)).abs() > 0.05 {
            ok = false;
            Report::build(ReportKind::Error, (file, s.span.clone()))
                .with_code("type.disconnected_stair")
                .with_message(format!("Stair '{}' connects '{}' and '{}', which are not vertically adjacent", s.name, s.from_lvl, s.to_lvl))
                .with_label(Label::new((file, s.span.clone())).with_color(Color::Red))
                .finish()
                .eprint((file, Source::from(src)))
                .unwrap();
        }
    }

    // 5b. Structural Beam Span-to-Depth Check (IS 456 Cl. 23.2: L/d <= 20)
    for lvl in &b.levels {
        for bm in &lvl.beams {
            let span_m = (bm.x2 - bm.x1).hypot(bm.y2 - bm.y1);
            if bm.depth_m > 0.01 && span_m / bm.depth_m > 20.0 {
                println!(
                    "WARN [IS 456 Cl. 23.2]: Beam '{}' on '{}' has span/depth = {:.1} (> 20.0, consider deeper section)",
                    bm.name, lvl.name, span_m / bm.depth_m
                );
            }
        }
    }

    // 6. Language-Level `rule` Blocks
    for rule in &b.rules {
        match rule.target.as_str() {
            "room" => {
                for lvl in &b.levels {
                    let egress_map = compute_egress_distances(lvl);
                    for r in &lvl.rooms {
                        if let (Some(wf), Some(wv)) = (&rule.when_field, &rule.when_val) {
                            if wf == "kind" && r.kind != *wv {
                                continue;
                            }
                        }
                        let win_area: f64 = lvl.windows.iter()
                            .filter(|w| w.room == r.name)
                            .map(|w| w.width_m * w.height_m)
                            .sum();
                        let room_area = r.area_m2();

                        let (val, dim) = match rule.field.as_str() {
                            "width" => (r.width_m, Dim::Length),
                            "depth" => (r.depth_m, Dim::Length),
                            "area" => (room_area, Dim::Area),
                            "window_area" => (win_area, Dim::Area),
                            "ventilation_ratio" => (win_area / room_area, Dim::Scalar),
                            "egress_distance" => (*egress_map.get(&r.name).unwrap_or(&999.0), Dim::Length),
                            "turning_circle" => (r.width_m.min(r.depth_m), Dim::Length),
                            "wwr" => {
                                let wall_area = (2.0 * (r.width_m + r.depth_m) * lvl.height_m).max(0.01);
                                (win_area / wall_area, Dim::Scalar)
                            }
                            _ => continue,
                        };

                        if dim != rule.threshold.dim {
                            ok = false;
                            Report::build(ReportKind::Error, (file, rule.span.clone()))
                                .with_code("type.rule_dimension")
                                .with_message(format!("Rule '{}' compares {:?} against {:?}", rule.name, dim, rule.threshold.dim))
                                .with_label(Label::new((file, rule.span.clone())).with_color(Color::Red))
                                .finish()
                                .eprint((file, Source::from(src)))
                                .unwrap();
                            continue;
                        }

                        if !eval_cmp(&rule.op, val, rule.threshold.val) {
                            if let Some(w) = b.waivers.iter().find(|w| w.rule_name == rule.name && w.target_name == r.name) {
                                println!("WAIVED [{}] on {}: {}", rule.name, r.name, w.reason);
                                continue;
                            }
                            let kind = if rule.is_warn { ReportKind::Warning } else { ok = false; ReportKind::Error };
                            let color = if rule.is_warn { Color::Yellow } else { Color::Red };
                            Report::build(kind, (file, r.span.clone()))
                                .with_code(&rule.name)
                                .with_message(format!("{} failed '{}' ({} is {:.2}, requires {} {:.2})", r.name, rule.name, rule.field, val, rule.op, rule.threshold.val))
                                .with_label(Label::new((file, r.span.clone())).with_message(&rule.clause).with_color(color))
                                .finish()
                                .eprint((file, Source::from(src)))
                                .unwrap();
                        }
                    }
                }
            }
            "stair" => {
                for s in &b.stairs {
                    let (val, dim) = match rule.field.as_str() {
                        "width" => (s.width_m, Dim::Length),
                        "riser" => (s.riser_m, Dim::Length),
                        "tread" => (s.tread_m, Dim::Length),
                        "headroom" => {
                            let lvl_h = b.levels.iter().find(|l| l.name == s.from_lvl).map(|l| l.height_m).unwrap_or(3.0);
                            (lvl_h - s.riser_m * 3.0, Dim::Length)
                        }
                        _ => continue,
                    };
                    if dim != rule.threshold.dim { continue; }
                    if !eval_cmp(&rule.op, val, rule.threshold.val) {
                        if let Some(w) = b.waivers.iter().find(|w| w.rule_name == rule.name && w.target_name == s.name) {
                            println!("WAIVED [{}] on {}: {}", rule.name, s.name, w.reason);
                            continue;
                        }
                        let kind = if rule.is_warn { ReportKind::Warning } else { ok = false; ReportKind::Error };
                        let color = if rule.is_warn { Color::Yellow } else { Color::Red };
                        Report::build(kind, (file, s.span.clone()))
                            .with_code(&rule.name)
                            .with_message(format!("Stair '{}' failed '{}' ({} is {:.3}m, requires {} {:.3}m)", s.name, rule.name, rule.field, val, rule.op, rule.threshold.val))
                            .with_label(Label::new((file, s.span.clone())).with_message(&rule.clause).with_color(color))
                            .finish()
                            .eprint((file, Source::from(src)))
                            .unwrap();
                    }
                }
            }
            "door" => {
                for lvl in &b.levels {
                    for d in &lvl.doors {
                        let (val, dim) = match rule.field.as_str() {
                            "width" => (d.width_m, Dim::Length),
                            "height" => (d.height_m, Dim::Length),
                            _ => continue,
                        };
                        if dim == rule.threshold.dim && !eval_cmp(&rule.op, val, rule.threshold.val) {
                            if !rule.is_warn { ok = false; }
                            println!("{}: Door '{}' failed '{}' ({:.2}m)", if rule.is_warn { "WARN" } else { "ERR" }, d.name, rule.name, val);
                        }
                    }
                }
            }
            "ramp" => {
                for rp in &b.ramps {
                    let len = (rp.x2 - rp.x1).hypot(rp.y2 - rp.y1).max(0.01);
                    let (val, dim) = match rule.field.as_str() {
                        "slope" => ((rp.z2 - rp.z1).abs() / len, Dim::Scalar),
                        "width" => (rp.width_m, Dim::Length),
                        _ => continue,
                    };
                    if dim == rule.threshold.dim && !eval_cmp(&rule.op, val, rule.threshold.val) {
                        if !rule.is_warn { ok = false; }
                        println!("{}: Ramp '{}' failed '{}' ({:.3})", if rule.is_warn { "WARN" } else { "ERR" }, rp.name, rule.name, val);
                    }
                }
            }
            "building" => {
                if let Some(site) = &b.site {
                    let site_area = (site.width_m * site.depth_m).max(0.01);
                    let total_area: f64 = b.levels.iter().flat_map(|l| l.rooms.iter()).map(|r| r.area_m2()).sum();
                    let ground_area: f64 = b.levels.first().map(|l| l.rooms.iter().map(|r| r.area_m2()).sum()).unwrap_or(0.0);
                    let (val, dim) = match rule.field.as_str() {
                        "fsi" | "far" => (total_area / site_area, Dim::Scalar),
                        "coverage" => (ground_area / site_area, Dim::Scalar),
                        "total_area" => (total_area, Dim::Area),
                        _ => continue,
                    };
                    if dim == rule.threshold.dim && !eval_cmp(&rule.op, val, rule.threshold.val) {
                        if !rule.is_warn { ok = false; }
                        println!("{}: Building '{}' failed '{}' ({:.2})", if rule.is_warn { "WARN" } else { "ERR" }, b.name, rule.name, val);
                    }
                }
            }
            _ => {}
        }
    }

    ok
}

fn eval_cmp(op: &str, lhs: f64, rhs: f64) -> bool {
    match op {
        ">=" => lhs >= rhs - 1e-6,
        "<=" => lhs <= rhs + 1e-6,
        ">"  => lhs > rhs,
        "<"  => lhs < rhs,
        "==" => (lhs - rhs).abs() < 1e-6,
        _ => true,
    }
}
