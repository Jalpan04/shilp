use std::process::Command;

#[test]
fn golden_examples_check_and_test() {
    let bin = env!("CARGO_BIN_EXE_shilp");
    for file in ["examples/house.slp", "examples/museum.slp", "examples/polygon.slp"] {
        let out = Command::new(bin).args(["check", file]).output().expect("run shilp check");
        assert!(out.status.success(), "check failed for {}: {}", file, String::from_utf8_lossy(&out.stderr));
    }
    for file in ["examples/control.slp", "examples/museum.slp"] {
        let out = Command::new(bin).args(["test", file]).output().expect("run shilp test");
        assert!(out.status.success(), "test failed for {}: {}", file, String::from_utf8_lossy(&out.stdout));
    }
    let out = Command::new(bin).args(["run", "examples/lang_core.slp"]).output().expect("run lang_core");
    assert!(out.status.success(), "lang_core failed: {}", String::from_utf8_lossy(&out.stderr));
}
