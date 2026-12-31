use shilp::fmt::format_source;
use shilp::lsp::analyze_with_aliases;
use std::fs;

#[test]
fn formatter_is_idempotent_and_preserves_constructs() {
    let messy = "\n\nuse \"a.slp\" as a   \n\n\nenum Shape:   \n\tCircle(r: Num)\n\tEmpty\n\nfn area(s):   \n    match s:\n        Circle(r)=>return r * r   \n        Empty   =>   return 0\n\n\n\n";
    let f1 = format_source(messy);
    let f2 = format_source(&f1);
    assert_eq!(f1, f2, "formatter is not idempotent");
    assert!(f1.contains("Circle(r) => return r * r"));
    assert!(f1.contains("Empty => return 0"));
    assert!(f1.contains("    Circle(r: Num)"));
    assert!(!f1.contains("\n\n\n"));
}

#[test]
fn lsp_resolves_use_as_aliases_and_reports_missing_imports() {
    let dir = std::path::PathBuf::from("out/_lsp_alias_test");
    let _ = fs::create_dir_all(&dir);
    let mod_path = dir.join("helper.slp");
    fs::write(&mod_path, "enum Kind:\n    Hall\n\nfn calc(x):\n    return x\n").unwrap();

    let src = "use \"helper.slp\" as h\nuse \"missing_mod.slp\" as m\nlet k = h.Hall\n";
    let doc_uri = format!("file:///{}/main.slp", dir.to_string_lossy().replace('\\', "/"));
    let (diags, _, aliases) = analyze_with_aliases(&doc_uri, src);

    assert!(aliases.contains_key("h.calc"), "missing h.calc in {:?}", aliases.keys().collect::<Vec<_>>());
    assert!(aliases.contains_key("h.Hall"), "missing h.Hall in {:?}", aliases.keys().collect::<Vec<_>>());
    assert!(
        diags.iter().any(|d| d["message"].as_str().unwrap_or("").contains("Missing imported module")),
        "expected missing import diagnostic, got {diags:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}
