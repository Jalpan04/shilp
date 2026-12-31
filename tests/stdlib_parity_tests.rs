use std::fs;
use std::process::Command;

#[test]
fn stdlib_parity_path_fs_json_str_units() {
    let dir = "out/_stdlib_parity";
    let _ = fs::create_dir_all(dir);
    let src = "\
let pj = path_join([\"a\", \"b/\", \"./c\"])
let pn = path_normalize(\"a//b/./c/../d/file.tar.gz\")
let pd = path_dirname(pn)
let pb = path_basename(pn)
let pe = path_ext(pn)
print(\"PATH\", pj, pn, pd, pb, pe)

let st = str_trim(\"  hello shilp  \")
print(\"STR\", st, str_starts_with(st, \"hello\"), str_ends_with(st, \"shilp\"), str_contains(st, \"lo\"), str_replace(st, \"shilp\", \"c99\"))

let jp = json_stringify({\"b\": 2, \"a\": [1, 2, 3]})
let jparsed = json_parse(\"{\\\"k\\\":\\\"v\\\"}\")
print(\"JSON\", jp, jparsed[\"k\"])

let m = unit_convert(1000, \"mm\", \"m\")
let ar = unit_area_rect(4000, 3000, \"mm\")
let vo = unit_volume_box(2, 3, 4, \"m\")
print(\"UNITS\", m, ar, vo)

let fp = \"out/_stdlib_parity/sub/hello.txt\"
fs_write_text(fp, \"alpha\")
print(\"FS\", fs_exists(fp), fs_read_text(fp), len(fs_list_dir(\"out/_stdlib_parity/sub\")))
";
    let slp_path = format!("{dir}/parity.slp");
    let c_path = format!("{dir}/parity.c");
    let exe_path = format!("{dir}/parity.exe");
    fs::write(&slp_path, src).unwrap();

    let vm_out = Command::new("target/debug/shilp.exe")
        .args(["run", &slp_path])
        .output()
        .expect("run shilp.exe");
    assert!(vm_out.status.success(), "vm err: {}", String::from_utf8_lossy(&vm_out.stderr));

    let gen = Command::new("out/shilp1.exe")
        .args([&slp_path, &c_path])
        .output()
        .expect("run shilp1.exe");
    assert!(gen.status.success(), "shilp1 err: {}", String::from_utf8_lossy(&gen.stdout));

    let cc = Command::new("cl")
        .args(["/nologo", "/O2", "/I", "runtime", &c_path, &format!("/Fe:{exe_path}")])
        .output()
        .expect("run cl");
    assert!(cc.status.success(), "cl err: {}", String::from_utf8_lossy(&cc.stdout));

    let c_out = Command::new(&exe_path).output().expect("run c exe");
    assert!(c_out.status.success(), "c err: {}", String::from_utf8_lossy(&c_out.stderr));

    let vm_s = String::from_utf8_lossy(&vm_out.stdout).replace("\r\n", "\n");
    let c_s = String::from_utf8_lossy(&c_out.stdout).replace("\r\n", "\n");
    assert_eq!(vm_s, c_s, "--- VM ---\n{vm_s}\n--- C99 ---\n{c_s}");
    let _ = fs::remove_dir_all(dir);
}
