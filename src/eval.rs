use crate::ast::{
    AxisGrid, Balcony, Beam, BinOp, Building, Column, Cond, CurtainWall, Dim, Dome, Door, DoorPlacement, EvaluatedRule, Expr, Level,
    Quantity, Railing, Ramp, Requirement, Roof, Room, Site, Slab, SlabVoid, Stair, Stmt, TestResult, Waiver, WallSegment, Window,
};
use crate::lexer;
use crate::parser::Parser;
use ariadne::{Color, Label, Report, ReportKind, Source};
use std::collections::HashMap;
use std::fs;
use std::ops::Range;

fn suggest_name<'a>(needle: &str, mut candidates: impl Iterator<Item = &'a String>) -> Option<String> {
    candidates
        .find(|c| c.eq_ignore_ascii_case(needle) || c.starts_with(needle) || needle.starts_with(c.as_str()))
        .cloned()
}

fn warn_unknown_arg(key: Option<&str>, elem: &str, allowed: &[&str], span: Range<usize>, file: &str, src: &str) {
    if let Some(k) = key {
        if !allowed.contains(&k) {
            Report::build(ReportKind::Warning, (file, span.clone()))
                .with_code("lint.unknown_arg")
                .with_message(format!("Unknown argument '{}' on {} (expected one of: {})", k, elem, allowed.join(", ")))
                .with_label(Label::new((file, span)).with_color(Color::Yellow))
                .finish()
                .eprint((file, Source::from(src)))
                .unwrap();
        }
    }
}

fn diag(file: &str, src: &str, code: &str, msg: &str, span: Range<usize>) {
    Report::build(ReportKind::Error, (file, span.clone()))
        .with_code(code)
        .with_message(msg)
        .with_label(Label::new((file, span)).with_color(Color::Red))
        .finish()
        .eprint((file, Source::from(src)))
        .unwrap();
}

pub fn eval_expr(expr: &Expr, vars: &HashMap<String, Quantity>, file: &str, src: &str) -> Result<Quantity, ()> {
    match expr {
        Expr::NumLit { num, .. } => Ok(Quantity { val: *num, dim: Dim::Scalar }),
        Expr::StrLit { span, .. } => {
            diag(file, src, "type.unexpected_string", "String literal cannot be used as a numeric quantity", span.clone());
            Err(())
        }
        Expr::Call { name, args, span } => {
            let v = eval_call_to_val(name, args, vars, file, src, span.clone())?;
            match v {
                crate::vm_ast::Value::Num(n) => Ok(Quantity { val: n, dim: Dim::Scalar }),
                crate::vm_ast::Value::Json(j) => match j.as_f64() {
                    Some(n) => Ok(Quantity { val: n, dim: Dim::Scalar }),
                    None => {
                        diag(file, src, "type.expected_number", &format!("Call '{}' returned non-numeric JSON", name), span.clone());
                        Err(())
                    }
                },
                crate::vm_ast::Value::Bool(b) => Ok(Quantity { val: if b { 1.0 } else { 0.0 }, dim: Dim::Scalar }),
                other => {
                    diag(
                        file,
                        src,
                        "type.expected_number",
                        &format!("Call '{}' returned non-numeric value '{}' (expected number or numeric JSON)", name, other.display()),
                        span.clone(),
                    );
                    Err(())
                }
            }
        }
        Expr::UnitLit { num, unit, span } => match unit.as_str() {
            "mm" => Ok(Quantity { val: num / 1000.0, dim: Dim::Length }),
            "cm" => Ok(Quantity { val: num / 100.0, dim: Dim::Length }),
            "m" => Ok(Quantity { val: *num, dim: Dim::Length }),
            "ft" => Ok(Quantity { val: num * 0.3048, dim: Dim::Length }),
            "in" => Ok(Quantity { val: num * 0.0254, dim: Dim::Length }),
            "m2" => Ok(Quantity { val: *num, dim: Dim::Area }),
            "sqft" => Ok(Quantity { val: num * 0.092903, dim: Dim::Area }),
            "m3" => Ok(Quantity { val: *num, dim: Dim::Volume }),
            "deg" => Ok(Quantity { val: *num, dim: Dim::Angle }),
            "kN" => Ok(Quantity { val: *num, dim: Dim::Force }),
            "kNm" => Ok(Quantity { val: *num, dim: Dim::Moment }),
            "kg" => Ok(Quantity { val: *num, dim: Dim::Mass }),
            "t" => Ok(Quantity { val: num * 1000.0, dim: Dim::Mass }),
            "C" | "K" => Ok(Quantity { val: *num, dim: Dim::Temperature }),
            "kWh" => Ok(Quantity { val: *num, dim: Dim::Energy }),
            "kW" => Ok(Quantity { val: *num, dim: Dim::Power }),
            "INR" | "USD" => Ok(Quantity { val: *num, dim: Dim::Currency }),
            _ => {
                diag(file, src, "type.unknown_unit", &format!("Unknown physical unit '{}'", unit), span.clone());
                Err(())
            }
        },
        Expr::Ident { name, span } => vars.get(name).copied().ok_or_else(|| {
            let hint = suggest_name(name, vars.keys()).map(|s| format!(" (did you mean '{}'?)", s)).unwrap_or_default();
            diag(file, src, "name.undefined", &format!("Undefined variable '{}'{}", name, hint), span.clone());
        }),
        Expr::ListLit { span, .. } => {
            diag(file, src, "type.unexpected_list", "List literal cannot be used as a scalar value", span.clone());
            Err(())
        }
        Expr::Binary { left, op, right, span } => {
            let l = eval_expr(left, vars, file, src)?;
            let r = eval_expr(right, vars, file, src)?;
            match (op, l.dim, r.dim) {
                (BinOp::Add, d1, d2) if d1 == d2 => Ok(Quantity { val: l.val + r.val, dim: d1 }),
                (BinOp::Sub, d1, d2) if d1 == d2 => Ok(Quantity { val: l.val - r.val, dim: d1 }),
                (BinOp::Mul, Dim::Length, Dim::Length) => Ok(Quantity { val: l.val * r.val, dim: Dim::Area }),
                (BinOp::Mul, Dim::Area, Dim::Length) | (BinOp::Mul, Dim::Length, Dim::Area) => {
                    Ok(Quantity { val: l.val * r.val, dim: Dim::Volume })
                }
                (BinOp::Mul, Dim::Scalar, d) | (BinOp::Mul, d, Dim::Scalar) => Ok(Quantity { val: l.val * r.val, dim: d }),
                (BinOp::Mul, Dim::Pressure, Dim::Area) | (BinOp::Mul, Dim::Area, Dim::Pressure) => {
                    Ok(Quantity { val: l.val * r.val, dim: Dim::Force })
                }
                (BinOp::Mul, Dim::Force, Dim::Length) | (BinOp::Mul, Dim::Length, Dim::Force) => {
                    Ok(Quantity { val: l.val * r.val, dim: Dim::Moment })
                }
                (BinOp::Mul, Dim::LinearLoad, Dim::Length) | (BinOp::Mul, Dim::Length, Dim::LinearLoad) => {
                    Ok(Quantity { val: l.val * r.val, dim: Dim::Force })
                }
                (BinOp::Mul, Dim::Density, Dim::Volume) | (BinOp::Mul, Dim::Volume, Dim::Density) => {
                    Ok(Quantity { val: l.val * r.val, dim: Dim::Mass })
                }
                (BinOp::Div, Dim::Force, Dim::Area) => Ok(Quantity { val: l.val / r.val, dim: Dim::Pressure }),
                (BinOp::Div, Dim::Force, Dim::Length) => Ok(Quantity { val: l.val / r.val, dim: Dim::LinearLoad }),
                (BinOp::Div, Dim::Mass, Dim::Volume) => Ok(Quantity { val: l.val / r.val, dim: Dim::Density }),
                (BinOp::Div, d, Dim::Scalar) => Ok(Quantity { val: l.val / r.val, dim: d }),
                (BinOp::Div, d1, d2) if d1 == d2 => Ok(Quantity { val: l.val / r.val, dim: Dim::Scalar }),
                _ => {
                    diag(file, src, "type.dimension_mismatch", &format!("Cannot apply {:?} to {:?} and {:?}", op, l.dim, r.dim), span.clone());
                    Err(())
                }
            }
        }
    }
}

