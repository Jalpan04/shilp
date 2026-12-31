/// Idempotent Shilp source formatter (`fmt(fmt(x)) == fmt(x)`).
pub fn format_source(src: &str) -> String {
    let mut out_lines: Vec<String> = Vec::new();
    let mut prev_blank = true;

    for raw in src.replace("\r\n", "\n").split('\n') {
        let trimmed_end = raw.trim_end();
        if trimmed_end.trim().is_empty() {
            if !prev_blank {
                out_lines.push(String::new());
                prev_blank = true;
            }
            continue;
        }
        prev_blank = false;

        // Normalize leading tabs to 4 spaces
        let mut indent_cols = 0usize;
        let mut body_start = 0usize;
        for (idx, ch) in trimmed_end.char_indices() {
            match ch {
                ' ' => {
                    indent_cols += 1;
                    body_start = idx + 1;
                }
                '\t' => {
                    indent_cols += 4;
                    body_start = idx + 1;
                }
                _ => {
                    body_start = idx;
                    break;
                }
            }
        }
        let body = normalize_line_spacing(&trimmed_end[body_start..]);
        out_lines.push(format!("{}{}", " ".repeat(indent_cols), body));
    }

    while out_lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        out_lines.pop();
    }
    if out_lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", out_lines.join("\n"))
    }
}

fn normalize_line_spacing(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len() + 4);
    let mut in_str = false;
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                i += 1;
                out.push(bytes[i] as char);
            } else if b == b'"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if b == b'#' {
            out.push_str(&line[i..]);
            break;
        }
        if b == b'"' {
            in_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        if b == b'=' && i + 1 < bytes.len() && bytes[i + 1] == b'>' {
            while out.ends_with(' ') {
                out.pop();
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str("=>");
            i += 2;
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            if i < bytes.len() {
                out.push(' ');
            }
            continue;
        }
        if b == b':' && i + 1 < bytes.len() && bytes[i + 1] == b':' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push_str("::");
            i += 2;
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            continue;
        }
        out.push(b as char);
        i += 1;
    }

    // Preserve exact UTF-8 characters when not ASCII-rewritten by checking simple fast path:
    // Re-run only if line was ASCII-safe; for non-ASCII lines return trimmed original to avoid byte slicing corruption.
    if line.is_ascii() {
        out.trim_end().to_string()
    } else {
        line.trim_end().to_string()
    }
}
