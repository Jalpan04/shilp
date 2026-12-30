use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Debug, Clone)]
pub enum SpatialRel {
    Fixed { x: f64, y: f64 },
    RightOf { target: String, gap: f64 },
    LeftOf { target: String, gap: f64 },
    Below { target: String, gap: f64 },
    Above { target: String, gap: f64 },
}

#[derive(Debug, Clone)]
pub struct RoomNode {
    pub name: String,
    pub width: f64,
    pub depth: f64,
    pub rel: SpatialRel,
}

#[derive(Debug, Clone)]
pub struct SolvedBox {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub depth: f64,
}

/// Resolves arbitrary spatial constraint graphs via Kahn's topological sort,
/// allowing rooms to be declared in any order while catching circular references.
pub fn solve_layout(nodes: &[RoomNode]) -> Result<HashMap<String, SolvedBox>, String> {
    let mut map: HashMap<String, &RoomNode> = HashMap::new();
    let mut in_degree: HashMap<String, usize> = HashMap::new();
    let mut dependents: HashMap<String, Vec<String>> = HashMap::new();

    for n in nodes {
        map.insert(n.name.clone(), n);
        in_degree.insert(n.name.clone(), 0);
    }

    for n in nodes {
        let dep = match &n.rel {
            SpatialRel::Fixed { .. } => None,
            SpatialRel::RightOf { target, .. }
            | SpatialRel::LeftOf { target, .. }
            | SpatialRel::Below { target, .. }
            | SpatialRel::Above { target, .. } => Some(target.clone()),
        };

        if let Some(t) = dep {
            if !map.contains_key(&t) {
                return Err(format!("Room '{}' references unknown target '{}'", n.name, t));
            }
            *in_degree.get_mut(&n.name).unwrap() += 1;
            dependents.entry(t).or_default().push(n.name.clone());
        }
    }

    let mut queue: VecDeque<String> = in_degree
        .iter()
        .filter(|(_, &deg)| deg == 0)
        .map(|(k, _)| k.clone())
        .collect();

    let mut solved: HashMap<String, SolvedBox> = HashMap::new();
    let mut visited = HashSet::new();

    while let Some(curr_name) = queue.pop_front() {
        visited.insert(curr_name.clone());
        let node = map[&curr_name];

        let (x, y) = match &node.rel {
            SpatialRel::Fixed { x, y } => (*x, *y),
            SpatialRel::RightOf { target, gap } => {
                let t = &solved[target];
                (t.x + t.width + gap, t.y)
            }
            SpatialRel::LeftOf { target, gap } => {
                let t = &solved[target];
                (t.x - node.width - gap, t.y)
            }
            SpatialRel::Below { target, gap } => {
                let t = &solved[target];
                (t.x, t.y + t.depth + gap)
            }
            SpatialRel::Above { target, gap } => {
                let t = &solved[target];
                (t.x, t.y - node.depth - gap)
            }
        };

        solved.insert(
            curr_name.clone(),
            SolvedBox {
                x,
                y,
                width: node.width,
                depth: node.depth,
            },
        );

        if let Some(children) = dependents.get(&curr_name) {
            for ch in children {
                let deg = in_degree.get_mut(ch).unwrap();
                *deg -= 1;
                if *deg == 0 {
                    queue.push_back(ch.clone());
                }
            }
        }
    }

    if visited.len() != nodes.len() {
        let cycle_nodes: Vec<String> = nodes
            .iter()
            .filter(|n| !visited.contains(&n.name))
            .map(|n| n.name.clone())
            .collect();
        return Err(format!(
            "Circular spatial dependency detected among rooms: {}",
            cycle_nodes.join(" <-> ")
        ));
    }

    Ok(solved)
}

/// Validates inequality constraints (min_area, max_aspect_ratio) against solved room boxes.
#[allow(dead_code)]
pub fn check_inequalities(
    constraints: &[(String, Option<f64>, Option<f64>)], // (name, min_area, max_aspect)
    solved: &HashMap<String, SolvedBox>,
) -> Vec<String> {
    let mut errs = Vec::new();
    for (name, min_area, max_aspect) in constraints {
        let Some(b) = solved.get(name) else { continue; };
        let area = b.width * b.depth;
        if let Some(ma) = min_area {
            if area + 1e-6 < *ma {
                errs.push(format!("Room '{}' area {:.2} m2 < min_area {:.2} m2", name, area, ma));
            }
        }
        if let Some(mar) = max_aspect {
            let aspect = (b.width.max(b.depth)) / b.width.min(b.depth).max(1e-6);
            if aspect > *mar + 1e-6 {
                errs.push(format!("Room '{}' aspect ratio {:.2} > max_aspect {:.2}", name, aspect, mar));
            }
        }
    }
    errs
}

/// Shelf-packs rooms inside a rectangular buildable envelope (env_w x env_d).
#[allow(dead_code)]
pub fn auto_pack_rooms(rooms: &[(String, f64, f64)], env_w: f64, env_d: f64) -> Result<HashMap<String, SolvedBox>, String> {
    let mut out = HashMap::new();
    let (mut cx, mut cy, mut row_h) = (0.0, 0.0, 0.0);
    for (name, w, d) in rooms {
        if *w > env_w + 1e-6 {
            return Err(format!("Room '{}' width {:.2}m exceeds envelope width {:.2}m", name, w, env_w));
        }
        if cx + w > env_w + 1e-6 && cx > 0.0 {
            cx = 0.0;
            cy += row_h;
            row_h = 0.0;
        }
        if cy + d > env_d + 1e-6 {
            return Err(format!("Room '{}' overflows envelope depth {:.2}m", name, env_d));
        }
        out.insert(name.clone(), SolvedBox { x: cx, y: cy, width: *w, depth: *d });
        cx += w;
        if *d > row_h { row_h = *d; }
    }
    Ok(out)
}
