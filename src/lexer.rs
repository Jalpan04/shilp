use std::ops::Range;

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Newline, Indent, Dedent,
    Colon, Comma, LParen, RParen, LBracket, RBracket, LBrace, RBrace, Dot, DotDot, Eq, Question, AtSign,
    Plus, Minus, Star, Slash, Percent,
    Ge, Le, Gt, Lt, EqEq, Ne, PipeGt, FatArrow, Arrow,

    // Architectural & BIM Keywords (ArchiCAD Baseline)
    Let, Use,
    Site, Building, Level,
    Grid, Room, Wall, Slab, Void, Roof, Dome, Balcony, Skylight,
    Door, Window, CurtainWall,
    Stair, Ramp, Railing, Column, Beam, PolarArray, RectArray,
    Component, Requires,
    Rule, When, Clause, Require, WarnIf, Waive, For,
    Between, On, Connects, Above, Below, At,
    If, Else, In, Fn, Enum, Match, Test, Assert,
    While, Return, Break, Continue, And, Or, Not, True, False, Repeat, Try, Catch, Struct, Impl, Trait,

    // Literals
    UnitNum(f64, String),
    Number(f64),
    StringLit(String),
    Ident(String),
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Range<usize>,
}

pub fn lex(src: &str) -> Result<Vec<Token>, (String, Range<usize>)> {
    let mut tokens = Vec::new();
    let mut indent_stack: Vec<usize> = vec![0];
    let mut offset = 0;

    for raw_line in src.split_inclusive('\n') {
        let line_start = offset;
        let line_len = raw_line.len();
        offset += line_len;

        let line = raw_line.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let indent = line.len() - line.trim_start().len();
        let current_indent = *indent_stack.last().unwrap();

        if indent > current_indent {
            indent_stack.push(indent);
            tokens.push(Token { kind: TokenKind::Indent, span: line_start..line_start + indent });
        } else if indent < current_indent {
            while let Some(&top) = indent_stack.last() {
                if indent < top {
                    indent_stack.pop();
                    tokens.push(Token { kind: TokenKind::Dedent, span: line_start..line_start + indent });
                } else {
                    break;
                }
            }
            if *indent_stack.last().unwrap() != indent {
                return Err(("Inconsistent indentation level".into(), line_start..line_start + indent));
            }
        }

        let bytes = line.as_bytes();
        let mut i = indent;
        while i < bytes.len() {
            let tok_start = line_start + i;
            let c = bytes[i] as char;

            if c == ' ' || c == '\t' { i += 1; continue; }
            if c == '#' { break; }

            if i + 1 < bytes.len() {
                let kind = match &line[i..i + 2] {
                    ">=" => Some(TokenKind::Ge),
                    "<=" => Some(TokenKind::Le),
                    "==" => Some(TokenKind::EqEq),
                    "!=" => Some(TokenKind::Ne),
                    ".." => Some(TokenKind::DotDot),
                    "|>" => Some(TokenKind::PipeGt),
                    "=>" => Some(TokenKind::FatArrow),
                    "->" => Some(TokenKind::Arrow),
                    _ => None,
                };
                if let Some(k) = kind {
                    tokens.push(Token { kind: k, span: tok_start..tok_start + 2 });
                    i += 2;
                    continue;
                }
            }

            let single = match c {
                ':' => Some(TokenKind::Colon),
                ',' => Some(TokenKind::Comma),
                '(' => Some(TokenKind::LParen),
                ')' => Some(TokenKind::RParen),
                '[' => Some(TokenKind::LBracket),
                ']' => Some(TokenKind::RBracket),
                '.' => Some(TokenKind::Dot),
                '=' => Some(TokenKind::Eq),
                '+' => Some(TokenKind::Plus),
                '-' => Some(TokenKind::Minus),
                '*' => Some(TokenKind::Star),
                '/' => Some(TokenKind::Slash),
                '%' => Some(TokenKind::Percent),
                '{' => Some(TokenKind::LBrace),
                '}' => Some(TokenKind::RBrace),
                '?' => Some(TokenKind::Question),
                '@' => Some(TokenKind::AtSign),
                '>' => Some(TokenKind::Gt),
                '<' => Some(TokenKind::Lt),
                _ => None,
            };
            if let Some(k) = single {
                tokens.push(Token { kind: k, span: tok_start..tok_start + 1 });
                i += 1;
                continue;
            }

            if c == '"' {
                i += 1;
                let mut val = String::new();
                while i < bytes.len() && bytes[i] as char != '"' {
                    if bytes[i] as char == '\\' && i + 1 < bytes.len() {
                        i += 1;
                        match bytes[i] as char {
                            'n' => val.push('\n'),
                            'r' => val.push('\r'),
                            't' => val.push('\t'),
                            '"' => val.push('"'),
                            '\\' => val.push('\\'),
                            other => { val.push('\\'); val.push(other); }
                        }
                    } else {
                        val.push(bytes[i] as char);
                    }
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err(("Unterminated string literal".into(), tok_start..line_start + i));
                }
                i += 1;
                tokens.push(Token { kind: TokenKind::StringLit(val), span: tok_start..line_start + i });
                continue;
            }

            if c.is_ascii_digit() {
                let num_start = i;
                while i < bytes.len() {
                    let ch = bytes[i] as char;
                    if ch.is_ascii_digit() {
                        i += 1;
                    } else if ch == '.' && (i + 1 >= bytes.len() || bytes[i + 1] as char != '.') {
                        i += 1;
                    } else {
                        break;
                    }
                }
                let num: f64 = line[num_start..i].parse().map_err(|_| ("Invalid number".into(), tok_start..line_start + i))?;
                let unit_start = i;
                while i < bytes.len() && (bytes[i] as char).is_ascii_alphanumeric() { i += 1; }
                let unit = &line[unit_start..i];
                if unit.is_empty() {
                    tokens.push(Token { kind: TokenKind::Number(num), span: tok_start..line_start + i });
                } else {
                    tokens.push(Token { kind: TokenKind::UnitNum(num, unit.to_string()), span: tok_start..line_start + i });
                }
                continue;
            }

            if c.is_ascii_alphabetic() || c == '_' {
                let id_start = i;
                while i < bytes.len() && ((bytes[i] as char).is_ascii_alphanumeric() || bytes[i] as char == '_') { i += 1; }
                let word = &line[id_start..i];
                let kind = match word {
                    "let" => TokenKind::Let,
                    "use" => TokenKind::Use,
                    "site" => TokenKind::Site,
                    "building" => TokenKind::Building,
                    "level" => TokenKind::Level,
                    "grid" => TokenKind::Grid,
                    "room" => TokenKind::Room,
                    "wall" => TokenKind::Wall,
                    "slab" => TokenKind::Slab,
                    "void" => TokenKind::Void,
                    "roof" => TokenKind::Roof,
                    "dome" => TokenKind::Dome,
                    "balcony" => TokenKind::Balcony,
                    "skylight" => TokenKind::Skylight,
                    "door" => TokenKind::Door,
                    "window" => TokenKind::Window,
                    "curtain_wall" => TokenKind::CurtainWall,
                    "stair" => TokenKind::Stair,
                    "ramp" => TokenKind::Ramp,
                    "railing" => TokenKind::Railing,
                    "column" => TokenKind::Column,
                    "beam" => TokenKind::Beam,
                    "polar_array" => TokenKind::PolarArray,
                    "rect_array" => TokenKind::RectArray,
                    "component" => TokenKind::Component,
                    "requires" => TokenKind::Requires,
                    "rule" => TokenKind::Rule,
                    "when" => TokenKind::When,
                    "clause" => TokenKind::Clause,
                    "require" => TokenKind::Require,
                    "warn_if" => TokenKind::WarnIf,
                    "waive" => TokenKind::Waive,
                    "for" => TokenKind::For,
                    "if" => TokenKind::If,
                    "else" => TokenKind::Else,
                    "in" => TokenKind::In,
                    "fn" => TokenKind::Fn,
                    "enum" => TokenKind::Enum,
                    "match" => TokenKind::Match,
                    "test" => TokenKind::Test,
                    "assert" => TokenKind::Assert,
                    "while" => TokenKind::While,
                    "return" => TokenKind::Return,
                    "and" => TokenKind::And,
                    "or" => TokenKind::Or,
                    "not" => TokenKind::Not,
                    "true" => TokenKind::True,
                    "false" => TokenKind::False,
                    "repeat" => TokenKind::Repeat,
                    "try" => TokenKind::Try,
                    "catch" => TokenKind::Catch,
                    "struct" => TokenKind::Struct,
                    "impl" => TokenKind::Impl,
                    "trait" => TokenKind::Trait,
                    "break" => TokenKind::Break,
                    "continue" => TokenKind::Continue,
                    "between" => TokenKind::Between,
                    "on" => TokenKind::On,
                    "connects" => TokenKind::Connects,
                    "above" => TokenKind::Above,
                    "below" => TokenKind::Below,
                    "at" => TokenKind::At,
                    _ => TokenKind::Ident(word.to_string()),
                };
                tokens.push(Token { kind, span: tok_start..line_start + i });
                continue;
            }

            return Err((format!("Unexpected character '{}'", c), tok_start..tok_start + 1));
        }

        tokens.push(Token { kind: TokenKind::Newline, span: line_start + line.len()..offset });
    }

    while indent_stack.len() > 1 {
        indent_stack.pop();
        tokens.push(Token { kind: TokenKind::Dedent, span: offset..offset });
    }
    tokens.push(Token { kind: TokenKind::Eof, span: offset..offset });
    Ok(tokens)
}

/// Converts a byte offset in source text to 1-based (line, column).
pub fn offset_to_line_col(src: &str, offset: usize) -> (usize, usize) {
    let clamped = offset.min(src.len());
    let prefix = &src[..clamped];
    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
    let col = prefix.rfind('\n').map(|p| clamped - p).unwrap_or(clamped + 1);
    (line, col)
}
