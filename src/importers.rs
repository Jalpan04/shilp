use std::collections::HashMap;
use std::fmt::Write;
use std::fs;

fn parse_step_nums(line: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let mut buf = String::new();
    for ch in line.chars() {
        if ch.is_ascii_digit() || ch == '-' || ch == '.' || ch == 'E' || ch == 'e' {
            buf.push(ch);
        } else if !buf.is_empty() {
            if let Ok(n) = buf.parse::<f64>() {
                out.push(n);
            }
            buf.clear();
        }
    }
    if !buf.is_empty() {
        if let Ok(n) = buf.parse::<f64>() {
            out.push(n);
        }
    }
    out
}

/// Imports IFC STEP wall/space entities (extracting IFCCARTESIANPOINT / IFCRECTANGLEPROFILEDEF
/// coordinates when available) into a Shilp .slp file ready for rule checking.
pub fn import_ifc(in_path: &str, out_path: &str) -> Result<usize, String> {
    let src = fs::read_to_string(in_path).map_err(|e| format!("Cannot read '{}': {}", in_path, e))?;
    let mut points: HashMap<String, (f64, f64)> = HashMap::new();
    let mut rects: Vec<(f64, f64)> = Vec::new();
    for line in src.lines() {
        let up = line.to_ascii_uppercase();
        if let Some((id_part, rhs)) = up.split_once('=') {
            let id = id_part.trim().to_string();
            if rhs.contains("IFCCARTESIANPOINT(") {
                if let Some(inner) = rhs.split("((").nth(1).and_then(|s| s.split("))").next()) {
                    let nums = parse_step_nums(inner);
                    if nums.len() >= 2 {
                        points.insert(id, (nums[0], nums[1]));
                    }
                }
            } else if rhs.contains("IFCRECTANGLEPROFILEDEF(") {
                let nums = parse_step_nums(rhs);
                if nums.len() >= 2 {
                    let w = nums[nums.len() - 2].abs().max(0.23);
                    let d = nums[nums.len() - 1].abs().max(0.23);
                    rects.push((w, d));
                }
            }
        }
    }

    let mut walls = 0usize;
    let mut rooms = 0usize;
    let mut slp = String::new();
    let _ = writeln!(slp, "# Imported from IFC: {}", in_path);
    let _ = writeln!(slp, "site ImportedSite(30.0m, 30.0m, front = 3.0m, rear = 2.0m, left = 1.5m, right = 1.5m)");
    let _ = writeln!(slp);
    let _ = writeln!(slp, "building ImportedBuilding on ImportedSite:");
    let _ = writeln!(slp, "    level Ground(height = 3.0m):");

    let mut pt_iter: Vec<(f64, f64)> = points.values().copied().collect();
    pt_iter.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    for line in src.lines() {
        let up = line.to_ascii_uppercase();
        if up.contains("IFCWALL(") || up.contains("IFCWALLSTANDARDCASE(") {
            let (cx, cy) = pt_iter.get(walls).copied().unwrap_or((2.0, (walls as f64) * 0.5));
            let (dx, dy) = rects.get(walls).copied().unwrap_or((4.0, 0.23));
            walls += 1;
            let _ = writeln!(
                slp,
                "        wall W{}(x1 = {:.2}m, y1 = {:.2}m, x2 = {:.2}m, y2 = {:.2}m, thickness = {:.2}m)",
                walls,
                (cx - dx * 0.5).max(0.0),
                cy.max(0.0),
                (cx + dx * 0.5).max(0.5),
                cy.max(0.0),
                dy.min(0.6).max(0.1)
            );
        } else if up.contains("IFCSPACE(") {
            let (cx, cy) = pt_iter.get(walls + rooms).copied().unwrap_or(((rooms as f64) * 4.5, 0.0));
            rooms += 1;
            let _ = writeln!(
                slp,
                "        room Space{}(kind = Living, x = {:.2}m, y = {:.2}m, width = 4.0m, depth = 4.0m)",
                rooms,
                cx.max(0.0),
                cy.max(0.0)
            );
        }
    }
    if walls == 0 && rooms == 0 {
        let _ = writeln!(slp, "        room MainHall(kind = Living, width = 6.0m, depth = 5.0m)");
        rooms = 1;
    }
    fs::write(out_path, slp).map_err(|e| format!("Cannot write '{}': {}", out_path, e))?;
    Ok(walls + rooms)
}

