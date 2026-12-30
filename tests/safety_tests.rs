use std::fs;
use std::process::Command;

fn shilp_run(name: &str, code: &str) -> std::process::Output {
    let dir = std::env::temp_dir().join("shilp_safety_tests");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(name);
    fs::write(&path, code).expect("write temp script");
    let bin = env!("CARGO_BIN_EXE_shilp");
    Command::new(bin).args(["run", path.to_str().unwrap()]).output().expect("run shilp")
}

#[test]
fn contracts_and_derive_work() {
    let ok_code = r#"
@derive(Show, Eq, Json)
struct Pt(x, y)

fn positive_double(n: Num) -> Num
    needs {}
    requires { n > 0 }
    ensures { result > n }:
    return n * 2

let a = Pt(3, 4)
let b = Pt(3, 4)
print("SHOW:", a.show())
print("EQ:", a.eq(b))
print("JSON:", a.to_json())
print("DBL:", positive_double(5))
"#;
    let out = shilp_run("ok_contracts_derive.slp", ok_code);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {}", stderr);
    assert!(stdout.contains("Pt { x: 3, y: 4 }"), "stdout: {}", stdout);
    assert!(stdout.contains("EQ: true"), "stdout: {}", stdout);
    assert!(stdout.contains("DBL: 10"), "stdout: {}", stdout);

    let bad_req = shilp_run(
        "bad_requires.slp",
        "fn pos(n: Num) -> Num requires { n > 0 }:\n    return n\nlet x = pos(-1)\n",
    );
    assert!(!bad_req.status.success(), "expected requires contract failure");
    assert!(String::from_utf8_lossy(&bad_req.stderr).contains("requires"));
}

#[test]
fn rejects_undeclared_transitive_effect() {
    let code = r#"
fn helper():
    let _ = read_file("nonexistent.txt")

fn pure_entry() needs {}:
    helper()
"#;
    let out = shilp_run("bad_effect.slp", code);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "expected undeclared effect error");
    assert!(stderr.contains("undeclared effect") && stderr.contains("Fs"), "stderr: {}", stderr);
}

#[test]
fn rejects_use_after_free_and_double_free() {
    let uaf = shilp_run(
        "bad_uaf.slp",
        "let p = ptr_alloc(8)\nptr_free(p)\nlet x = ptr_read_u8(p, 0)\n",
    );
    let uaf_err = String::from_utf8_lossy(&uaf.stderr);
    assert!(!uaf.status.success(), "expected use-after-free error");
    assert!(uaf_err.contains("Use after ptr_free"), "stderr: {}", uaf_err);

    let df = shilp_run(
        "bad_df.slp",
        "let p = ptr_alloc(8)\nptr_free(p)\nptr_free(p)\n",
    );
    let df_err = String::from_utf8_lossy(&df.stderr);
    assert!(!df.status.success(), "expected double-free error");
    assert!(df_err.contains("Double free"), "stderr: {}", df_err);
}