fn expect_length(q: Quantity, span: Range<usize>, file: &str, src: &str) -> Result<f64, ()> {
    if q.dim == Dim::Length {
        Ok(q.val)
    } else {
        diag(file, src, "type.expected_length", &format!("Expected Length, got {:?}", q.dim), span);
        Err(())
    }
}

struct ComponentDef {
    defaults: HashMap<String, Quantity>,
    requires: Vec<Requirement>,
}

pub fn evaluate(stmts: Vec<Stmt>, file: &str, src: &str) -> Result<Building, ()> {
    let mut vars: HashMap<String, Quantity> = HashMap::new();
    let mut components: HashMap<String, ComponentDef> = HashMap::new();
    let mut building = Building {
        name: "Building".into(),
        site: None,
        grid: None,
        levels: vec![],
        stairs: vec![],
        railings: vec![],
        roofs: vec![],
        domes: vec![],
        ramps: vec![],
        balconies: vec![],
        rules: vec![],
        waivers: vec![],
        tests: vec![],
    };

    eval_stmt_list(stmts, &mut vars, &mut components, &mut building, file, src)?;
    Ok(building)
}

fn eval_cond(c: &Cond, vars: &HashMap<String, Quantity>, file: &str, src: &str) -> Result<bool, ()> {
    let l = eval_expr(&c.left, vars, file, src)?;
    let r = eval_expr(&c.right, vars, file, src)?;
    if l.dim != r.dim {
        diag(file, src, "type.dimension_mismatch", &format!("Cannot compare {:?} with {:?}", l.dim, r.dim), c.span.clone());
        return Err(());
    }
    let (a, b, eps) = (l.val, r.val, 1e-9);
    Ok(match c.op.as_str() {
        "==" => (a - b).abs() < eps,
        "!=" => (a - b).abs() >= eps,
        ">=" => a >= b - eps,
        "<=" => a <= b + eps,
        ">" => a > b + eps,
        "<" => a < b - eps,
        _ => false,
    })
}

/// Resolves for/if/match/enum into a flat statement list. Loop variables and enum
/// variants are re-emitted as `let` bindings so later evaluation sees the right values.
fn expand(stmts: Vec<Stmt>, vars: &mut HashMap<String, Quantity>, file: &str, src: &str) -> Result<Vec<Stmt>, ()> {
    let mut out = Vec::new();
    for s in stmts {
        match s {
            Stmt::Let { name, expr } => {
                let q = eval_expr(&expr, vars, file, src)?;
                vars.insert(name.clone(), q);
                out.push(Stmt::Let { name, expr });
            }
            Stmt::Enum { variants } => {
                for (i, v) in variants.into_iter().enumerate() {
                    vars.insert(v.clone(), Quantity { val: i as f64, dim: Dim::Scalar });
                    out.push(Stmt::Let { name: v, expr: Expr::NumLit { num: i as f64, span: 0..0 } });
                }
            }
            Stmt::For { var, iter, body, span } => {
                let Expr::ListLit { items, .. } = iter else {
                    diag(file, src, "type.expected_list", "'for' expects a list or range(...)", span);
                    return Err(());
                };
                for it in items {
                    let q = eval_expr(&it, vars, file, src)?;
                    vars.insert(var.clone(), q);
                    out.push(Stmt::Let { name: var.clone(), expr: it });
                    out.extend(expand(body.clone(), vars, file, src)?);
                }
            }
            Stmt::If { cond, then_body, else_body } => {
                let branch = if eval_cond(&cond, vars, file, src)? { then_body } else { else_body };
                out.extend(expand(branch, vars, file, src)?);
            }
            Stmt::Match { subject, arms } => {
                let subj = eval_expr(&subject, vars, file, src)?;
                for (pat, body) in arms {
                    let hit = matches!(&pat, Expr::Ident { name, .. } if name == "_")
                        || eval_expr(&pat, vars, file, src)?.val == subj.val;
                    if hit {
                        out.extend(expand(body, vars, file, src)?);
                        break;
                    }
                }
            }
            other => out.push(other),
        }
    }
    Ok(out)
}

