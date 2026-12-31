use shilp::{lexer, typecheck, vm};
use std::collections::HashMap;

fn check(src: &str) -> Result<(), typecheck::Diagnostic> {
    let toks = lexer::lex(src).expect("lex failed");
    let stmts = vm::Parser::new(toks).parse_program().expect("parse failed");
    typecheck::check_program_diag(&stmts, "test.slp", src).map(|_| ())
}

fn run_vm(src: &str) -> Result<HashMap<String, shilp::vm_ast::Value>, String> {
    let toks = lexer::lex(src).map_err(|(m, _)| m)?;
    let stmts = vm::Parser::new(toks).parse_program()?;
    let mut env = vm::Env {
        fns: HashMap::new(),
        fn_meta: HashMap::new(),
        structs: HashMap::new(),
        enums: HashMap::new(),
        derives: HashMap::new(),
        methods: HashMap::new(),
        cli_args: vec![],
        src: src.to_string(),
        file: "test.slp".into(),
    };
    let mut flat = Vec::new();
    vm::register_defs(&stmts, &mut env, &mut flat)?;
    typecheck::check_program(&flat, "test.slp", src)?;
    let mut vars = HashMap::new();
    let mut stack = Vec::new();
    vm::exec_block(&flat, &mut vars, &env, &mut stack)?;
    Ok(vars)
}

#[test]
fn payload_enum_and_exhaustive_match() {
    let good = "\
enum Shape:
    Circle(r: Num)
    Rect(w: Num, h: Num)
    Empty

fn area(s: Shape) -> Num:
    match s:
        Circle(r) =>
            return r * r * 3
        Rect(w, h) =>
            return w * h
        Empty => return 0

let a1 = area(Circle(2))
let a2 = area(Rect(3, 4))
let a3 = area(Empty)
";
    let vars = run_vm(good).expect("enum match VM failed");
    assert_eq!(vars["a1"].display(), "12");
    assert_eq!(vars["a2"].display(), "12");
    assert_eq!(vars["a3"].display(), "0");

    let missing_arm = "\
enum Shape:
    Circle(r: Num)
    Empty

fn area(s: Shape) -> Num:
    match s:
        Circle(r) => return r * r
";
    let err = check(missing_arm).expect_err("expected non-exhaustive match error");
    assert_eq!(err.code, "type.non_exhaustive_match", "got {}: {}", err.code, err.message);
}

#[test]
fn generic_struct_per_instantiation_typing() {
    let good = "\
struct Box<T>(val: T)
let b1 = Box(41)
let b2 = Box(\"hi\")
let n = b1.val + 1
let s = b2.val + \"!\"
";
    let vars = run_vm(good).expect("generic struct VM failed");
    assert_eq!(vars["n"].display(), "42");
    assert_eq!(vars["s"].display(), "hi!");

    let bad = "\
struct Box<T>(val: T)
let b1 = Box(41)
let s = b1.val + \"bad\"
";
    let err = check(bad).expect_err("expected type mismatch for Box<Num>.val + Str");
    assert!(err.message.contains("Num") || err.message.contains("Str"), "unexpected error: {}", err.message);
}
