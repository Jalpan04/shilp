use shilp::{eval, geom3d, lexer, parser};

fn eval_src(src: &str) -> Result<shilp::ast::Building, ()> {
    let toks = lexer::lex(src).expect("lex failed");
    let stmts = parser::Parser::new(toks, "test.slp", src).parse_program()?;
    eval::evaluate(stmts, "test.slp", src)
}

#[test]
fn curved_wall_csg_door_and_window_openings() {
    let src = "\
site Plot(width = 20m, depth = 20m)
building Pavilion on Plot:
    level Ground(height = 3.2m):
        room Hall(width = 6m, depth = 5m, x = 0m, y = 0m)
        wall Curved(x1 = 0m, y1 = 5m, x2 = 8m, y2 = 5m, bulge = 2m, thickness = 0.23m)
        door D1(width = 1.0m, height = 2.1m, offset = 1.5m) on Curved
        window W1(width = 1.2m, height = 1.2m, sill = 0.9m, offset = 5.0m) on Curved
";
    let b = eval_src(src).expect("eval failed");
    let solids = geom3d::build_3d_solids(&b);
    let curved_parts: Vec<_> = solids.iter().filter(|s| s.id.starts_with("Ground_Curved_")).collect();
    assert!(
        curved_parts.len() >= 4,
        "expected split/sill/header CSG segments for curved wall, got {:?}",
        curved_parts.iter().map(|s| &s.id).collect::<Vec<_>>()
    );
    assert!(curved_parts.iter().any(|s| s.id.contains("_Head")), "expected header above opening");
    assert!(curved_parts.iter().any(|s| s.id.contains("_Sill")), "expected sill below window");
}

#[test]
fn room_min_area_and_max_aspect_reject_invalid() {
    let bad_area = "\
site Plot(width = 20m, depth = 20m)
building Small on Plot:
    level Ground(height = 3m):
        room Tiny(width = 2m, depth = 3m, min_area = 12m2)
";
    assert!(eval_src(bad_area).is_err(), "min_area violation should fail evaluation");

    let bad_aspect = "\
site Plot(width = 20m, depth = 20m)
building Narrow on Plot:
    level Ground(height = 3m):
        room Strip(width = 8m, depth = 2m, max_aspect = 2.0)
";
    assert!(eval_src(bad_aspect).is_err(), "max_aspect violation should fail evaluation");
}

#[test]
fn unplaced_rooms_auto_pack_without_overlap() {
    let src = "\
site Plot(width = 16m, depth = 16m)
building Packed on Plot:
    level Ground(height = 3m):
        room A(width = 5m, depth = 4m)
        room B(width = 5m, depth = 4m)
        room C(width = 5m, depth = 4m)
";
    let b = eval_src(src).expect("auto-pack eval failed");
    let rooms = &b.levels[0].rooms;
    assert_eq!(rooms.len(), 3);
    for i in 0..rooms.len() {
        for j in (i + 1)..rooms.len() {
            let a = &rooms[i];
            let c = &rooms[j];
            let overlap_x = a.x < c.x + c.width_m - 1e-6 && a.x + a.width_m > c.x + 1e-6;
            let overlap_y = a.y < c.y + c.depth_m - 1e-6 && a.y + a.depth_m > c.y + 1e-6;
            assert!(!(overlap_x && overlap_y), "rooms {} and {} overlap after auto-pack", a.name, c.name);
        }
    }
}