fn build_shared_wall_graph(rooms: &[Room], level_height: f64, level_name: &str) -> Vec<WallSegment> {
    let mut walls = Vec::new();
    let mut id_counter = 1;

    for r in rooms {
        if !r.points.is_empty() {
            let n = r.points.len();
            for i in 0..n {
                let (x1, y1) = r.points[i];
                let (x2, y2) = r.points[(i + 1) % n];
                walls.push(WallSegment {
                    id: format!("{}_W{}", level_name, id_counter),
                    x1, y1, x2, y2,
                    thickness_m: 0.230,
                    bulge: 0.0,
                    height_m: level_height,
                    is_exterior: true,
                    material: "BrickCavity230".into(),
                    role: "LoadBearing".into(),
                });
                id_counter += 1;
            }
            continue;
        }
        let edges = [
            ("North", r.x, r.y, r.x + r.width_m, r.y),
            ("South", r.x, r.y + r.depth_m, r.x + r.width_m, r.y + r.depth_m),
            ("West",  r.x, r.y, r.x, r.y + r.depth_m),
            ("East",  r.x + r.width_m, r.y, r.x + r.width_m, r.y + r.depth_m),
        ];

        for (dir, x1, y1, x2, y2) in edges {
            let is_shared = rooms.iter().any(|other| {
                if other.name == r.name { return false; }
                match dir {
                    "North" => (other.y + other.depth_m - r.y).abs() < 0.01 && other.x < r.x + r.width_m && other.x + other.width_m > r.x,
                    "South" => (r.y + r.depth_m - other.y).abs() < 0.01 && other.x < r.x + r.width_m && other.x + other.width_m > r.x,
                    "West"  => (other.x + other.width_m - r.x).abs() < 0.01 && other.y < r.y + r.depth_m && other.y + other.depth_m > r.y,
                    "East"  => (r.x + r.width_m - other.x).abs() < 0.01 && other.y < r.y + r.depth_m && other.y + other.depth_m > r.y,
                    _ => false,
                }
            });

            // Deduplicate shared walls so we only emit one partition wall between two touching rooms
            if is_shared && (dir == "South" || dir == "East") {
                continue;
            }

            walls.push(WallSegment {
                id: format!("{}_W{}", level_name, id_counter),
                x1,
                y1,
                x2,
                y2,
                thickness_m: if is_shared { 0.115 } else { 0.230 },
                bulge: 0.0,
                height_m: level_height,
                is_exterior: !is_shared,
                material: if is_shared { "BrickPartition".into() } else { "BrickCavity230".into() },
                role: if is_shared { "Partition".into() } else { "LoadBearing".into() },
            });
            id_counter += 1;
        }
    }
    walls
}

fn eval_expr_to_val(expr: &Expr, vars: &HashMap<String, Quantity>, file: &str, src: &str) -> Result<crate::vm_ast::Value, ()> {
    match expr {
        Expr::StrLit { s, .. } => Ok(crate::vm_ast::Value::Str(s.clone())),
        Expr::Call { name, args, span } => eval_call_to_val(name, args, vars, file, src, span.clone()),
        Expr::ListLit { items, .. } => {
            let mut out = Vec::new();
            for it in items { out.push(eval_expr_to_val(it, vars, file, src)?); }
            Ok(crate::vm_ast::Value::List(std::rc::Rc::new(std::cell::RefCell::new(out))))
        }
        _ => Ok(crate::vm_ast::Value::Num(eval_expr(expr, vars, file, src)?.val)),
    }
}

fn eval_call_to_val(
    name: &str,
    args: &[Expr],
    vars: &HashMap<String, Quantity>,
    file: &str,
    src: &str,
    span: Range<usize>,
) -> Result<crate::vm_ast::Value, ()> {
    let mut vals = Vec::new();
    for a in args {
        vals.push(eval_expr_to_val(a, vars, file, src)?);
    }
    let env = crate::vm::Env {
        fns: HashMap::new(),
        fn_meta: HashMap::new(),
        structs: HashMap::new(),
        enums: HashMap::new(),
        derives: HashMap::new(),
        methods: HashMap::new(),
        cli_args: vec![],
        src: src.to_string(),
        file: file.to_string(),
    };
    let mut stack = vec![];
    crate::vm::call_fn(name, vals, &env, &mut stack).map_err(|e| {
        diag(file, src, "runtime.call_error", &e, span);
    })
}

fn resolve_module_path(path: &[String]) -> Option<String> {
    crate::pkg::resolve_module(path)
}

