use std::fs;
use std::process::Command;

fn run_check(src: &str, tag: &str) -> (bool, String) {
    let bin = env!("CARGO_BIN_EXE_shilp");
    let path = format!("out/_test_{}.slp", tag);
    let _ = fs::create_dir_all("out");
    fs::write(&path, src).expect("write temp slp");
    let out = Command::new(bin).args(["check", &path]).output().expect("run shilp check");
    let _ = fs::remove_file(&path);
    let combined = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    (out.status.success(), combined)
}

#[test]
fn failure_mode_dimensional_safety() {
    // Must reject Length + Area
    let bad = "let x = 4m + 10m2\nsite P(10m, 10m)\nbuilding B on P:\n    level G(height = 3m):\n        room R(width = 3m, depth = 3m)\n";
    let (ok, _) = run_check(bad, "dim_bad");
    assert!(!ok, "Compiler must reject Length + Area");

    // Must accept mixed metric + imperial normalization
    let good = "let w = 3m + 500mm + 1ft\nsite P(14m, 14m)\nbuilding B on P:\n    level G(height = 3m):\n        room R(width = w, depth = 4m)\n";
    let (ok, out) = run_check(good, "dim_good");
    assert!(ok, "Mixed metric+imperial should pass: {}", out);
}

#[test]
fn failure_mode_topological_solver_and_cycles() {
    // Forward reference: Kitchen declared BEFORE Living
    let forward = "site P(16m, 16m)\nbuilding B on P:\n    level G(height = 3m):\n        room Kitchen(width = 3m, depth = 4m, right_of = Living)\n        room Living(width = 4m, depth = 4m)\n";
    let (ok, out) = run_check(forward, "topo_fwd");
    assert!(ok, "Out-of-order room reference should resolve via Kahn solver: {}", out);

    // Cycle: A right_of B, B right_of A -> must fail cleanly
    let cycle = "site P(16m, 16m)\nbuilding B on P:\n    level G(height = 3m):\n        room A(width = 3m, depth = 3m, right_of = B)\n        room B(width = 3m, depth = 3m, right_of = A)\n";
    let (ok, _) = run_check(cycle, "topo_cycle");
    assert!(!ok, "Circular room dependency must be rejected");
}

#[test]
fn failure_mode_code_gating_and_waiver() {
    let base = "site P(14m, 14m)\nbuilding B on P:\n    level G(height = 3m):\n        room BadBed(kind = Bedroom, width = 1.8m, depth = 4m)\nrule min_w(r: room) when r.kind == Bedroom:\n    clause \"NBC 2.4m\"\n    require r.width >= 2.4m\n";
    let (ok, _) = run_check(base, "rule_block");
    assert!(!ok, "Undersized bedroom must block build");

    let waived = format!("{}waive min_w for BadBed, reason = \"APPR-2026-42\"\n", base);
    let (ok, out) = run_check(&waived, "rule_waive");
    assert!(ok, "Explicit waiver should unblock build: {}", out);
}
