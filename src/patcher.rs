use crate::ast::{Arg, Expr, Stmt};
use std::ops::Range;

/// Represents a surgical byte-range edit in the `.slp` source file.
#[derive(Debug, Clone)]
pub struct TextEdit {
    pub span: Range<usize>,
    pub replacement: String,
}

/// Applies non-overlapping byte-range edits in reverse offset order so earlier spans stay valid.
pub fn apply_edits(src: &str, mut edits: Vec<TextEdit>) -> String {
    edits.sort_by(|a, b| b.span.start.cmp(&a.span.start));
    let mut out = src.to_string();
    for edit in edits {
        if edit.span.start <= edit.span.end && edit.span.end <= out.len() {
            out.replace_range(edit.span, &edit.replacement);
        }
    }
    out
}

/// Finds a named Room statement in the AST and generates exact span edits for its arguments,
/// preserving all user comments, whitespace, indentation, and unrelated arguments.
pub fn build_room_edits(
    stmts: &[Stmt],
    src: &str,
    room_name: &str,
    updates: &[(&str, String)],
) -> Option<Vec<TextEdit>> {
    for stmt in stmts {
        match stmt {
            Stmt::Room { name, args, span } if name == room_name => {
                return Some(compute_arg_edits(args, span.clone(), src, updates));
            }
            Stmt::Building { body, .. } | Stmt::Level { body, .. } => {
                if let Some(edits) = build_room_edits(body, src, room_name, updates) {
                    return Some(edits);
                }
            }
            _ => {}
        }
    }
    None
}

fn compute_arg_edits(
    args: &[Arg],
    stmt_span: Range<usize>,
    src: &str,
    updates: &[(&str, String)],
) -> Vec<TextEdit> {
    let mut edits = Vec::new();
    let mut missing = Vec::new();

    for (key, new_val) in updates {
        if let Some(existing) = args.iter().find(|a| a.key.as_deref() == Some(*key)) {
            // Only overwrite if the existing value is a literal (preserve symbolic formulas like `span_w`)
            if matches!(existing.val, Expr::UnitLit { .. } | Expr::NumLit { .. }) {
                edits.push(TextEdit {
                    span: existing.span.clone(),
                    replacement: format!("{} = {}", key, new_val),
                });
            }
        } else {
            missing.push(format!("{} = {}", key, new_val));
        }
    }

    if !missing.is_empty() {
        let slice = &src[stmt_span.clone()];
        if let Some(close_rel) = slice.rfind(')') {
            let insert_pos = stmt_span.start + close_rel;
            let prefix = if args.is_empty() { "" } else { ", " };
            edits.push(TextEdit {
                span: insert_pos..insert_pos,
                replacement: format!("{}{}", prefix, missing.join(", ")),
            });
        }
    }

    edits
}
