use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

fn shilp_bin(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_shilp"))
        .args(args)
        .output()
        .expect("run shilp")
}

#[test]
fn lsp_reports_exact_diag_line_and_hover_type() {
    let bad_src = "let a = 1\nlet b = 2\nlet c = \"hi\" + 5\n";
    let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#;
    let open = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": "file:///bad.slp", "languageId": "shilp", "version": 1, "text": bad_src } }
    })
    .to_string();
    let ok_src = "let count = 42\nlet msg = count + 1\n";
    let open_ok = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": { "textDocument": { "uri": "file:///ok.slp", "languageId": "shilp", "version": 1, "text": ok_src } }
    })
    .to_string();
    let hover = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/hover",
        "params": { "textDocument": { "uri": "file:///ok.slp" }, "position": { "line": 1, "character": 11 } }
    })
    .to_string();
    let shut = r#"{"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}"#;
    let exit = r#"{"jsonrpc":"2.0","method":"exit","params":null}"#;

    let mut payload = String::new();
    for m in [init, &open, &open_ok, &hover, shut, exit] {
        payload.push_str(&format!("Content-Length: {}\r\n\r\n{}", m.len(), m));
    }
    let mut child = Command::new(env!("CARGO_BIN_EXE_shilp"))
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn lsp");
    child.stdin.as_mut().unwrap().write_all(payload.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    // F-04: diagnostic for line 3 (0-indexed line 2), NOT line 0!
    assert!(stdout.contains("\"line\":2"), "expected diag on line 2, got: {}", stdout);
    // F-03: hover on `count` returns `Num`
    assert!(stdout.contains("`Num`"), "expected hover `Num`, got: {}", stdout);
}

#[test]
fn typecheck_soundness_fixes() {
    let dir = std::env::temp_dir().join("shilp_audit_tc");
    let _ = fs::create_dir_all(&dir);

    // F-06: caught call inside try/catch must NOT violate fails {}
    let f6 = dir.join("f6_caught.slp");
    fs::write(
        &f6,
        "fn boom():\n    throw(\"IoErr: nope\")\nfn caller() fails {}:\n    try:\n        boom()\n    catch e:\n        return\ncaller()\nprint(\"F06_OK\")\n",
    )
    .unwrap();
    let o6 = shilp_bin(&["run", f6.to_str().unwrap()]);
    assert!(o6.status.success(), "F-06 failed: {}", String::from_utf8_lossy(&o6.stderr));

    // F-07: impl method effect must be caught by needs {}
    let f7 = dir.join("f7_method_eff.slp");
    fs::write(
        &f7,
        "struct Reader(p)\nimpl Reader:\n    fn load(self):\n        return read_file(self.p)\nfn pure() needs {}:\n    let r = Reader(\"x\")\n    r.load()\n",
    )
    .unwrap();
    let o7 = shilp_bin(&["run", f7.to_str().unwrap()]);
    assert!(!o7.status.success(), "F-07 should reject undeclared Fs effect in method");
    assert!(String::from_utf8_lossy(&o7.stderr).contains("Fs"));

    // F-08: branch-safe freed_ptrs must allow mutually exclusive branch use, reject loop double-free
    let f8_ok = dir.join("f8_branch_ok.slp");
    fs::write(
        &f8_ok,
        "let p = ptr_alloc(8)\nlet flag = true\nif flag:\n    ptr_free(p)\nelse:\n    let v = ptr_read_u8(p, 0)\nprint(\"F08_OK\")\n",
    )
    .unwrap();
    let o8_ok = shilp_bin(&["run", f8_ok.to_str().unwrap()]);
    assert!(o8_ok.status.success(), "F-08 branch failed: {}", String::from_utf8_lossy(&o8_ok.stderr));

    let f8_loop = dir.join("f8_loop_bad.slp");
    fs::write(
        &f8_loop,
        "let p = ptr_alloc(8)\nlet i = 0\nwhile i < 2:\n    ptr_free(p)\n    i = i + 1\n",
    )
    .unwrap();
    let o8_loop = shilp_bin(&["run", f8_loop.to_str().unwrap()]);
    assert!(!o8_loop.status.success(), "F-08 should reject loop double-free");

    // F-15: Any from heterogeneous map rejected in `-`
    let f15 = dir.join("f15_any.slp");
    fs::write(&f15, "let m = {\"a\": 1, \"b\": \"x\"}\nlet n = m[\"b\"] - 5\n").unwrap();
    let o15 = shilp_bin(&["run", f15.to_str().unwrap()]);
    assert!(!o15.status.success(), "F-15 should reject Any in '-'");

    // F-16: Out-of-bounds IndexAssign errors
    let f16 = dir.join("f16_oob.slp");
    fs::write(&f16, "let xs = [1, 2]\nxs[5] = 9\n").unwrap();
    let o16 = shilp_bin(&["run", f16.to_str().unwrap()]);
    assert!(!o16.status.success(), "F-16 should reject OOB IndexAssign");
    assert!(String::from_utf8_lossy(&o16.stderr).contains("out of bounds"));
}

#[test]
fn cli_mode_ifc_voids_multipage_pdf_and_dxf_poly() {
    let dir = std::env::temp_dir().join("shilp_audit_bim");
    let _ = fs::create_dir_all(&dir);

    // F-12: script containing "building " inside string literal still classified as script
    let sc = dir.join("f12_script.slp");
    fs::write(&sc, "let s = \"building height\"\nlet x = 1 + 2\n").unwrap();
    let o12 = shilp_bin(&["check", sc.to_str().unwrap(), "--no-cache"]);
    assert!(o12.status.success(), "F-12 failed: {}", String::from_utf8_lossy(&o12.stderr));

    // F-11 & F-18: build house.slp (2 levels) -> check IFCRELVOIDSELEMENT and PDF /Count 2
    let pdf_path = dir.join("house_multi.pdf");
    let ob = shilp_bin(&["build", "examples/house.slp", "--pdf", pdf_path.to_str().unwrap()]);
    assert!(ob.status.success(), "build failed: {}", String::from_utf8_lossy(&ob.stderr));
    let ifc = fs::read_to_string("out/model.ifc").expect("read model.ifc");
    if ifc.contains("IFCOPENINGELEMENT") {
        assert!(ifc.contains("IFCRELVOIDSELEMENT"), "missing IFCRELVOIDSELEMENT in model.ifc");
    }
    let pdf_txt = String::from_utf8_lossy(&fs::read(&pdf_path).unwrap()).to_string();
    assert!(pdf_txt.contains("/Count 2"), "expected 2-page PDF for 2-level house.slp");

    // F-18: import_dxf LWPOLYLINE support
    let dxf = dir.join("poly.dxf");
    fs::write(
        &dxf,
        "0\nLWPOLYLINE\n70\n1\n10\n0\n20\n0\n10\n4\n20\n0\n10\n4\n20\n3\n0\nENDSEC\n",
    )
    .unwrap();
    let dxf_out = dir.join("poly.slp");
    let oi = shilp_bin(&["import-dxf", dxf.to_str().unwrap(), "-o", dxf_out.to_str().unwrap()]);
    assert!(oi.status.success());
    let imported = fs::read_to_string(&dxf_out).unwrap();
    assert!(imported.contains("wall DxfW3"), "expected 3 closed polyline walls, got:\n{}", imported);
}
