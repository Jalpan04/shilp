use crate::lexer::lex;
use crate::typecheck::check_program;
use crate::vm::{exec_block, register_defs, Env, Flow, Parser};
use crate::vm_ast::{Value, VmStmt};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};

pub fn run_debug(file: &str, cli_args: Vec<String>) -> Result<(), String> {
    let src = fs::read_to_string(file).map_err(|e| format!("Cannot read '{}': {}", file, e))?;
    let tokens = lex(&src).map_err(|(m, sp)| format!("Lex error at {:?}: {}", sp, m))?;
    let mut parser = Parser::new(tokens);
    let stmts = parser.parse_program()?;
    let _ = check_program(&stmts, file, &src)?;

    let mut env = Env {
        fns: HashMap::new(),
        fn_meta: HashMap::new(),
        structs: HashMap::new(),
        enums: HashMap::new(),
        derives: HashMap::new(),
        methods: HashMap::new(),
        cli_args,
        src: src.clone(),
        file: file.to_string(),
    };
    let mut flat: Vec<VmStmt> = Vec::new();
    register_defs(&stmts, &mut env, &mut flat)?;

    let mut vars: HashMap<String, Value> = HashMap::new();
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut breakpoints: HashSet<usize> = HashSet::new();
    let mut step_mode = true;
    let mut ip = 0usize;

    println!("Shilp Debugger — {} ({} top-level statements)", file, flat.len());
    println!("Commands: s (step), c (continue), b <idx>, p <var>, vars, bt, q (quit)");

    while ip < flat.len() {
        if step_mode || breakpoints.contains(&ip) {
            loop {
                print!("[dbg {}:{}] > ", file, ip);
                let _ = io::stdout().flush();
                let mut cmd = String::new();
                if io::stdin().read_line(&mut cmd).unwrap_or(0) == 0 {
                    return Ok(());
                }
                let parts: Vec<&str> = cmd.trim().split_whitespace().collect();
                match parts.first().copied().unwrap_or("s") {
                    "s" | "step" | "n" | "next" => {
                        step_mode = true;
                        break;
                    }
                    "c" | "continue" => {
                        step_mode = false;
                        break;
                    }
                    "b" | "break" => {
                        if let Some(n) = parts.get(1).and_then(|x| x.parse::<usize>().ok()) {
                            breakpoints.insert(n);
                            println!("Breakpoint set at statement {}", n);
                        } else {
                            println!("Usage: b <statement_index>");
                        }
                    }
                    "p" | "print" => {
                        if let Some(name) = parts.get(1) {
                            match vars.get(*name) {
                                Some(v) => println!("{} = {}", name, v.display()),
                                None => println!("Undefined variable '{}'", name),
                            }
                        } else {
                            println!("Usage: p <var>");
                        }
                    }
                    "vars" => {
                        for (k, v) in &vars {
                            println!("  {} = {}", k, v.display());
                        }
                    }
                    "bt" => {
                        for (f, off) in &stack {
                            println!("  at {} (offset {})", f, off);
                        }
                    }
                    "q" | "quit" => return Ok(()),
                    other => println!("Unknown command '{}'", other),
                }
            }
        }

        let stmt = flat[ip].clone();
        match exec_block(&[stmt], &mut vars, &env, &mut stack)? {
            Flow::Return(v) => {
                println!("Returned: {}", v.display());
                break;
            }
            _ => ip += 1,
        }
    }
    println!("Program finished.");
    Ok(())
}
