use std::fs;
use std::process::Command;

fn run_rust_vs_c99(name: &str, src: &str) {
    let dir = "out/_diff_tests";
    let _ = fs::create_dir_all(dir);
    let slp_path = format!("{dir}/{name}.slp");
    let c_path = format!("{dir}/{name}.c");
    let exe_path = format!("{dir}/{name}.exe");
    fs::write(&slp_path, src).expect("write diff slp");

    let vm_out = Command::new("target/debug/shilp.exe")
        .args(["run", &slp_path])
        .output()
        .expect("run shilp.exe");
    let gen = Command::new("out/shilp1.exe")
        .args([&slp_path, &c_path])
        .output()
        .expect("run shilp1.exe");
    assert!(gen.status.success(), "shilp1 failed on {name}:\n{}", String::from_utf8_lossy(&gen.stdout));
    let cc = Command::new("cl")
        .args(["/nologo", "/O2", "/I", "runtime", &c_path, &format!("/Fe:{exe_path}")])
        .output()
        .expect("run cl");
    assert!(cc.status.success(), "cl failed on {name}:\n{}", String::from_utf8_lossy(&cc.stdout));
    let c_out = Command::new(&exe_path).output().expect("run c exe");

    assert_eq!(
        vm_out.status.code(),
        c_out.status.code(),
        "exit code mismatch on {name}: vm={:?} c={:?}",
        vm_out.status.code(),
        c_out.status.code()
    );
    let vm_s = String::from_utf8_lossy(&vm_out.stdout).replace("\r\n", "\n");
    let c_s = String::from_utf8_lossy(&c_out.stdout).replace("\r\n", "\n");
    assert_eq!(vm_s, c_s, "stdout mismatch on {name}\n--- VM ---\n{vm_s}\n--- C99 ---\n{c_s}");
}

#[test]
fn diff_parity_handwritten_core() {
    let src = "\
enum Shape:
    Circ(r: Num)
    Box2(w: Num, h: Num)
    NilS

fn calc(s):
    match s:
        Circ(r) => return r * r
        Box2(w, h) => return w * h
        NilS => return 0

fn fact(n):
    if n <= 1:
        return 1
    return n * fact(n - 1)

let acc = 0
for i in [1, 2, 3, 4, 5]:
    if i == 3:
        continue
    acc = acc + i

let k = 2
let addk = fn(x) => x + k
let ys = map([1, 2, 3], fn(x) => x * k)
let tot = reduce(ys, 0, fn(a, b) => a + b)
print(fact(5), acc, calc(Circ(3)), calc(Box2(4, 5)), calc(NilS), addk(10), tot)
";
    run_rust_vs_c99("core", src);
}

#[test]
fn diff_parity_seeded_fuzzer() {
    // Deterministic LCG generating 1,000 seeded arithmetic/branch/loop/closure cases across 10 batches
    let mut seed: u64 = 0x51a7_beef_1234_5678;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as i64
    };
    for batch in 0..10 {
        // Build self-contained batch using direct expressions for 100 distinct cases
        let mut bsrc = String::from("fn step_case(a, b, c, mode):\n    let acc = 0\n    if mode == 0:\n        acc = a + b * c\n    else:\n        acc = a * c - b\n    let k = c\n    let f = fn(x) => x + k\n    return f(acc)\n\nlet _sum = 0\n");
        for case_idx in 0..100 {
            let a = (next().abs() % 20) + 1;
            let b = (next().abs() % 20) + 1;
            let c = (next().abs() % 10) + 1;
            let mode = next().abs() % 2;
            bsrc.push_str(&format!(
                "_sum = _sum + step_case({a}, {b}, {c}, {mode})\n"
            ));
            if case_idx % 25 == 24 {
                bsrc.push_str("print(_sum)\n");
            }
        }
        bsrc.push_str("print(\"BATCH_DONE\", _sum)\n");
        run_rust_vs_c99(&format!("fuzz_batch_{batch}"), &bsrc);
    }
}
