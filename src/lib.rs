#![allow(dead_code)]
pub mod ast;
pub mod cache;
pub mod csg;
pub mod eval;
pub mod fmt;
pub mod export_dxf;
pub mod export_ifc;
pub mod export_pdf;
pub mod geom3d;
pub mod gui_gpu;
pub mod importers;
pub mod lexer;
pub mod lsp;
pub mod parser;
pub mod pkg;
pub mod proof;
pub mod rules;
pub mod solver;
pub mod stdlib;
pub mod svg;
pub mod typecheck;
pub mod vm;
pub mod vm_ast;

/// Compiles a Shilp architectural `.slp` source string completely in memory
/// (designed for browser WebAssembly embedding in `viewer.html`).
pub fn check_slp_source(src: &str) -> Result<String, String> {
    let tokens = lexer::lex(src).map_err(|(m, sp)| format!("Lex error at {:?}: {}", sp, m))?;
    let mut p = parser::Parser::new(tokens, "<wasm>", src);
    let ast = p.parse_program().map_err(|_| "Syntax error".to_string())?;
    let building = eval::evaluate(ast, "<wasm>", src).map_err(|_| "Evaluation error".to_string())?;
    let ok = rules::check_rules("<wasm>", src, &building);
    let solids = geom3d::build_3d_solids(&building);
    Ok(serde_json::json!({
        "building": building.name,
        "levels": building.levels.len(),
        "solids": solids.len(),
        "rules_ok": ok
    })
    .to_string())
}
