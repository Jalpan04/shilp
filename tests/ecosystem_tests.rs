use shilp::ast::WallSegment;
use shilp::csg::{subtract_openings, WallOpening};
use shilp::solver::{auto_pack_rooms, check_inequalities};
use std::fs;
use std::process::Command;

fn shilp_bin(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_shilp"))
        .args(args)
        .output()
        .expect("run shilp")
}

#[test]
fn fails_generics_and_verify_work() {
    let dir = std::env::temp_dir().join("shilp_eco_tests");
    let _ = fs::create_dir_all(&dir);
    let ok_path = dir.join("ok_eco.slp");
    fs::write(
        &ok_path,
        r#"
fn id<T>(x: T) -> T:
    return x

verify "positive_id" for n in 1..5 step 1:
    let v = id(n)
    if v != n:
        throw("Mismatch")

print("GEN:", id(42), id("hi"))
"#,
    )
    .unwrap();
    let out = shilp_bin(&["run", ok_path.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {}", stderr);
    assert!(stdout.contains("VERIFY PASS positive_id (5 cases)"), "stdout: {}", stdout);
    assert!(stdout.contains("GEN: 42 hi"), "stdout: {}", stdout);

    let bad_fail = dir.join("bad_fail.slp");
    fs::write(
        &bad_fail,
        r#"
fn boom():
    throw("IoErr: disk full")

fn caller() fails {}:
    boom()
"#,
    )
    .unwrap();
    let bout = shilp_bin(&["run", bad_fail.to_str().unwrap()]);
    let berr = String::from_utf8_lossy(&bout.stderr);
    assert!(!bout.status.success(), "expected undeclared fails error");
    assert!(berr.contains("undeclared error") && berr.contains("IoErr"), "stderr: {}", berr);
}

#[test]
fn proof_cache_pdf_and_importers() {
    let dir = std::env::temp_dir().join("shilp_eco_io");
    let _ = fs::create_dir_all(&dir);

    let proof_out = shilp_bin(&["check", "examples/house.slp", "--proof"]);
    let ptxt = String::from_utf8_lossy(&proof_out.stdout);
    assert!(proof_out.status.success(), "stderr: {}", String::from_utf8_lossy(&proof_out.stderr));
    assert!(ptxt.contains("\"sha256\"") && ptxt.contains("\"rules_ok\": true"), "proof: {}", ptxt);

    let pdf_path = dir.join("sheet.pdf");
    let build_out = shilp_bin(&["build", "examples/house.slp", "--pdf", pdf_path.to_str().unwrap()]);
    assert!(build_out.status.success(), "stderr: {}", String::from_utf8_lossy(&build_out.stderr));
    let pdf_bytes = fs::read(&pdf_path).expect("read pdf");
    assert!(pdf_bytes.starts_with(b"%PDF-1.4"), "invalid PDF header");

    let dxf_in = dir.join("sample.dxf");
    fs::write(&dxf_in, "0\nLINE\n10\n0\n20\n0\n11\n5\n21\n0\n0\nENDSEC\n").unwrap();
    let dxf_out = dir.join("from_dxf.slp");
    let imp_d = shilp_bin(&["import-dxf", dxf_in.to_str().unwrap(), "-o", dxf_out.to_str().unwrap()]);
    assert!(imp_d.status.success());
    assert!(fs::read_to_string(&dxf_out).unwrap().contains("wall DxfW1"));

    let ifc_in = dir.join("sample.ifc");
    fs::write(&ifc_in, "#1=IFCWALL('g',$,'W1',$,$,$,$,$,$);\n").unwrap();
    let ifc_out = dir.join("from_ifc.slp");
    let imp_i = shilp_bin(&["import-ifc", ifc_in.to_str().unwrap(), "-o", ifc_out.to_str().unwrap()]);
    assert!(imp_i.status.success());
    assert!(fs::read_to_string(&ifc_out).unwrap().contains("wall W1"));
}

#[test]
fn csg_curved_opening_and_solver_autopack() {
    let w = WallSegment {
        id: "CurveW".into(),
        x1: 0.0,
        y1: 0.0,
        x2: 6.0,
        y2: 0.0,
        thickness_m: 0.23,
        bulge: 1.0,
        height_m: 3.0,
        is_exterior: true,
        material: "Brick".into(),
        role: "LoadBearing".into(),
    };
    let solids = subtract_openings(
        &w,
        "Ground",
        0.0,
        &[WallOpening { id: "Win1".into(), offset_m: 2.0, width_m: 1.5, sill_m: 0.9, height_m: 1.2 }],
    );
    assert!(solids.len() >= 4, "expected split + sill + head + tail solids, got {}", solids.len());

    let packed = auto_pack_rooms(
        &[("Hall".into(), 5.0, 4.0), ("Kitchen".into(), 3.0, 4.0), ("Bath".into(), 2.0, 2.0)],
        10.0,
        10.0,
    )
    .expect("auto pack");
    let errs = check_inequalities(&[("Hall".into(), Some(15.0), Some(2.0))], &packed);
    assert!(errs.is_empty(), "unexpected inequality errors: {:?}", errs);
}
