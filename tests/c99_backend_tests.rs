use std::fs;
use std::process::Command;

fn shilp1_exe() -> String {
    let p = "out/shilp1.exe".to_string();
    assert!(
        std::path::Path::new(&p).exists(),
        "out/shilp1.exe missing; build bootstrap first"
    );
    p
}

#[test]
fn c99_runtime_use_enum_loop_and_mkdir() {
    let compiler = shilp1_exe();
    let _ = fs::create_dir_all("out/_c99_tests");
    let c_out = "out/_c99_tests/runtime_and_adt.c";
    let exe_out = "out/_c99_tests/runtime_and_adt.exe";

    let gen = Command::new(&compiler)
        .args(["tests/c99_fixtures/runtime_and_adt.slp", c_out])
        .output()
        .expect("failed to run shilp1.exe");
    assert!(gen.status.success(), "{}", String::from_utf8_lossy(&gen.stdout));

    let cc = Command::new("cl")
        .args(["/nologo", "/O2", "/I", "runtime", c_out, &format!("/Fe:{exe_out}")])
        .output()
        .expect("failed to run cl");
    assert!(cc.status.success(), "{}", String::from_utf8_lossy(&cc.stdout));

    let run = Command::new(exe_out).output().expect("failed to run compiled exe");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let out = String::from_utf8_lossy(&run.stdout);
    for expected in [
        "MOD_SHOW Item { name: beam }",
        "MOD_TAG [col]",
        "MOD_OK ok:7",
        "MOD_IDLE idle",
        "MOD_SHADOW 42",
        "NESTED ok:9",
        "WHILE_OK 3",
        "LOOP_MATCH 3",
        "FOR_GUARD for loop expects a List",
        "LIT_MATCH two",
        "CL5 15",
        "WRITE_NESTED ok",
        "ARENA_GROW 100 40",
    ] {
        assert!(out.contains(expected), "missing '{expected}' in:\n{out}");
    }
    let _ = fs::remove_dir_all("out/_c99_mkdir_test");
}

#[test]
fn c99_rejects_enum_variant_collision() {
    let compiler = shilp1_exe();
    let _ = fs::create_dir_all("out/_c99_tests");
    let res = Command::new(&compiler)
        .args(["tests/c99_fixtures/enum_collision.slp", "out/_c99_tests/collision.c"])
        .output()
        .expect("failed to run shilp1.exe");
    assert!(!res.status.success(), "expected failure on duplicate variant name");
    let out = String::from_utf8_lossy(&res.stdout);
    assert!(out.contains("Enum variant collision"), "unexpected output:\n{out}");
}

#[test]
fn c99_rejects_match_arity_mismatch() {
    let compiler = shilp1_exe();
    let _ = fs::create_dir_all("out/_c99_tests");
    let res = Command::new(&compiler)
        .args(["tests/c99_fixtures/match_arity_err.slp", "out/_c99_tests/arity.c"])
        .output()
        .expect("failed to run shilp1.exe");
    assert!(!res.status.success(), "expected failure on match arity mismatch");
    let out = String::from_utf8_lossy(&res.stdout);
    assert!(out.contains("Match arm arity mismatch"), "unexpected output:\n{out}");
}

#[test]
fn c99_rejects_non_exhaustive_match_with_span() {
    let compiler = shilp1_exe();
    let _ = fs::create_dir_all("out/_c99_tests");
    let res = Command::new(&compiler)
        .args(["tests/c99_fixtures/non_exhaustive_match.slp", "out/_c99_tests/ne.c"])
        .output()
        .expect("failed to run shilp1.exe");
    assert!(!res.status.success(), "expected failure on non-exhaustive match");
    let out = String::from_utf8_lossy(&res.stdout);
    assert!(out.contains("non_exhaustive_match.slp:") && out.contains("Green"), "unexpected output:\n{out}");
}
