use std::fs;
use std::process::Command;

fn shilp_run(name: &str, code: &str) -> std::process::Output {
    let dir = std::env::temp_dir().join("shilp_sys_tests");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(name);
    fs::write(&path, code).expect("write temp script");
    let bin = env!("CARGO_BIN_EXE_shilp");
    Command::new(bin).args(["run", path.to_str().unwrap()]).output().expect("run shilp")
}

#[test]
fn sqlite_crypto_and_threads() {
    let code = r#"
let db = sql_open(":memory:")
sql_exec(db, "CREATE TABLE rooms(name TEXT, area REAL)")
sql_exec(db, "INSERT INTO rooms VALUES ('Hall', 42.5)")
let rows = sql_query(db, "SELECT name, area FROM rooms")
print("ROWS:", rows)
let h = sha256("shilp")
print("HASHLEN:", len(h))
let ch = chan()
let t = spawn(fn() => chan_send(ch, 99))
let got = chan_recv(ch)
let _ = join(t)
print("CONC:", got)
"#;
    let out = shilp_run("sys_core.slp", code);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {}", stderr);
    assert!(stdout.contains("HASHLEN: 64"), "stdout: {}", stdout);
    assert!(stdout.contains("CONC: 99"), "stdout: {}", stdout);
}

#[test]
fn raw_ptr_and_arch_builder() {
    let out_dir = std::env::temp_dir().join("shilp_sys_arch_out");
    let _ = fs::remove_dir_all(&out_dir);
    let out_str = out_dir.to_string_lossy().replace('\\', "/");
    let code = format!(
        r#"
let p = ptr_alloc(16)
ptr_write_u8(p, 0, 77)
let v = ptr_read_u8(p, 0)
ptr_free(p)
print("PTR:", v)
let b = arch_new("TestVilla", 20, 20)
arch_room(b, "Hall", 0, 0, 6, 5, "Living")
arch_door(b, "Hall", "North")
arch_window(b, "Hall", "West")
arch_build(b, "{}")
print("ARCH_OK")
"#,
        out_str
    );
    let out = shilp_run("sys_ptr_arch.slp", &code);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {}", stderr);
    assert!(stdout.contains("PTR: 77"), "stdout: {}", stdout);
    assert!(stdout.contains("ARCH_OK"), "stdout: {}", stdout);
    assert!(out_dir.join("plan.svg").exists(), "plan.svg missing");
}

#[test]
fn gpu_buffer_roundtrip_smoke() {
    let code = r#"
let hlsl = "RWStructuredBuffer<float> buf : register(u0); [numthreads(4,1,1)] void main(uint3 id : SV_DispatchThreadID) { buf[id.x] = buf[id.x] * 2.0; }"
let sh = gpu_compile(hlsl, "main")
let buf = gpu_buffer([1, 2, 3, 4])
gpu_dispatch(sh, [buf], 1, 1, 1)
let out = gpu_read(buf)
print("GPU:", out)
"#;
    let out = shilp_run("sys_gpu.slp", code);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Allow headless CI environments without a D3D11 hardware adapter to skip cleanly.
    if stderr.contains("D3D11CreateDevice failed") {
        eprintln!("Skipping GPU assertion (no hardware D3D11 adapter): {}", stderr);
        return;
    }
    assert!(out.status.success(), "stderr: {}", stderr);
    assert!(stdout.contains("2") && stdout.contains("8"), "stdout: {}", stdout);
}
