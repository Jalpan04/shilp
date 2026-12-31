use std::fs;
use std::process::Command;

#[test]
fn c99_asan_oom_fault_injection_matrix() {
    let dir = "out/_san_tests";
    let _ = fs::create_dir_all(dir);
    let exe = format!("{dir}/oom_asan.exe");
    let cc = Command::new("cl")
        .args(["/nologo", "/fsanitize=address", "/Z7", "/I", "runtime", "tests/oom_fault_test.c", &format!("/Fe:{exe}")])
        .output()
        .expect("invoke cl with ASan");
    assert!(cc.status.success(), "cl ASan failed:\n{}", String::from_utf8_lossy(&cc.stdout));

    for (mode, countdown) in [("1", "2"), ("2", "3"), ("3", "1")] {
        let out = Command::new(&exe).args([mode, countdown]).output().expect("run oom_asan.exe");
        assert_eq!(out.status.code(), Some(1), "expected exit 1 for mode={mode} cd={countdown}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.contains("Out of memory"), "expected OOM message, got:\n{err}");
        assert!(!err.contains("AddressSanitizer"), "ASan error detected:\n{err}");
    }
}

#[test]
fn c99_asan_multithreaded_arena_stress() {
    let dir = "out/_san_tests";
    let _ = fs::create_dir_all(dir);
    let exe = format!("{dir}/mt_asan.exe");
    let cc = Command::new("cl")
        .args(["/nologo", "/fsanitize=address", "/Z7", "/I", "runtime", "tests/arena_mt_stress.c", &format!("/Fe:{exe}")])
        .output()
        .expect("invoke cl with ASan");
    assert!(cc.status.success(), "cl ASan failed:\n{}", String::from_utf8_lossy(&cc.stdout));

    let out = Command::new(&exe).output().expect("run mt_asan.exe");
    assert!(out.status.success(), "mt_asan failed:\n{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("MT_TOTAL 512"), "unexpected stdout:\n{stdout}");
}
