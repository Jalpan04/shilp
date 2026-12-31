use crate::lexer::{lex, offset_to_line_col};
use crate::typecheck::check_program_diag;
use crate::vm::Parser;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ExportedSym {
    pub name: String,
    pub sig: String,
    pub file: String,
    pub line: u32,
}

fn uri_to_path(uri: &str) -> String {
    let raw = uri.strip_prefix("file:///").or_else(|| uri.strip_prefix("file://")).unwrap_or(uri);
    raw.replace("%20", " ")
}

fn path_to_uri(p: &str) -> String {
    let norm = p.replace('\\', "/");
    if norm.starts_with("file://") { norm } else { format!("file:///{}", norm.trim_start_matches('/')) }
}

fn parse_use_aliases(text: &str) -> Vec<(String, String, u32)> {
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("use \"") {
            if let Some((path, after)) = rest.split_once('"') {
                if let Some(alias) = after.trim().strip_prefix("as ") {
                    let a = alias.trim();
                    if !a.is_empty() {
                        out.push((path.to_string(), a.to_string(), idx as u32));
                    }
                }
            }
        }
    }
    out
}

fn collect_exports(file: &str, visited: &mut HashSet<String>, diags: &mut Vec<Value>, err_line: u32) -> HashMap<String, ExportedSym> {
    let mut syms = HashMap::new();
    let norm = file.replace('\\', "/");
    if !visited.insert(norm.clone()) {
        diags.push(json!({
            "range": { "start": { "line": err_line, "character": 0 }, "end": { "line": err_line, "character": 1 } },
            "severity": 1,
            "source": "shilp-lsp",
            "message": format!("Cyclic import involving '{}'", file)
        }));
        return syms;
    }
    let Ok(src) = fs::read_to_string(file) else {
        diags.push(json!({
            "range": { "start": { "line": err_line, "character": 0 }, "end": { "line": err_line, "character": 1 } },
            "severity": 1,
            "source": "shilp-lsp",
            "message": format!("Missing imported module '{}'", file)
        }));
        return syms;
    };
    let mut in_enum = false;
    for (idx, line) in src.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let is_indented = line.starts_with(' ') || line.starts_with('\t');
        if !is_indented {
            in_enum = false;
        }
        if in_enum && is_indented {
            let vname = t.split('(').next().unwrap_or(t).trim().to_string();
            if !vname.is_empty() {
                syms.insert(vname.clone(), ExportedSym { name: vname, sig: t.to_string(), file: file.to_string(), line: idx as u32 });
            }
            continue;
        }
        for kw in ["fn ", "struct ", "enum ", "trait "] {
            if let Some(rest) = t.strip_prefix(kw) {
                let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("").to_string();
                if !name.is_empty() {
                    syms.insert(name.clone(), ExportedSym { name, sig: t.to_string(), file: file.to_string(), line: idx as u32 });
                }
                if kw == "enum " {
                    in_enum = true;
                }
            }
        }
    }
    let base_dir = Path::new(file).parent().unwrap_or_else(|| Path::new("."));
    for (imp_path, _alias, imp_line) in parse_use_aliases(&src) {
        let resolved = if Path::new(&imp_path).exists() {
            imp_path.clone()
        } else {
            base_dir.join(&imp_path).to_string_lossy().to_string()
        };
        let _ = collect_exports(&resolved, visited, diags, imp_line);
    }
    visited.remove(&norm);
    syms
}

fn word_at(text: &str, off: usize) -> String {
    let bytes = text.as_bytes();
    if bytes.is_empty() { return String::new(); }
    let mut s = off.min(bytes.len());
    while s > 0 {
        let b = bytes[s - 1];
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' { s -= 1; } else { break; }
    }
    let mut e = off.min(bytes.len());
    while e < bytes.len() {
        let b = bytes[e];
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'.' { e += 1; } else { break; }
    }
    String::from_utf8_lossy(&bytes[s..e]).to_string()
}

