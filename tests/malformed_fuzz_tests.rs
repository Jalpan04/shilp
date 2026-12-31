use shilp::{lexer, parser, vm};
use std::fs;
use std::process::Command;

const MALFORMED_INPUTS: &[&str] = &[
    "",
    "   \n\t\n",
    "\"unterminated string",
    "let = 5",
    "let x = ",
    "fn (:",
    "fn f(a, b,): return a",
    "if ((((((1",
    "while:",
    "for in []:\n    print(1)",
    "enum :\n    A",
    "enum E:\n    A(",
    "match x:\n    => 1",
    "match x:\n    A(a, a) => print(a)",
    "struct S(a: , b)",
    "impl :\n    fn m(self): return 1",
    "trait T:\n    fn",
    "@derive(",
    "use",
    "1 + * / % == !=",
    "room A(width = 3m, x = ",
    "building B on:\n    level G:\n        room R(",
    "try:\n    throw(\"x\")",
];

#[test]
fn rust_lexer_and_parsers_survive_malformed_inputs() {
    for (i, src) in MALFORMED_INPUTS.iter().enumerate() {
        let name = format!("fuzz_{i}.slp");
        if let Ok(toks) = lexer::lex(src) {
            let _ = vm::Parser::new(toks.clone()).parse_program();
            let _ = parser::Parser::new(toks, &name, src).parse_program();
        }
    }
}

#[test]
fn shilp1_never_hangs_or_crashes_on_malformed_inputs() {
    let dir = "out/_malformed";
    let _ = fs::create_dir_all(dir);
    for (i, src) in MALFORMED_INPUTS.iter().enumerate() {
        let inp = format!("{dir}/m_{i}.slp");
        let out = format!("{dir}/m_{i}.c");
        fs::write(&inp, src).expect("write malformed fixture");
        let res = Command::new("out/shilp1.exe")
            .args([&inp, &out])
            .output()
            .expect("invoke shilp1.exe");
        // Must exit cleanly (either 0 or explicit error code 1, never crash/signal)
        assert!(
            matches!(res.status.code(), Some(0) | Some(1)),
            "shilp1 crashed on malformed input {i} ({src:?}): status={:?}",
            res.status
        );
    }
}
