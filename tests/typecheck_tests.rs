use std::fs;
use std::process::Command;

fn shilp_run(name: &str, code: &str) -> std::process::Output {
    let dir = std::env::temp_dir().join("shilp_tc_tests");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(name);
    fs::write(&path, code).expect("write temp script");
    let bin = env!("CARGO_BIN_EXE_shilp");
    Command::new(bin).args(["run", path.to_str().unwrap()]).output().expect("run shilp")
}

#[test]
fn rejects_str_plus_num() {
    let out = shilp_run("bad_add.slp", "let x = \"hi\" + 5\nprint(x)\n");
    assert!(!out.status.success(), "expected type error for str + num");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.to_lowercase().contains("type") || stderr.to_lowercase().contains("mismatch") || !stderr.is_empty());
}

#[test]
fn rejects_break_outside_loop() {
    let out = shilp_run("bad_break.slp", "let x = 1\nbreak\n");
    assert!(!out.status.success(), "expected error for break outside loop");
}

#[test]
fn accepts_valid_struct_and_json() {
    let code = r#"
struct Box2D(w, h)

let b = Box2D(3, 4)
let j = json_parse("{\"floors\": 5}")
if j["floors"].as_num() == 5 and b.w == 3:
    print("TC_OK")
"#;
    let out = shilp_run("ok_struct_json.slp", code);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "expected success, stderr: {}", stderr);
    assert!(stdout.contains("TC_OK"), "stdout was: {}", stdout);
}