pub fn analyze_with_aliases(uri: &str, text: &str) -> (Vec<Value>, HashMap<(usize, usize), String>, HashMap<String, ExportedSym>) {
    let (mut diags, hovers) = analyze(uri, text);
    let mut alias_syms: HashMap<String, ExportedSym> = HashMap::new();
    let doc_path = uri_to_path(uri);
    let base_dir = Path::new(&doc_path).parent().unwrap_or_else(|| Path::new("."));

    for (imp_path, alias, line_idx) in parse_use_aliases(text) {
        let resolved = if Path::new(&imp_path).exists() {
            imp_path.clone()
        } else {
            base_dir.join(&imp_path).to_string_lossy().to_string()
        };
        let mut visited = HashSet::new();
        visited.insert(doc_path.replace('\\', "/"));
        let exports = collect_exports(&resolved, &mut visited, &mut diags, line_idx);
        for (sym_name, sym) in exports {
            alias_syms.insert(format!("{alias}.{sym_name}"), sym);
        }
    }
    (diags, hovers, alias_syms)
}

fn send_msg(out: &mut impl Write, val: &Value) -> io::Result<()> {
    let body = serde_json::to_string(val).unwrap_or_default();
    write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
    out.flush()
}

fn read_msg(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.to_ascii_lowercase().strip_prefix("content-length:") {
            content_len = rest.trim().parse::<usize>().unwrap_or(0);
        }
    }
    if content_len == 0 {
        return Ok(None);
    }
    let mut buf = vec![0u8; content_len];
    reader.read_exact(&mut buf)?;
    let v: Value = serde_json::from_slice(&buf).unwrap_or(Value::Null);
    Ok(Some(v))
}

fn parse_line_col_from_err(err: &str) -> (u32, u32) {
    // Matches "file:line:col" or "line:col"
    for part in err.split_whitespace() {
        let segs: Vec<&str> = part.trim_end_matches(&[':', ',', ')'][..]).split(':').collect();
        if segs.len() >= 2 {
            if let (Ok(l), Ok(c)) = (segs[segs.len() - 2].parse::<u32>(), segs[segs.len() - 1].parse::<u32>()) {
                return (l.saturating_sub(1), c.saturating_sub(1));
            }
        }
    }
    (0, 0)
}

fn line_col_to_offset(text: &str, line0: usize, col0: usize) -> usize {
    let mut offset = 0usize;
    for (idx, line) in text.split('\n').enumerate() {
        if idx == line0 {
            return (offset + col0).min(text.len());
        }
        offset += line.len() + 1;
    }
    text.len()
}

fn analyze(uri: &str, text: &str) -> (Vec<Value>, HashMap<(usize, usize), String>) {
    let mut diags = Vec::new();
    let mut hovers = HashMap::new();
    let tokens = match lex(text) {
        Ok(t) => t,
        Err((msg, sp)) => {
            let (l, c) = offset_to_line_col(text, sp.start);
            diags.push(json!({
                "range": {
                    "start": { "line": l.saturating_sub(1), "character": c.saturating_sub(1) },
                    "end": { "line": l.saturating_sub(1), "character": c }
                },
                "severity": 1,
                "source": "shilp-lex",
                "message": msg
            }));
            return (diags, hovers);
        }
    };
    let mut p = Parser::new(tokens);
    let stmts = match p.parse_program() {
        Ok(s) => s,
        Err(msg) => {
            let (l, c) = parse_line_col_from_err(&msg);
            diags.push(json!({
                "range": {
                    "start": { "line": l, "character": c },
                    "end": { "line": l, "character": c + 1 }
                },
                "severity": 1,
                "source": "shilp-parse",
                "message": msg
            }));
            return (diags, hovers);
        }
    };
    match check_program_diag(&stmts, uri, text) {
        Ok(map) => {
            hovers = map;
        }
        Err(diag) => {
            let (sl, sc) = offset_to_line_col(text, diag.span.start);
            let (el, ec) = offset_to_line_col(text, diag.span.end.max(diag.span.start + 1));
            diags.push(json!({
                "range": {
                    "start": { "line": sl.saturating_sub(1), "character": sc.saturating_sub(1) },
                    "end": { "line": el.saturating_sub(1), "character": ec.saturating_sub(1) }
                },
                "severity": 1,
                "source": "shilp-typecheck",
                "code": diag.code,
                "message": diag.message
            }));
        }
    }
    (diags, hovers)
}