fn eval_stmt_list(
    stmts: Vec<Stmt>,
    vars: &mut HashMap<String, Quantity>,
    components: &mut HashMap<String, ComponentDef>,
    building: &mut Building,
    file: &str,
    src: &str,
) -> Result<(), ()> {
    for stmt in stmts {
        match stmt {
            Stmt::Use { path, span } => {
                let Some(mod_path) = resolve_module_path(&path) else {
                    let display = format!("{}.slp", path.join("/"));
                    diag(file, src, "module.not_found", &format!("Cannot find module '{}' (checked local path and .shilp_deps/)", display), span);
                    return Err(());
                };
                let Ok(mod_src) = fs::read_to_string(&mod_path) else {
                    diag(file, src, "module.not_found", &format!("Cannot read module '{}'", mod_path), span);
                    return Err(());
                };
                let tokens = lexer::lex(&mod_src).map_err(|(m, s)| diag(&mod_path, &mod_src, "lex.error", &m, s))?;
                let mut p = Parser::new(tokens, &mod_path, &mod_src);
                let mod_stmts = p.parse_program()?;
                eval_stmt_list(mod_stmts, vars, components, building, &mod_path, &mod_src)?;
            }
            Stmt::EvalCall { name, args, span } => {
                let _ = eval_call_to_val(&name, &args, vars, file, src, span)?;
            }
            Stmt::Let { name, expr } => {
                let q = eval_expr(&expr, vars, file, src)?;
                vars.insert(name, q);
            }
            Stmt::Nop => {}
            s @ (Stmt::For { .. } | Stmt::If { .. } | Stmt::Match { .. } | Stmt::Enum { .. }) => {
                let flat = expand(vec![s], vars, file, src)?;
                eval_stmt_list(flat, vars, components, building, file, src)?;
            }
            Stmt::Test { name, asserts } => {
                let mut failures = Vec::new();
                for c in &asserts {
                    if !eval_cond(c, vars, file, src)? {
                        failures.push(src[c.span.clone()].to_string());
                    }
                }
                building.tests.push(TestResult { name, failures });
            }
            Stmt::Component { name, params, requires } => {
                let mut defaults = HashMap::new();
                for p in params {
                    if let Some(def_expr) = p.default {
                        defaults.insert(p.name, eval_expr(&def_expr, vars, file, src)?);
                    }
                }
                components.insert(name, ComponentDef { defaults, requires });
            }
            Stmt::Site { name, args, span } => {
                if args.len() < 2 {
                    diag(file, src, "type.args", "site requires at least width and depth", span);
                    return Err(());
                }
                let w = expect_length(eval_expr(&args[0].val, vars, file, src)?, args[0].span.clone(), file, src)?;
                let d = expect_length(eval_expr(&args[1].val, vars, file, src)?, args[1].span.clone(), file, src)?;
                let (mut front, mut rear, mut left, mut right, mut north, mut sx, mut sy) = (3.0, 1.5, 1.5, 1.5, 0.0, 0.0, 0.0);
                for a in args.into_iter().skip(2) {
                    match a.key.as_deref() {
                        Some("front") => front = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("rear")  => rear  = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("left")  => left  = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("right") => right = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("north") => north = eval_expr(&a.val, vars, file, src)?.val,
                        Some("slope_x") => sx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("slope_y") => sy = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        other => warn_unknown_arg(other, "site", &["front", "rear", "left", "right", "north", "slope_x", "slope_y"], a.span, file, src),
                    }
                }
                building.site = Some(Site {
                    name, width_m: w, depth_m: d,
                    setback_front: front, setback_rear: rear, setback_left: left, setback_right: right,
                    north_deg: north, slope_x: sx, slope_y: sy,
                });
            }
            Stmt::Grid { name, args, .. } => {
                let mut x_axes = Vec::new();
                let mut y_axes = Vec::new();
                for a in args {
                    if let Expr::ListLit { items, .. } = a.val {
                        let mut vals = Vec::new();
                        for it in items {
                            vals.push(expect_length(eval_expr(&it, vars, file, src)?, it.span(), file, src)?);
                        }
                        if a.key.as_deref() == Some("x") { x_axes = vals; }
                        else if a.key.as_deref() == Some("y") { y_axes = vals; }
                    }
                }
                building.grid = Some(AxisGrid { name, x_axes, y_axes });
            }
            Stmt::Building { name, site, body, span } => {
                if building.site.as_ref().map(|s| s.name.as_str()) != Some(site.as_str()) {
                    diag(file, src, "type.unknown_site", &format!("Building '{}' references undefined site '{}'", name, site), span);
                    return Err(());
                }
                building.name = name;
                eval_stmt_list(body, vars, components, building, file, src)?;
            }
            Stmt::RepeatLevel { prefix, start, end, args, body, span } => {
                let mut expanded = Vec::new();
                for n in start..=end {
                    let prev_name = if n == start {
                        building.levels.last().map(|l| l.name.clone())
                    } else {
                        Some(format!("{}_{}", prefix, n - 1))
                    };
                    expanded.push(Stmt::Level {
                        name: format!("{}_{}", prefix, n),
                        args: args.clone(),
                        rel: prev_name.map(|p| ("above".into(), p)),
                        body: body.clone(),
                        span: span.clone(),
                    });
                }
                eval_stmt_list(expanded, vars, components, building, file, src)?;
            }
            Stmt::Level { name, args, rel, body, span } => {
                let mut height_m = 3.0;
                for a in args {
                    if a.key.as_deref() == Some("height") {
                        height_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?;
                    }
                }
                let elevation_m = match rel {
                    None => 0.0,
                    Some((dir, target)) => {
                        let Some(ref_lvl) = building.levels.iter().find(|l| l.name == target) else {
                            diag(file, src, "layout.unknown_level", &format!("Unknown reference level '{}'", target), span);
                            return Err(());
                        };
                        if dir == "above" { ref_lvl.elevation_m + ref_lvl.height_m } else { ref_lvl.elevation_m - height_m }
                    }
                };

                let mut rooms: Vec<Room> = Vec::new();
                let mut extra_walls: Vec<WallSegment> = Vec::new();
                let mut room_nodes: Vec<crate::solver::RoomNode> = Vec::new();
                let mut room_explicit: Vec<(Option<f64>, Option<f64>)> = Vec::new();
                let mut room_constraints: Vec<(String, Option<f64>, Option<f64>)> = Vec::new();
                let mut doors = Vec::new();
                let mut windows = Vec::new();
                let mut curtain_walls = Vec::new();
                let mut columns = Vec::new();
                let mut beams = Vec::new();
                let mut slabs = Vec::new();
                let mut voids = Vec::new();

                let body = expand(body, &mut vars.clone(), file, src)?;
                for inner in body {
                    match inner {
                        Stmt::Let { name, expr } => {
                            let q = eval_expr(&expr, vars, file, src)?;
                            vars.insert(name, q);
                        }
                        Stmt::EvalCall { name, args, span } => {
                            let _ = eval_call_to_val(&name, &args, vars, file, src, span)?;
                        }
                        Stmt::Room { name, args, span } => {
                            let mut width_m = 0.0;
                            let mut depth_m = 0.0;
                            let mut kind = String::from("Habitable");
                            let mut finish = String::from("VitrifiedTile");
                            let mut rel: Option<(String, String)> = None;
                            let mut explicit_x = None;
                            let mut explicit_y = None;
                            let mut min_area: Option<f64> = None;
                            let mut max_aspect: Option<f64> = None;
                            let mut points: Vec<(f64, f64)> = Vec::new();

                            for a in args {
                                match a.key.as_deref() {
                                    Some("width") => width_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => depth_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("x") => explicit_x = Some(expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?),
                                    Some("y") => explicit_y = Some(expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?),
                                    Some("points") => {
                                        if let Expr::ListLit { items, .. } = a.val {
                                            let mut coords = Vec::new();
                                            for it in items {
                                                coords.push(expect_length(eval_expr(&it, vars, file, src)?, it.span(), file, src)?);
                                            }
                                            for pair in coords.chunks_exact(2) {
                                                points.push((pair[0], pair[1]));
                                            }
                                        }
                                    }
                                    Some("kind") => if let Expr::Ident { name: k, .. } = a.val { kind = k; },
                                    Some("finish") => if let Expr::Ident { name: f, .. } = a.val { finish = f; },
                                    Some("right_of") => if let Expr::Ident { name: t, .. } = a.val { rel = Some(("right_of".into(), t)); },
                                    Some("left_of")  => if let Expr::Ident { name: t, .. } = a.val { rel = Some(("left_of".into(), t)); },
                                    Some("below")    => if let Expr::Ident { name: t, .. } = a.val { rel = Some(("below".into(), t)); },
                                    Some("above")    => if let Expr::Ident { name: t, .. } = a.val { rel = Some(("above".into(), t)); },
                                    Some("min_area") => {
                                        let q = eval_expr(&a.val, vars, file, src)?;
                                        if q.dim != Dim::Area {
                                            diag(file, src, "type.expected_area", &format!("Expected Area for min_area, got {:?}", q.dim), a.span);
                                            return Err(());
                                        }
                                        min_area = Some(q.val);
                                    }
                                    Some("max_aspect") => max_aspect = Some(eval_expr(&a.val, vars, file, src)?.val),
                                    other => warn_unknown_arg(other, "room", &["width", "depth", "x", "y", "kind", "finish", "right_of", "left_of", "below", "above", "points", "min_area", "max_aspect"], a.span, file, src),
                                }
                            }

                            if !points.is_empty() {
                                let min_x = points.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
                                let max_x = points.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
                                let min_y = points.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
                                let max_y = points.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
                                width_m = max_x - min_x;
                                depth_m = max_y - min_y;
                                explicit_x = Some(min_x);
                                explicit_y = Some(min_y);
                            }
                            let rel_node = match rel {
                                None => crate::solver::SpatialRel::Fixed {
                                    x: explicit_x.unwrap_or(0.0),
                                    y: explicit_y.unwrap_or(0.0),
                                },
                                Some((dir, target)) => match dir.as_str() {
                                    "right_of" => crate::solver::SpatialRel::RightOf { target, gap: 0.0 },
                                    "left_of" => crate::solver::SpatialRel::LeftOf { target, gap: 0.0 },
                                    "below" => crate::solver::SpatialRel::Below { target, gap: 0.0 },
                                    "above" => crate::solver::SpatialRel::Above { target, gap: 0.0 },
                                    _ => crate::solver::SpatialRel::Fixed { x: 0.0, y: 0.0 },
                                },
                            };
                            room_nodes.push(crate::solver::RoomNode {
                                name: name.clone(),
                                width: width_m,
                                depth: depth_m,
                                rel: rel_node,
                            });
                            room_explicit.push((explicit_x, explicit_y));
                            if min_area.is_some() || max_aspect.is_some() {
                                room_constraints.push((name.clone(), min_area, max_aspect));
                            }
                            rooms.push(Room { name, kind, finish, width_m, depth_m, x: 0.0, y: 0.0, points, span });
                        }
                        Stmt::Wall { name: w_name, args, .. } => {
                            let (mut x1, mut y1, mut x2, mut y2, mut thick, mut bulge) = (0.0, 0.0, 0.0, 0.0, 0.230, 0.0);
                            for a in args {
                                match a.key.as_deref() {
                                    Some("x1") => x1 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y1") => y1 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("x2") => x2 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y2") => y2 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("thickness") => thick = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("bulge") | Some("arc") => bulge = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    _ => {}
                                }
                            }
                            extra_walls.push(WallSegment {
                                id: format!("{}_{}", name, w_name),
                                x1, y1, x2, y2,
                                thickness_m: thick,
                                bulge,
                                height_m,
                                is_exterior: true,
                                material: "BrickCavity230".into(),
                                role: if bulge.abs() > 1e-4 { "CurvedWall".into() } else { "Custom".into() },
                            });
                        }
                        Stmt::Dome { name: d_name, args, .. } => {
                            let (mut dx, mut dy, mut radius_m, mut dome_h) = (0.0, 0.0, 3.0, 2.0);
                            for a in args {
                                match a.key.as_deref() {
                                    Some("x") => dx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y") => dy = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("radius") => radius_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("height") => dome_h = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    _ => {}
                                }
                            }
                            building.domes.push(Dome { name: d_name, x: dx, y: dy, radius_m, height_m: dome_h, z_base_m: elevation_m + height_m });
                        }
                        Stmt::Balcony { name: b_name, args, .. } => {
                            let (mut bx, mut by, mut bw, mut bd) = (0.0, 0.0, 3.0, 1.5);
                            for a in args {
                                match a.key.as_deref() {
                                    Some("x") => bx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y") => by = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("width") => bw = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => bd = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    other => warn_unknown_arg(other, "balcony", &["x", "y", "width", "depth"], a.span, file, src),
                                }
                            }
                            building.balconies.push(Balcony { name: b_name, x: bx, y: by, width_m: bw, depth_m: bd, z_m: elevation_m });
                        }
                        Stmt::Ramp { name: r_name, args, .. } => {
                            let (mut x1, mut y1, mut x2, mut y2, mut w, mut h) = (0.0, 0.0, 4.0, 0.0, 1.2, 0.6);
                            for a in args {
                                match a.key.as_deref() {
                                    Some("x1") => x1 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y1") => y1 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("x2") => x2 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y2") => y2 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("width") => w = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("height") => h = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    other => warn_unknown_arg(other, "ramp", &["x1", "y1", "x2", "y2", "width", "height"], a.span, file, src),
                                }
                            }
                            building.ramps.push(Ramp { name: r_name, x1, y1, x2, y2, width_m: w, z1: elevation_m, z2: elevation_m + h });
                        }
                        Stmt::Door { name, args, placement, span } => {
                            let mut width_q = components.get("Door").and_then(|c| c.defaults.get("width").copied())
                                .unwrap_or(Quantity { val: 0.9, dim: Dim::Length });
                            let mut height_q = components.get("Door").and_then(|c| c.defaults.get("height").copied())
                                .unwrap_or(Quantity { val: 2.1, dim: Dim::Length });
                            let mut material = String::from("TeakWood");
                            let mut offset_m: Option<f64> = None;
                            for a in args {
                                match a.key.as_deref() {
                                    Some("width") => width_q = eval_expr(&a.val, vars, file, src)?,
                                    Some("height") => height_q = eval_expr(&a.val, vars, file, src)?,
                                    Some("offset") => offset_m = Some(expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?),
                                    Some("material") => if let Expr::Ident { name: m, .. } = a.val { material = m; },
                                    other => warn_unknown_arg(other, "door", &["width", "height", "material", "offset"], a.span, file, src),
                                }
                            }
                            let final_placement = match placement {
                                DoorPlacement::OnWall { wall, .. } => DoorPlacement::OnWall { wall, offset_m },
                                other => other,
                            };
                            let width_m = expect_length(width_q, span.clone(), file, src)?;
                            let height_m = expect_length(height_q, span.clone(), file, src)?;
                            check_component_contract("Door", "width", width_q, components, vars, &span, file, src)?;
                            check_component_contract("Door", "height", height_q, components, vars, &span, file, src)?;
                            doors.push(Door { name, width_m, height_m, material, placement: final_placement, span });
                        }
                        Stmt::Window { name, args, room, wall_dir, span } => {
                            let mut width_q = components.get("Window").and_then(|c| c.defaults.get("width").copied())
                                .unwrap_or(Quantity { val: 1.2, dim: Dim::Length });
                            let mut height_q = components.get("Window").and_then(|c| c.defaults.get("height").copied())
                                .unwrap_or(Quantity { val: 1.2, dim: Dim::Length });
                            let mut sill_q = Quantity { val: 0.9, dim: Dim::Length };
                            let mut wall_offset_m: Option<f64> = None;
                            for a in args {
                                match a.key.as_deref() {
                                    Some("width") => width_q = eval_expr(&a.val, vars, file, src)?,
                                    Some("height") => height_q = eval_expr(&a.val, vars, file, src)?,
                                    Some("sill") => sill_q = eval_expr(&a.val, vars, file, src)?,
                                    Some("offset") => wall_offset_m = Some(expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?),
                                    other => warn_unknown_arg(other, "window", &["width", "height", "sill", "offset"], a.span, file, src),
                                }
                            }
                            let width_m = expect_length(width_q, span.clone(), file, src)?;
                            let height_m = expect_length(height_q, span.clone(), file, src)?;
                            let sill_m = expect_length(sill_q, span.clone(), file, src)?;
                            check_component_contract("Window", "width", width_q, components, vars, &span, file, src)?;
                            windows.push(Window { name, width_m, height_m, sill_m, room, wall_dir, wall_offset_m, span });
                        }
                        Stmt::CurtainWall { name, args, room, wall_dir, span } => {
                            let mut gw = 1.2;
                            let mut gh = 2.4;
                            for a in args {
                                match a.key.as_deref() {
                                    Some("grid_w") => gw = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("grid_h") => gh = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    other => warn_unknown_arg(other, "curtain_wall", &["grid_w", "grid_h"], a.span, file, src),
                                }
                            }
                            curtain_walls.push(CurtainWall { name, grid_w_m: gw, grid_h_m: gh, room, wall_dir, span });
                        }
                        Stmt::PolarArray { name: aname, args, .. } => {
                            let (mut cx, mut cy, mut rad, mut count, mut cw, mut cd) = (0.0, 0.0, 3.0, 6usize, 0.3, 0.3);
                            for a in args {
                                match a.key.as_deref() {
                                    Some("cx") => cx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("cy") => cy = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("radius") => rad = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("count") => count = eval_expr(&a.val, vars, file, src)?.val.max(1.0) as usize,
                                    Some("width") => cw = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => cd = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    other => warn_unknown_arg(other, "polar_array", &["cx", "cy", "radius", "count", "width", "depth"], a.span, file, src),
                                }
                            }
                            for i in 0..count {
                                let th = 2.0 * std::f64::consts::PI * (i as f64 / count as f64);
                                columns.push(Column {
                                    name: format!("{}_{}", aname, i + 1),
                                    width_m: cw, depth_m: cd, material: "RCC".into(),
                                    x: cx + rad * th.cos(), y: cy + rad * th.sin(),
                                });
                            }
                        }
                        Stmt::RectArray { name: aname, args, .. } => {
                            let (mut ox, mut oy, mut nx, mut ny, mut dx, mut dy, mut cw, mut cd) = (0.0, 0.0, 2usize, 2usize, 4.0, 4.0, 0.3, 0.3);
                            for a in args {
                                match a.key.as_deref() {
                                    Some("x") => ox = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("y") => oy = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("nx") => nx = eval_expr(&a.val, vars, file, src)?.val.max(1.0) as usize,
                                    Some("ny") => ny = eval_expr(&a.val, vars, file, src)?.val.max(1.0) as usize,
                                    Some("dx") => dx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("dy") => dy = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("width") => cw = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => cd = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    other => warn_unknown_arg(other, "rect_array", &["x", "y", "nx", "ny", "dx", "dy", "width", "depth"], a.span, file, src),
                                }
                            }
                            let mut idx = 1;
                            for ix in 0..nx {
                                for iy in 0..ny {
                                    columns.push(Column {
                                        name: format!("{}_{}", aname, idx),
                                        width_m: cw, depth_m: cd, material: "RCC".into(),
                                        x: ox + (ix as f64) * dx, y: oy + (iy as f64) * dy,
                                    });
                                    idx += 1;
                                }
                            }
                        }
                        Stmt::Column { name, args, x, y, span } => {
                            let mut w = 0.3;
                            let mut d = 0.3;
                            let mut material = String::from("RCC");
                            for a in args {
                                match a.key.as_deref() {
                                    Some("width") => w = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => d = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("material") => if let Expr::Ident { name: m, .. } = a.val { material = m; },
                                    _ => {}
                                }
                            }
                            let cx = expect_length(eval_expr(&x, vars, file, src)?, span.clone(), file, src)?;
                            let cy = expect_length(eval_expr(&y, vars, file, src)?, span, file, src)?;
                            columns.push(Column { name, width_m: w, depth_m: d, material, x: cx, y: cy });
                        }
                        Stmt::Beam { name, args, from, to, span } => {
                            let mut w = 0.23;
                            let mut d = 0.45;
                            let mut material = String::from("RCC");
                            for a in args {
                                match a.key.as_deref() {
                                    Some("width") => w = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => d = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("material") => if let Expr::Ident { name: m, .. } = a.val { material = m; },
                                    _ => {}
                                }
                            }
                            let x1 = expect_length(eval_expr(&from.0, vars, file, src)?, span.clone(), file, src)?;
                            let y1 = expect_length(eval_expr(&from.1, vars, file, src)?, span.clone(), file, src)?;
                            let x2 = expect_length(eval_expr(&to.0, vars, file, src)?, span.clone(), file, src)?;
                            let y2 = expect_length(eval_expr(&to.1, vars, file, src)?, span, file, src)?;
                            beams.push(Beam { name, width_m: w, depth_m: d, material, x1, y1, x2, y2 });
                        }
                        Stmt::Slab { name, args, .. } => {
                            let mut t = 0.15;
                            let mut material = String::from("RCC");
                            for a in args {
                                match a.key.as_deref() {
                                    Some("thickness") => t = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("material") => if let Expr::Ident { name: m, .. } = a.val { material = m; },
                                    _ => {}
                                }
                            }
                            slabs.push(Slab { name, thickness_m: t, material });
                        }
                        Stmt::Void { name, args, x, y, span } => {
                            let mut w = 1.2;
                            let mut d = 2.4;
                            for a in args {
                                match a.key.as_deref() {
                                    Some("width") => w = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    Some("depth") => d = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                                    _ => {}
                                }
                            }
                            let vx = expect_length(eval_expr(&x, vars, file, src)?, span.clone(), file, src)?;
                            let vy = expect_length(eval_expr(&y, vars, file, src)?, span.clone(), file, src)?;
                            voids.push(SlabVoid { name, x: vx, y: vy, width_m: w, depth_m: d, span });
                        }
                        _ => {}
                    }
                }

                let mut solved = match crate::solver::solve_layout(&room_nodes) {
                    Ok(s) => s,
                    Err(msg) => {
                        diag(file, src, "layout.solver_error", &msg, span.clone());
                        return Err(());
                    }
                };
                // Auto-pack unplaced rooms inside site buildable envelope when >= 2 are unplaced at origin
                let unplaced_idxs: Vec<usize> = room_nodes
                    .iter()
                    .enumerate()
                    .filter(|(idx, n)| {
                        matches!(n.rel, crate::solver::SpatialRel::Fixed { x, y } if x == 0.0 && y == 0.0)
                            && room_explicit[*idx].0.is_none()
                            && room_explicit[*idx].1.is_none()
                    })
                    .map(|(idx, _)| idx)
                    .collect();
                if unplaced_idxs.len() >= 2 {
                    if let Some(site) = &building.site {
                        let env_w = (site.width_m - site.setback_left - site.setback_right).max(1.0);
                        let env_d = (site.depth_m - site.setback_front - site.setback_rear).max(1.0);
                        let to_pack: Vec<(String, f64, f64)> = unplaced_idxs
                            .iter()
                            .map(|&i| (room_nodes[i].name.clone(), room_nodes[i].width, room_nodes[i].depth))
                            .collect();
                        match crate::solver::auto_pack_rooms(&to_pack, env_w, env_d) {
                            Ok(packed) => {
                                for (k, v) in packed {
                                    solved.insert(k, v);
                                }
                            }
                            Err(msg) => {
                                diag(file, src, "layout.autopack_overflow", &msg, span.clone());
                                return Err(());
                            }
                        }
                    }
                }
                if !room_constraints.is_empty() {
                    let errs = crate::solver::check_inequalities(&room_constraints, &solved);
                    if let Some(first) = errs.first() {
                        diag(file, src, "layout.constraint_violation", first, span);
                        return Err(());
                    }
                }
                for (r, (ex, ey)) in rooms.iter_mut().zip(room_explicit.into_iter()) {
                    if let Some(b) = solved.get(&r.name) {
                        r.x = ex.unwrap_or(b.x);
                        r.y = ey.unwrap_or(b.y);
                    }
                }

                let mut walls = build_shared_wall_graph(&rooms, height_m, &name);
                walls.extend(extra_walls);
                building.levels.push(Level {
                    name, elevation_m, height_m, rooms, walls, doors, windows, curtain_walls, columns, beams, slabs, voids,
                });
            }
            Stmt::Stair { name, args, from_lvl, to_lvl, span } => {
                let mut width_m = 1.0;
                let mut riser_m = 0.175;
                let mut tread_m = 0.250;
                let mut x = 0.0;
                let mut y = 0.0;
                let mut shape = String::from("Straight");
                for a in args {
                    match a.key.as_deref() {
                        Some("width") => width_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("riser") => riser_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("tread") => tread_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("x") => x = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("y") => y = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("shape") => if let Expr::Ident { name: sh, .. } = a.val { shape = sh; },
                        _ => {}
                    }
                }
                building.stairs.push(Stair { name, width_m, riser_m, tread_m, x, y, from_lvl, to_lvl, shape, span });
            }
            Stmt::Railing { name, args, target, .. } => {
                let mut height_m = 0.9;
                for a in args {
                    if a.key.as_deref() == Some("height") {
                        height_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?;
                    }
                }
                building.railings.push(Railing { name, height_m, target });
            }
            Stmt::Roof { name, args, .. } => {
                let mut slope_deg = 0.0;
                let mut overhang_m = 0.6;
                let mut material = String::from("MangaloreTile");
                for a in args {
                    match a.key.as_deref() {
                        Some("slope") => slope_deg = eval_expr(&a.val, vars, file, src)?.val,
                        Some("overhang") => overhang_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("material") => if let Expr::Ident { name: m, .. } = a.val { material = m; },
                        _ => {}
                    }
                }
                building.roofs.push(Roof { name, slope_deg, overhang_m, material });
            }
            Stmt::Dome { name, args, .. } => {
                let (mut dx, mut dy, mut radius_m, mut dome_h) = (0.0, 0.0, 3.0, 2.0);
                for a in args {
                    match a.key.as_deref() {
                        Some("x") => dx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("y") => dy = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("radius") => radius_m = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("height") => dome_h = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        _ => {}
                    }
                }
                let z_base_m = building.levels.last().map(|l| l.elevation_m + l.height_m).unwrap_or(3.0);
                building.domes.push(Dome { name, x: dx, y: dy, radius_m, height_m: dome_h, z_base_m });
            }
            Stmt::Ramp { name, args, .. } => {
                let (mut x1, mut y1, mut x2, mut y2, mut w, mut h) = (0.0, 0.0, 4.0, 0.0, 1.2, 0.6);
                for a in args {
                    match a.key.as_deref() {
                        Some("x1") => x1 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("y1") => y1 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("x2") => x2 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("y2") => y2 = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("width") => w = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("height") => h = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        _ => {}
                    }
                }
                building.ramps.push(Ramp { name, x1, y1, x2, y2, width_m: w, z1: 0.0, z2: h });
            }
            Stmt::Balcony { name, args, .. } => {
                let (mut bx, mut by, mut bw, mut bd) = (0.0, 0.0, 3.0, 1.5);
                for a in args {
                    match a.key.as_deref() {
                        Some("x") => bx = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("y") => by = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("width") => bw = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        Some("depth") => bd = expect_length(eval_expr(&a.val, vars, file, src)?, a.span, file, src)?,
                        other => warn_unknown_arg(other, "balcony", &["x", "y", "width", "depth"], a.span, file, src),
                    }
                }
                building.balconies.push(Balcony { name, x: bx, y: by, width_m: bw, depth_m: bd, z_m: 3.0 });
            }
            Stmt::PolarArray { .. } | Stmt::RectArray { .. } => {}
            Stmt::Waive { rule_name, target_name, reason, .. } => {
                building.waivers.push(Waiver { rule_name, target_name, reason });
            }
            Stmt::Rule { name, target, when_field, when_val, clause, field, op, rhs, is_warn, span } => {
                let threshold = eval_expr(&rhs, vars, file, src)?;
                building.rules.push(EvaluatedRule { name, target, when_field, when_val, clause, field, op, threshold, is_warn, span });
            }
            Stmt::Room { span, .. } | Stmt::Wall { span, .. } | Stmt::Door { span, .. }
            | Stmt::Window { span, .. } | Stmt::CurtainWall { span, .. }
            | Stmt::Column { span, .. } | Stmt::Beam { span, .. } | Stmt::Slab { span, .. } | Stmt::Void { span, .. } => {
                diag(file, src, "syntax.context", "Element must be declared inside a 'level' block", span);
                return Err(());
            }
        }
    }
    Ok(())
}

fn check_component_contract(
    comp_name: &str,
    param_name: &str,
    val: Quantity,
    components: &HashMap<String, ComponentDef>,
    vars: &HashMap<String, Quantity>,
    call_span: &Range<usize>,
    file: &str,
    src: &str,
) -> Result<(), ()> {
    if let Some(comp) = components.get(comp_name) {
        for req in &comp.requires {
            if req.field == param_name {
                let bound = eval_expr(&req.rhs, vars, file, src)?;
                let ok = match req.op.as_str() {
                    ">=" => val.val >= bound.val,
                    "<=" => val.val <= bound.val,
                    ">" => val.val > bound.val,
                    "<" => val.val < bound.val,
                    _ => true,
                };
                if !ok {
                    diag(
                        file,
                        src,
                        "component.requires_failed",
                        &format!("Component '{}' contract failed: {} ({:.2}m) requires {} {:.2}m", comp_name, param_name, val.val, req.op, bound.val),
                        call_span.clone(),
                    );
                    return Err(());
                }
            }
        }
    }
    Ok(())
}