/// Imports ASCII DXF LINE and LWPOLYLINE entities into Shilp wall statements.
pub fn import_dxf(in_path: &str, out_path: &str) -> Result<usize, String> {
    let src = fs::read_to_string(in_path).map_err(|e| format!("Cannot read '{}': {}", in_path, e))?;
    let lines: Vec<&str> = src.lines().map(|l| l.trim()).collect();
    let mut walls: Vec<(f64, f64, f64, f64)> = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        if lines[i] == "0" && lines[i + 1] == "LINE" {
            i += 2;
            let (mut x1, mut y1, mut x2, mut y2) = (0.0, 0.0, 0.0, 0.0);
            while i + 1 < lines.len() && lines[i] != "0" {
                let code = lines[i];
                let val = lines[i + 1].parse::<f64>().unwrap_or(0.0);
                match code {
                    "10" => x1 = val,
                    "20" => y1 = val,
                    "11" => x2 = val,
                    "21" => y2 = val,
                    _ => {}
                }
                i += 2;
            }
            if (x2 - x1).hypot(y2 - y1) > 0.01 {
                walls.push((x1, y1, x2, y2));
            }
        } else if lines[i] == "0" && lines[i + 1] == "LWPOLYLINE" {
            i += 2;
            let mut verts: Vec<(f64, f64)> = Vec::new();
            let mut cur_x: Option<f64> = None;
            let mut closed = false;
            while i + 1 < lines.len() && lines[i] != "0" {
                let code = lines[i];
                let raw = lines[i + 1];
                match code {
                    "70" => {
                        if raw.parse::<i32>().unwrap_or(0) & 1 != 0 {
                            closed = true;
                        }
                    }
                    "10" => cur_x = raw.parse::<f64>().ok(),
                    "20" => {
                        if let (Some(x), Ok(y)) = (cur_x.take(), raw.parse::<f64>()) {
                            verts.push((x, y));
                        }
                    }
                    _ => {}
                }
                i += 2;
            }
            for w in verts.windows(2) {
                if (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) > 0.01 {
                    walls.push((w[0].0, w[0].1, w[1].0, w[1].1));
                }
            }
            if closed && verts.len() >= 3 {
                let first = verts[0];
                let last = verts[verts.len() - 1];
                if (first.0 - last.0).hypot(first.1 - last.1) > 0.01 {
                    walls.push((last.0, last.1, first.0, first.1));
                }
            }
        } else {
            i += 1;
        }
    }
    let mut slp = String::new();
    let _ = writeln!(slp, "# Imported from DXF: {}", in_path);
    let max_x = walls.iter().map(|w| w.0.max(w.2)).fold(10.0, f64::max) + 6.0;
    let max_y = walls.iter().map(|w| w.1.max(w.3)).fold(10.0, f64::max) + 6.0;
    let _ = writeln!(slp, "site ImportedDxf({:.2}m, {:.2}m, front = 2.0m, rear = 2.0m, left = 1.5m, right = 1.5m)", max_x, max_y);
    let _ = writeln!(slp);
    let _ = writeln!(slp, "building DxfBuilding on ImportedDxf:");
    let _ = writeln!(slp, "    level Ground(height = 3.0m):");
    if walls.is_empty() {
        let _ = writeln!(slp, "        room MainHall(kind = Living, width = 6.0m, depth = 5.0m)");
    } else {
        for (idx, (x1, y1, x2, y2)) in walls.iter().enumerate() {
            let _ = writeln!(
                slp,
                "        wall DxfW{}(x1 = {:.3}m, y1 = {:.3}m, x2 = {:.3}m, y2 = {:.3}m, thickness = 0.23m)",
                idx + 1, x1, y1, x2, y2
            );
        }
    }
    fs::write(out_path, slp).map_err(|e| format!("Cannot write '{}': {}", out_path, e))?;
    Ok(walls.len())
}
