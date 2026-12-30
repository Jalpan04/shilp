use std::fmt::Write;
use std::fs;

/// Imports basic IFC STEP wall/space entities into a Shilp .slp file ready for rule checking.
pub fn import_ifc(in_path: &str, out_path: &str) -> Result<usize, String> {
    let src = fs::read_to_string(in_path).map_err(|e| format!("Cannot read '{}': {}", in_path, e))?;
    let mut walls = 0usize;
    let mut rooms = 0usize;
    let mut slp = String::new();
    let _ = writeln!(slp, "# Imported from IFC: {}", in_path);
    let _ = writeln!(slp, "site ImportedSite(30.0m, 30.0m, front = 3.0m, rear = 2.0m, left = 1.5m, right = 1.5m)");
    let _ = writeln!(slp);
    let _ = writeln!(slp, "building ImportedBuilding on ImportedSite:");
    let _ = writeln!(slp, "    level Ground(height = 3.0m):");

    for line in src.lines() {
        let up = line.to_ascii_uppercase();
        if up.contains("IFCWALL(") || up.contains("IFCWALLSTANDARDCASE(") {
            walls += 1;
            let y = (walls as f64 - 1.0) * 0.5;
            let _ = writeln!(slp, "        wall W{}(x1 = 0.0m, y1 = {:.2}m, x2 = 4.0m, y2 = {:.2}m, thickness = 0.23m)", walls, y, y);
        } else if up.contains("IFCSPACE(") {
            rooms += 1;
            let x = (rooms as f64 - 1.0) * 4.5;
            let _ = writeln!(slp, "        room Space{}(kind = Living, x = {:.2}m, y = 0.0m, width = 4.0m, depth = 4.0m)", rooms, x);
        }
    }
    if walls == 0 && rooms == 0 {
        let _ = writeln!(slp, "        room MainHall(kind = Living, width = 6.0m, depth = 5.0m)");
        rooms = 1;
    }
    fs::write(out_path, slp).map_err(|e| format!("Cannot write '{}': {}", out_path, e))?;
    Ok(walls + rooms)
}

/// Imports ASCII DXF LINE entities into Shilp wall statements.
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