pub fn run_lsp() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = io::BufReader::new(stdin.lock());
    let mut writer = io::BufWriter::new(stdout.lock());
    let mut docs: HashMap<String, (String, HashMap<(usize, usize), String>, HashMap<String, ExportedSym>)> = HashMap::new();

    while let Ok(Some(msg)) = read_msg(&mut reader) {
        let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let id = msg.get("id").cloned();

        match method {
            "initialize" => {
                if let Some(id) = id {
                    let _ = send_msg(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "capabilities": {
                                    "textDocumentSync": 1,
                                    "hoverProvider": true,
                                    "definitionProvider": true
                                },
                                "serverInfo": { "name": "shilp-lsp", "version": "0.2.0" }
                            }
                        }),
                    );
                }
            }
            "shutdown" => {
                if let Some(id) = id {
                    let _ = send_msg(&mut writer, &json!({ "jsonrpc": "2.0", "id": id, "result": null }));
                }
            }
            "exit" => break,
            "textDocument/didOpen" => {
                if let Some(td) = msg.pointer("/params/textDocument") {
                    let uri = td.get("uri").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let text = td.get("text").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let (diags, hovers, aliases) = analyze_with_aliases(&uri, &text);
                    docs.insert(uri.clone(), (text, hovers, aliases));
                    let _ = send_msg(
                        &mut writer,
                        &json!({
                            "jsonrpc": "2.0",
                            "method": "textDocument/publishDiagnostics",
                            "params": { "uri": uri, "diagnostics": diags }
                        }),
                    );
                }
            }
            "textDocument/didChange" => {
                let uri = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let text = msg
                    .pointer("/params/contentChanges/0/text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let (diags, hovers, aliases) = analyze_with_aliases(&uri, &text);
                docs.insert(uri.clone(), (text, hovers, aliases));
                let _ = send_msg(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "method": "textDocument/publishDiagnostics",
                        "params": { "uri": uri, "diagnostics": diags }
                    }),
                );
            }
            "textDocument/definition" => {
                if let Some(id) = id {
                    let uri = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()).unwrap_or("");
                    let line0 = msg.pointer("/params/position/line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let col0 = msg.pointer("/params/position/character").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let loc = docs.get(uri).and_then(|(text, _, aliases)| {
                        let off = line_col_to_offset(text, line0, col0);
                        let word = word_at(text, off);
                        aliases.get(&word).map(|sym| {
                            json!({
                                "uri": path_to_uri(&sym.file),
                                "range": {
                                    "start": { "line": sym.line, "character": 0 },
                                    "end": { "line": sym.line, "character": sym.name.len() }
                                }
                            })
                        })
                    });
                    let _ = send_msg(&mut writer, &json!({ "jsonrpc": "2.0", "id": id, "result": loc.unwrap_or(Value::Null) }));
                }
            }
            "textDocument/hover" => {
                if let Some(id) = id {
                    let uri = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()).unwrap_or("");
                    let line0 = msg.pointer("/params/position/line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let col0 = msg.pointer("/params/position/character").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let info = docs.get(uri).and_then(|(text, h, aliases)| {
                        let off = line_col_to_offset(text, line0, col0);
                        let word = word_at(text, off);
                        if let Some(sym) = aliases.get(&word) {
                            return Some(format!("`{}`\n\nDefined in `{}`:{}", sym.sig, sym.file, sym.line + 1));
                        }
                        h.iter()
                            .filter(|((s, e), _)| off >= *s && off <= *e)
                            .min_by_key(|((s, e), _)| e.saturating_sub(*s))
                            .map(|(_, v)| format!("`{}`", v))
                    });
                    let result = match info {
                        Some(md) => json!({ "contents": { "kind": "markdown", "value": md } }),
                        None => Value::Null,
                    };
                    let _ = send_msg(&mut writer, &json!({ "jsonrpc": "2.0", "id": id, "result": result }));
                }
            }
            _ => {
                if let Some(id) = id {
                    let _ = send_msg(&mut writer, &json!({ "jsonrpc": "2.0", "id": id, "result": null }));
                }
            }
        }
    }
}
