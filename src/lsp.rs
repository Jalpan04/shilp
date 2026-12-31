use crate::lexer::{lex, offset_to_line_col};
use crate::typecheck::check_program_diag;
use crate::vm::Parser;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};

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
    let mut docs: HashMap<String, (String, HashMap<(usize, usize), String>)> = HashMap::new();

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
                                    "hoverProvider": true
                                },
                                "serverInfo": { "name": "shilp-lsp", "version": "0.1.0" }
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
                    let (diags, hovers) = analyze(&uri, &text);
                    docs.insert(uri.clone(), (text, hovers));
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
                let (diags, hovers) = analyze(&uri, &text);
                docs.insert(uri.clone(), (text, hovers));
                let _ = send_msg(
                    &mut writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "method": "textDocument/publishDiagnostics",
                        "params": { "uri": uri, "diagnostics": diags }
                    }),
                );
            }
            "textDocument/hover" => {
                if let Some(id) = id {
                    let uri = msg.pointer("/params/textDocument/uri").and_then(|v| v.as_str()).unwrap_or("");
                    let line0 = msg.pointer("/params/position/line").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let col0 = msg.pointer("/params/position/character").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                    let info = docs.get(uri).and_then(|(text, h)| {
                        let off = line_col_to_offset(text, line0, col0);
                        h.iter()
                            .filter(|((s, e), _)| off >= *s && off <= *e)
                            .min_by_key(|((s, e), _)| e.saturating_sub(*s))
                            .map(|(_, v)| v.clone())
                    });
                    let result = match info {
                        Some(ty) => json!({ "contents": { "kind": "markdown", "value": format!("`{}`", ty) } }),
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
