use crate::lexer::{lex, offset_to_line_col, Token, TokenKind};
use crate::vm_ast::{FnMeta, Value, VmExpr, VmStmt};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }
    fn peek(&self) -> &TokenKind {
        self.tokens.get(self.pos).map(|t| &t.kind).unwrap_or(&TokenKind::Eof)
    }
    fn peek_span(&self) -> Range<usize> {
        self.tokens.get(self.pos).map(|t| t.span.clone()).unwrap_or(0..0)
    }
    fn adv(&mut self) -> Token {
        let t = self.tokens.get(self.pos).cloned().unwrap_or(Token { kind: TokenKind::Eof, span: 0..0 });
        if self.pos < self.tokens.len().saturating_sub(1) {
            self.pos += 1;
        }
        t
    }
    fn skip_nl(&mut self) {
        while *self.peek() == TokenKind::Newline {
            self.adv();
        }
    }
    fn expect(&mut self, k: TokenKind, msg: &str) -> Result<Range<usize>, String> {
        if *self.peek() == k {
            Ok(self.adv().span)
        } else {
            Err(format!("{} (got {:?} at {:?})", msg, self.peek(), self.peek_span()))
        }
    }
    fn expect_id(&mut self, msg: &str) -> Result<(String, Range<usize>), String> {
        let t = self.adv();
        match t.kind {
            TokenKind::Ident(s) => Ok((s, t.span)),
            other => Err(format!("{} (got {:?} at {:?})", msg, other, t.span)),
        }
    }
    pub fn parse_program(&mut self) -> Result<Vec<VmStmt>, String> {
        let mut out = Vec::new();
        self.skip_nl();
        while *self.peek() != TokenKind::Eof {
            out.push(self.parse_stmt()?);
            self.skip_nl();
        }
        Ok(out)
    }
    fn parse_block(&mut self) -> Result<Vec<VmStmt>, String> {
        self.expect(TokenKind::Colon, "Expected ':'")?;
        self.expect(TokenKind::Newline, "Expected newline")?;
        self.skip_nl();
        self.expect(TokenKind::Indent, "Expected indent")?;
        let mut body = Vec::new();
        while *self.peek() != TokenKind::Dedent && *self.peek() != TokenKind::Eof {
            body.push(self.parse_stmt()?);
            self.skip_nl();
        }
        if *self.peek() == TokenKind::Dedent {
            self.adv();
        }
        Ok(body)
    }
    fn parse_stmt(&mut self) -> Result<VmStmt, String> {
        let start = self.peek_span().start;
        match self.peek().clone() {
            TokenKind::Use => {
                self.adv();
                let (first, mut end_sp) = self.expect_id("Expected module name after 'use'")?;
                let mut path = vec![first];
                while *self.peek() == TokenKind::Dot {
                    self.adv();
                    let (seg, sp) = self.expect_id("Expected module segment after '.'")?;
                    end_sp = sp;
                    path.push(seg);
                }
                Ok(VmStmt::UseMod(path, start..end_sp.end))
            }
            TokenKind::Let => {
                self.adv();
                let (name, _) = self.expect_id("Expected var name")?;
                let ty = if *self.peek() == TokenKind::Colon {
                    self.adv();
                    Some(self.expect_id("Expected type name")?.0)
                } else {
                    None
                };
                self.expect(TokenKind::Eq, "Expected '='")?;
                let e = self.parse_expr()?;
                let end = e.span().end;
                Ok(VmStmt::Let(name, ty, e, start..end))
            }
            TokenKind::Return => {
                let sp = self.adv().span;
                if matches!(self.peek(), TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof) {
                    Ok(VmStmt::Return(None, sp))
                } else {
                    let e = self.parse_expr()?;
                    let end = e.span().end;
                    Ok(VmStmt::Return(Some(e), sp.start..end))
                }
            }
            TokenKind::Break => Ok(VmStmt::Break(self.adv().span)),
            TokenKind::Continue => Ok(VmStmt::Continue(self.adv().span)),
            TokenKind::If => {
                self.adv();
                let cond = self.parse_expr()?;
                let then_b = self.parse_block()?;
                self.skip_nl();
                let else_b = if *self.peek() == TokenKind::Else {
                    self.adv();
                    if *self.peek() == TokenKind::If {
                        vec![self.parse_stmt()?]
                    } else {
                        self.parse_block()?
                    }
                } else {
                    vec![]
                };
                Ok(VmStmt::If(cond, then_b, else_b, start..self.peek_span().start))
            }
            TokenKind::While => {
                self.adv();
                let cond = self.parse_expr()?;
                let body = self.parse_block()?;
                Ok(VmStmt::While(cond, body, start..self.peek_span().start))
            }
            TokenKind::For => {
                self.adv();
                let (var, _) = self.expect_id("Expected loop var")?;
                self.expect(TokenKind::In, "Expected 'in'")?;
                let iter = self.parse_expr()?;
                let body = self.parse_block()?;
                Ok(VmStmt::For(var, iter, body, start..self.peek_span().start))
            }
            TokenKind::Try => {
                self.adv();
                let try_b = self.parse_block()?;
                self.skip_nl();
                self.expect(TokenKind::Catch, "Expected 'catch' after 'try' block")?;
                let err_var = if matches!(self.peek(), TokenKind::Ident(_)) {
                    self.expect_id("Expected error variable")?.0
                } else {
                    "_err".into()
                };
                let catch_b = self.parse_block()?;
                Ok(VmStmt::TryCatch(try_b, err_var, catch_b, start..self.peek_span().start))
            }
            TokenKind::Trait => {
                self.adv();
                let (tname, _) = self.expect_id("Expected trait name")?;
                let body = self.parse_block()?;
                let mut reqs = Vec::new();
                for s in body {
                    if let VmStmt::FnDef(m, ps, _, _, _, _) = s {
                        reqs.push((m, ps.len()));
                    }
                }
                Ok(VmStmt::TraitDef(tname, reqs, start..self.peek_span().start))
            }
            TokenKind::Impl => {
                self.adv();
                let (first, _) = self.expect_id("Expected struct or trait name after 'impl'")?;
                let (trait_opt, type_name) = if *self.peek() == TokenKind::For {
                    self.adv();
                    let (sname, _) = self.expect_id("Expected struct name after 'for'")?;
                    (Some(first), sname)
                } else {
                    (None, first)
                };
                let stmts = self.parse_block()?;
                let mut methods = Vec::new();
                for s in stmts {
                    if let VmStmt::FnDef(mname, params, ret_ty, _meta, body, _) = s {
                        methods.push((mname, params, ret_ty, body));
                    }
                }
                Ok(VmStmt::ImplBlock(type_name, trait_opt, methods, start..self.peek_span().start))
            }
            TokenKind::AtSign => {
                self.adv();
                let (attr, _) = self.expect_id("Expected attribute name after '@'")?;
                if attr != "derive" {
                    return Err(format!("Unknown attribute '@{}' (expected '@derive')", attr));
                }
                self.expect(TokenKind::LParen, "Expected '(' after '@derive'")?;
                let mut derives = Vec::new();
                while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                    let (d, _) = self.expect_id("Expected derive trait name (Show, Eq, Json)")?;
                    derives.push(d);
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                self.expect(TokenKind::RParen, "Expected ')' after @derive list")?;
                self.skip_nl();
                if *self.peek() != TokenKind::Struct {
                    return Err("Expected 'struct' after @derive(...)".into());
                }
                self.adv();
                let (name, _) = self.expect_id("Expected struct name")?;
                let mut generics = Vec::new();
                if *self.peek() == TokenKind::Lt {
                    self.adv();
                    while *self.peek() != TokenKind::Gt && *self.peek() != TokenKind::Eof {
                        let (g, _) = self.expect_id("Expected generic type parameter")?;
                        generics.push(g);
                        if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                    }
                    self.expect(TokenKind::Gt, "Expected '>' after struct generics")?;
                }
                self.expect(TokenKind::LParen, "Expected '('")?;
                let mut fields = Vec::new();
                while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                    let (fname, _) = self.expect_id("Expected field name")?;
                    let fty = if *self.peek() == TokenKind::Colon {
                        self.adv();
                        Some(self.expect_id("Expected field type")?.0)
                    } else {
                        None
                    };
                    fields.push((fname, fty));
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                let end_sp = self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(VmStmt::StructDef(name, generics, fields, derives, start..end_sp.end))
            }
            TokenKind::Struct => {
                self.adv();
                let (name, _) = self.expect_id("Expected struct name")?;
                let mut generics = Vec::new();
                if *self.peek() == TokenKind::Lt {
                    self.adv();
                    while *self.peek() != TokenKind::Gt && *self.peek() != TokenKind::Eof {
                        let (g, _) = self.expect_id("Expected generic type parameter")?;
                        generics.push(g);
                        if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                    }
                    self.expect(TokenKind::Gt, "Expected '>' after struct generics")?;
                }
                self.expect(TokenKind::LParen, "Expected '('")?;
                let mut fields = Vec::new();
                while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                    let (fname, _) = self.expect_id("Expected field name")?;
                    let fty = if *self.peek() == TokenKind::Colon {
                        self.adv();
                        Some(self.expect_id("Expected field type")?.0)
                    } else {
                        None
                    };
                    fields.push((fname, fty));
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                let end_sp = self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(VmStmt::StructDef(name, generics, fields, vec![], start..end_sp.end))
            }
            TokenKind::Enum => {
                self.adv();
                let (ename, _) = self.expect_id("Expected enum name")?;
                self.expect(TokenKind::Colon, "Expected ':' after enum name")?;
                self.expect(TokenKind::Newline, "Expected newline after ':'")?;
                self.skip_nl();
                self.expect(TokenKind::Indent, "Expected indented enum variants")?;
                let mut variants = Vec::new();
                while *self.peek() != TokenKind::Dedent && *self.peek() != TokenKind::Eof {
                    let (vname, _) = self.expect_id("Expected variant name")?;
                    let mut vfields = Vec::new();
                    if *self.peek() == TokenKind::LParen {
                        self.adv();
                        while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                            let (fnm, _) = self.expect_id("Expected variant field name")?;
                            let fty = if *self.peek() == TokenKind::Colon {
                                self.adv();
                                Some(self.expect_id("Expected variant field type")?.0)
                            } else {
                                None
                            };
                            vfields.push((fnm, fty));
                            if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                        }
                        self.expect(TokenKind::RParen, "Expected ')' after variant fields")?;
                    }
                    variants.push((vname, vfields));
                    self.skip_nl();
                }
                if *self.peek() == TokenKind::Dedent { self.adv(); }
                Ok(VmStmt::EnumDef(ename, variants, start..self.peek_span().start))
            }
            TokenKind::Match => {
                self.adv();
                let scrut = self.parse_expr()?;
                self.expect(TokenKind::Colon, "Expected ':' after match expression")?;
                self.expect(TokenKind::Newline, "Expected newline after ':'")?;
                self.skip_nl();
                self.expect(TokenKind::Indent, "Expected indented match arms")?;
                let mut arms = Vec::new();
                while *self.peek() != TokenKind::Dedent && *self.peek() != TokenKind::Eof {
                    let (pat, _) = self.expect_id("Expected variant name or '_' in match arm")?;
                    let mut binds = Vec::new();
                    if *self.peek() == TokenKind::LParen {
                        self.adv();
                        while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                            let (b, _) = self.expect_id("Expected pattern binding name")?;
                            binds.push(b);
                            if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                        }
                        self.expect(TokenKind::RParen, "Expected ')' after pattern bindings")?;
                    }
                    self.expect(TokenKind::FatArrow, "Expected '=>' in match arm")?;
                    let body = if *self.peek() == TokenKind::Newline {
                        self.adv();
                        self.skip_nl();
                        self.expect(TokenKind::Indent, "Expected indented match arm body")?;
                        let mut b = Vec::new();
                        while *self.peek() != TokenKind::Dedent && *self.peek() != TokenKind::Eof {
                            b.push(self.parse_stmt()?);
                            self.skip_nl();
                        }
                        if *self.peek() == TokenKind::Dedent { self.adv(); }
                        b
                    } else {
                        vec![self.parse_stmt()?]
                    };
                    arms.push((pat, binds, body));
                    self.skip_nl();
                }
                if *self.peek() == TokenKind::Dedent { self.adv(); }
                Ok(VmStmt::Match(scrut, arms, start..self.peek_span().start))
            }
            TokenKind::Ident(ref kw) if kw == "verify" => {
                self.adv();
                let TokenKind::StringLit(vname) = self.peek().clone() else {
                    return Err("Expected verify block name string".into());
                };
                self.adv();
                self.expect(TokenKind::For, "Expected 'for' in verify block")?;
                let (var, _) = self.expect_id("Expected verify variable name")?;
                self.expect(TokenKind::In, "Expected 'in' in verify block")?;
                let start_e = self.parse_expr()?;
                self.expect(TokenKind::DotDot, "Expected '..' in verify range")?;
                let end_e = self.parse_expr()?;
                let step_e = if matches!(self.peek(), TokenKind::Ident(s) if s == "step") {
                    self.adv();
                    Some(self.parse_expr()?)
                } else {
                    None
                };
                let body = self.parse_block()?;
                Ok(VmStmt::Verify(vname, var, start_e, end_e, step_e, body, start..self.peek_span().start))
            }
            TokenKind::Fn => {
                self.adv();
                let (name, _) = self.expect_id("Expected fn name")?;
                let mut generics = Vec::new();
                if *self.peek() == TokenKind::Lt {
                    self.adv();
                    while *self.peek() != TokenKind::Gt && *self.peek() != TokenKind::Eof {
                        let (gp, _) = self.expect_id("Expected generic type parameter")?;
                        generics.push(gp);
                        if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                    }
                    self.expect(TokenKind::Gt, "Expected '>' after generic parameters")?;
                }
                self.expect(TokenKind::LParen, "Expected '('")?;
                let mut params = Vec::new();
                while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                    let (pname, _) = self.expect_id("Expected param")?;
                    let pty = if *self.peek() == TokenKind::Colon {
                        self.adv();
                        Some(self.expect_id("Expected param type")?.0)
                    } else {
                        None
                    };
                    params.push((pname, pty));
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                self.expect(TokenKind::RParen, "Expected ')'")?;
                let ret_ty = if *self.peek() == TokenKind::Arrow {
                    self.adv();
                    Some(self.expect_id("Expected return type")?.0)
                } else {
                    None
                };
                let mut meta = FnMeta { generics, ..Default::default() };
                let mut meta_indented = false;
                loop {
                    while *self.peek() == TokenKind::Newline {
                        let next_k = self.tokens.get(self.pos + 1).map(|t| &t.kind);
                        let is_clause = matches!(next_k, Some(TokenKind::Requires) | Some(TokenKind::Indent))
                            || matches!(next_k, Some(TokenKind::Ident(s)) if s == "ensures" || s == "needs" || s == "fails");
                        if is_clause {
                            self.adv();
                            if *self.peek() == TokenKind::Indent {
                                let after = self.tokens.get(self.pos + 1).map(|t| &t.kind);
                                let after_clause = matches!(after, Some(TokenKind::Requires))
                                    || matches!(after, Some(TokenKind::Ident(s)) if s == "ensures" || s == "needs" || s == "fails");
                                if after_clause {
                                    self.adv();
                                    meta_indented = true;
                                } else {
                                    break;
                                }
                            }
                        } else {
                            break;
                        }
                    }
                    match self.peek().clone() {
                        TokenKind::Requires => {
                            self.adv();
                            if *self.peek() == TokenKind::LBrace {
                                self.adv();
                                while *self.peek() != TokenKind::RBrace && *self.peek() != TokenKind::Eof {
                                    meta.requires.push(self.parse_expr()?);
                                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                                }
                                self.expect(TokenKind::RBrace, "Expected '}' after requires")?;
                            } else {
                                meta.requires.push(self.parse_expr()?);
                            }
                        }
                        TokenKind::Ident(ref kw) if kw == "ensures" => {
                            self.adv();
                            if *self.peek() == TokenKind::LBrace {
                                self.adv();
                                while *self.peek() != TokenKind::RBrace && *self.peek() != TokenKind::Eof {
                                    meta.ensures.push(self.parse_expr()?);
                                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                                }
                                self.expect(TokenKind::RBrace, "Expected '}' after ensures")?;
                            } else {
                                meta.ensures.push(self.parse_expr()?);
                            }
                        }
                        TokenKind::Ident(ref kw) if kw == "needs" => {
                            self.adv();
                            self.expect(TokenKind::LBrace, "Expected '{' after needs")?;
                            let mut effs = Vec::new();
                            while *self.peek() != TokenKind::RBrace && *self.peek() != TokenKind::Eof {
                                let (ef, _) = self.expect_id("Expected effect name (Fs, Net, Sql, Ffi, Gpu)")?;
                                effs.push(ef);
                                if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                            }
                            self.expect(TokenKind::RBrace, "Expected '}' after needs list")?;
                            meta.needs = Some(effs);
                        }
                        TokenKind::Ident(ref kw) if kw == "fails" => {
                            self.adv();
                            self.expect(TokenKind::LBrace, "Expected '{' after fails")?;
                            let mut errs = Vec::new();
                            while *self.peek() != TokenKind::RBrace && *self.peek() != TokenKind::Eof {
                                let (er, _) = self.expect_id("Expected error tag name")?;
                                errs.push(er);
                                if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                            }
                            self.expect(TokenKind::RBrace, "Expected '}' after fails list")?;
                            meta.fails = Some(errs);
                        }
                        _ => break,
                    }
                }
                if *self.peek() == TokenKind::Eq {
                    self.adv();
                    let e = self.parse_expr()?;
                    let end = e.span().end;
                    Ok(VmStmt::FnDef(name, params, ret_ty, meta, vec![VmStmt::Return(Some(e.clone()), e.span())], start..end))
                } else if *self.peek() == TokenKind::Colon {
                    let body = if meta_indented {
                        self.adv();
                        self.skip_nl();
                        if *self.peek() == TokenKind::Indent {
                            self.adv();
                            let mut stmts = Vec::new();
                            while *self.peek() != TokenKind::Dedent && *self.peek() != TokenKind::Eof {
                                stmts.push(self.parse_stmt()?);
                                self.skip_nl();
                            }
                            if *self.peek() == TokenKind::Dedent { self.adv(); }
                            if *self.peek() == TokenKind::Dedent { self.adv(); }
                            stmts
                        } else {
                            let mut stmts = Vec::new();
                            while *self.peek() != TokenKind::Dedent && *self.peek() != TokenKind::Eof {
                                stmts.push(self.parse_stmt()?);
                                self.skip_nl();
                            }
                            if *self.peek() == TokenKind::Dedent { self.adv(); }
                            stmts
                        }
                    } else {
                        self.parse_block()?
                    };
                    Ok(VmStmt::FnDef(name, params, ret_ty, meta, body, start..self.peek_span().start))
                } else {
                    if meta_indented && *self.peek() == TokenKind::Dedent {
                        self.adv();
                    }
                    Ok(VmStmt::FnDef(name, params, ret_ty, meta, vec![], start..self.peek_span().start))
                }
            }
            TokenKind::Ident(name) => {
                let next = self.tokens.get(self.pos + 1).map(|t| &t.kind);
                if next == Some(&TokenKind::Eq) {
                    self.adv();
                    self.adv();
                    let e = self.parse_expr()?;
                    let end = e.span().end;
                    return Ok(VmStmt::Assign(name, e, start..end));
                }
                if next == Some(&TokenKind::LBracket) {
                    let save = self.pos;
                    self.adv();
                    self.adv();
                    let idx = self.parse_expr()?;
                    if *self.peek() == TokenKind::RBracket && self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(&TokenKind::Eq) {
                        self.adv();
                        self.adv();
                        let rhs = self.parse_expr()?;
                        let end = rhs.span().end;
                        return Ok(VmStmt::IndexAssign(name, idx, rhs, start..end));
                    }
                    self.pos = save;
                }
                let e = self.parse_expr()?;
                let sp = e.span();
                Ok(VmStmt::ExprStmt(e, sp))
            }
            _ => {
                let e = self.parse_expr()?;
                let sp = e.span();
                Ok(VmStmt::ExprStmt(e, sp))
            }
        }
    }

    fn parse_expr(&mut self) -> Result<VmExpr, String> { self.parse_pipe() }
    fn parse_pipe(&mut self) -> Result<VmExpr, String> {
        let mut l = self.parse_or()?;
        while *self.peek() == TokenKind::PipeGt {
            self.adv();
            let rhs = self.parse_or()?;
            let sp = l.span().start..rhs.span().end;
            l = match rhs {
                VmExpr::Call(name, mut args, _) => { args.insert(0, l); VmExpr::Call(name, args, sp) }
                VmExpr::Ident(name, _) => VmExpr::Call(name, vec![l], sp),
                _ => return Err("Right side of '|>' must be a function or call".into()),
            };
        }
        Ok(l)
    }
    fn parse_or(&mut self) -> Result<VmExpr, String> {
        let mut l = self.parse_and()?;
        while *self.peek() == TokenKind::Or {
            self.adv();
            let r = self.parse_and()?;
            let sp = l.span().start..r.span().end;
            l = VmExpr::Bin(Box::new(l), "or".into(), Box::new(r), sp);
        }
        Ok(l)
    }
    fn parse_and(&mut self) -> Result<VmExpr, String> {
        let mut l = self.parse_cmp()?;
        while *self.peek() == TokenKind::And {
            self.adv();
            let r = self.parse_cmp()?;
            let sp = l.span().start..r.span().end;
            l = VmExpr::Bin(Box::new(l), "and".into(), Box::new(r), sp);
        }
        Ok(l)
    }
    fn parse_cmp(&mut self) -> Result<VmExpr, String> {
        let mut l = self.parse_add()?;
        loop {
            let op = match self.peek() {
                TokenKind::EqEq => "==", TokenKind::Ne => "!=",
                TokenKind::Lt => "<", TokenKind::Le => "<=",
                TokenKind::Gt => ">", TokenKind::Ge => ">=",
                _ => break,
            };
            self.adv();
            let r = self.parse_add()?;
            let sp = l.span().start..r.span().end;
            l = VmExpr::Bin(Box::new(l), op.into(), Box::new(r), sp);
        }
        Ok(l)
    }
    fn parse_add(&mut self) -> Result<VmExpr, String> {
        let mut l = self.parse_mul()?;
        while matches!(self.peek(), TokenKind::Plus | TokenKind::Minus) {
            let op = if self.adv().kind == TokenKind::Plus { "+" } else { "-" };
            let r = self.parse_mul()?;
            let sp = l.span().start..r.span().end;
            l = VmExpr::Bin(Box::new(l), op.into(), Box::new(r), sp);
        }
        Ok(l)
    }
    fn parse_mul(&mut self) -> Result<VmExpr, String> {
        let mut l = self.parse_unary()?;
        while matches!(self.peek(), TokenKind::Star | TokenKind::Slash | TokenKind::Percent) {
            let op = match self.adv().kind { TokenKind::Star => "*", TokenKind::Slash => "/", _ => "%" };
            let r = self.parse_unary()?;
            let sp = l.span().start..r.span().end;
            l = VmExpr::Bin(Box::new(l), op.into(), Box::new(r), sp);
        }
        Ok(l)
    }
    fn parse_unary(&mut self) -> Result<VmExpr, String> {
        let start = self.peek_span().start;
        match self.peek() {
            TokenKind::Not => { self.adv(); let x = self.parse_unary()?; let sp = start..x.span().end; Ok(VmExpr::UnaryNot(Box::new(x), sp)) }
            TokenKind::Minus => { self.adv(); let x = self.parse_unary()?; let sp = start..x.span().end; Ok(VmExpr::UnaryNeg(Box::new(x), sp)) }
            _ => self.parse_postfix(),
        }
    }
    fn parse_postfix(&mut self) -> Result<VmExpr, String> {
        let mut e = self.parse_primary()?;
        loop {
            if *self.peek() == TokenKind::LBracket {
                self.adv();
                let idx = self.parse_expr()?;
                let end_sp = self.expect(TokenKind::RBracket, "Expected ']'")?;
                let sp = e.span().start..end_sp.end;
                e = VmExpr::Index(Box::new(e), Box::new(idx), sp);
            } else if *self.peek() == TokenKind::Dot {
                self.adv();
                let (field, fsp) = self.expect_id("Expected field name after '.'")?;
                if *self.peek() == TokenKind::LParen {
                    self.adv();
                    let mut args = Vec::new();
                    while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                        args.push(self.parse_expr()?);
                        if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                    }
                    let end_sp = self.expect(TokenKind::RParen, "Expected ')'")?;
                    let sp = e.span().start..end_sp.end;
                    e = VmExpr::MethodCall(Box::new(e), field, args, sp);
                } else {
                    let sp = e.span().start..fsp.end;
                    e = VmExpr::Field(Box::new(e), field, sp);
                }
            } else if *self.peek() == TokenKind::Question {
                let qsp = self.adv().span;
                let sp = e.span().start..qsp.end;
                e = VmExpr::TryProp(Box::new(e), sp);
            } else {
                break;
            }
        }
        Ok(e)
    }
    fn parse_primary(&mut self) -> Result<VmExpr, String> {
        let tok = self.adv();
        let sp = tok.span.clone();
        match tok.kind {
            TokenKind::Fn => {
                self.expect(TokenKind::LParen, "Expected '(' in lambda")?;
                let mut params = Vec::new();
                while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                    params.push(self.expect_id("Expected lambda param")?.0);
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                self.expect(TokenKind::RParen, "Expected ')'")?;
                self.expect(TokenKind::FatArrow, "Expected '=>' in lambda")?;
                let body = self.parse_expr()?;
                let end = body.span().end;
                Ok(VmExpr::Lambda(params, Box::new(body), sp.start..end))
            }
            TokenKind::Number(n) => Ok(VmExpr::Num(n, sp)),
            TokenKind::StringLit(s) => Ok(VmExpr::Str(s, sp)),
            TokenKind::True => Ok(VmExpr::Bool(true, sp)),
            TokenKind::False => Ok(VmExpr::Bool(false, sp)),
            TokenKind::Ident(name) => {
                if *self.peek() == TokenKind::LParen {
                    self.adv();
                    let mut args = Vec::new();
                    while *self.peek() != TokenKind::RParen && *self.peek() != TokenKind::Eof {
                        args.push(self.parse_expr()?);
                        if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                    }
                    let end_sp = self.expect(TokenKind::RParen, "Expected ')'")?;
                    Ok(VmExpr::Call(name, args, sp.start..end_sp.end))
                } else {
                    Ok(VmExpr::Ident(name, sp))
                }
            }
            TokenKind::LBracket => {
                let mut items = Vec::new();
                while *self.peek() != TokenKind::RBracket && *self.peek() != TokenKind::Eof {
                    items.push(self.parse_expr()?);
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                let end_sp = self.expect(TokenKind::RBracket, "Expected ']'")?;
                Ok(VmExpr::List(items, sp.start..end_sp.end))
            }
            TokenKind::LBrace => {
                let mut pairs = Vec::new();
                while *self.peek() != TokenKind::RBrace && *self.peek() != TokenKind::Eof {
                    let k = self.parse_expr()?;
                    self.expect(TokenKind::Colon, "Expected ':' in map")?;
                    let v = self.parse_expr()?;
                    pairs.push((k, v));
                    if *self.peek() == TokenKind::Comma { self.adv(); } else { break; }
                }
                let end_sp = self.expect(TokenKind::RBrace, "Expected '}'")?;
                Ok(VmExpr::MapLit(pairs, sp.start..end_sp.end))
            }
            TokenKind::LParen => {
                let e = self.parse_expr()?;
                self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(e)
            }
            other => Err(format!("Unexpected token {:?} at {:?}", other, sp)),
        }
    }
}

#[derive(Clone)]
pub struct Env {
    pub fns: HashMap<String, (Vec<String>, Vec<VmStmt>)>,
    pub fn_meta: HashMap<String, FnMeta>,
    pub structs: HashMap<String, Vec<String>>,
    pub enums: HashMap<String, (String, usize)>,
    pub derives: HashMap<String, Vec<String>>,
    pub methods: HashMap<(String, String), (Vec<String>, Vec<VmStmt>)>,
    pub cli_args: Vec<String>,
    pub src: String,
    pub file: String,
}

#[derive(Clone)]
pub enum Flow {
    None,
    Return(Value),
    Break,
    Continue,
}

fn json_to_val(j: &serde_json::Value) -> Value { Value::Json(j.clone()) }

fn val_to_json(v: &Value, depth: usize) -> Result<serde_json::Value, String> {
    if depth > 64 {
        return Err("json_stringify: max depth exceeded".into());
    }
    match v {
        Value::Null | Value::Closure(_, _, _) | Value::OptionNone => Ok(serde_json::Value::Null),
        Value::Bool(b) => Ok(serde_json::Value::Bool(*b)),
        Value::Num(n) => {
            if !n.is_finite() {
                return Err("json_stringify: non-finite number".into());
            }
            let norm = if *n == 0.0 { 0.0 } else { *n };
            if (norm - norm.round()).abs() < 1e-9 && norm.abs() < 1e15 {
                Ok(serde_json::json!(norm as i64))
            } else {
                Ok(serde_json::json!(norm))
            }
        }
        Value::Str(s) => Ok(serde_json::Value::String(s.clone())),
        Value::Json(j) => Ok(j.clone()),
        Value::List(l) => {
            let mut arr = Vec::new();
            for item in l.borrow().iter() {
                arr.push(val_to_json(item, depth + 1)?);
            }
            Ok(serde_json::Value::Array(arr))
        }
        Value::Map(m) => {
            let b = m.borrow();
            let mut keys: Vec<&String> = b.keys().collect();
            keys.sort();
            let mut obj = serde_json::Map::new();
            for k in keys {
                obj.insert(k.clone(), val_to_json(&b[k], depth + 1)?);
            }
            Ok(serde_json::Value::Object(obj))
        }
        other => Ok(serde_json::Value::String(other.display())),
    }
}

fn fmt_err(msg: &str, sp: &Range<usize>, env: &Env, stack: &[(String, usize)]) -> String {
    let (line, col) = offset_to_line_col(&env.src, sp.start);
    let mut out = format!("{}:{}:{}: {}", env.file, line, col, msg);
    if !stack.is_empty() {
        out.push_str("\nStack backtrace:");
        for (fname, off) in stack.iter().rev() {
            let (fl, fc) = offset_to_line_col(&env.src, *off);
            out.push_str(&format!("\n  at {} ({}:{}:{})", fname, env.file, fl, fc));
        }
    }
    out
}

pub fn eval_e(
    e: &VmExpr,
    vars: &mut HashMap<String, Value>,
    env: &Env,
    stack: &mut Vec<(String, usize)>,
) -> Result<Value, String> {
    match e {
        VmExpr::Num(n, _) => Ok(Value::Num(*n)),
        VmExpr::Str(s, _) => Ok(Value::Str(s.clone())),
        VmExpr::Bool(b, _) => Ok(Value::Bool(*b)),
        VmExpr::Ident(n, sp) => {
            if let Some(v) = vars.get(n) {
                Ok(v.clone())
            } else if let Some((params, body)) = env.fns.get(n) {
                Ok(Value::Closure(params.clone(), body.clone(), HashMap::new()))
            } else if let Some((ename, 0)) = env.enums.get(n) {
                let mut m = HashMap::new();
                m.insert("_enum".into(), Value::Str(ename.clone()));
                m.insert("_tag".into(), Value::Str(n.clone()));
                m.insert("_fields".into(), Value::List(Rc::new(RefCell::new(vec![]))));
                Ok(Value::Map(Rc::new(RefCell::new(m))))
            } else {
                Err(fmt_err(&format!("Undefined variable '{}'", n), sp, env, stack))
            }
        }
        VmExpr::List(items, _) => {
            let mut v = Vec::new();
            for it in items { v.push(eval_e(it, vars, env, stack)?); }
            Ok(Value::List(Rc::new(RefCell::new(v))))
        }
        VmExpr::MapLit(pairs, _) => {
            let mut m = HashMap::new();
            for (k, v) in pairs { m.insert(eval_e(k, vars, env, stack)?.display(), eval_e(v, vars, env, stack)?); }
            Ok(Value::Map(Rc::new(RefCell::new(m))))
        }
        VmExpr::Lambda(params, body, _) => Ok(Value::Closure(
            params.clone(),
            vec![VmStmt::Return(Some((**body).clone()), body.span())],
            vars.clone(),
        )),
        VmExpr::UnaryNot(x, _) => Ok(Value::Bool(!eval_e(x, vars, env, stack)?.truthy())),
        VmExpr::UnaryNeg(x, sp) => match eval_e(x, vars, env, stack)? {
            Value::Num(n) => Ok(Value::Num(-n)),
            _ => Err(fmt_err("Unary '-' requires Num", sp, env, stack)),
        },
        VmExpr::TryProp(x, sp) => match eval_e(x, vars, env, stack)? {
            Value::ResultOk(v) => Ok(*v),
            Value::ResultErr(err) => Err(fmt_err(&format!("Propagated Err: {}", err.display()), sp, env, stack)),
            other => Err(fmt_err(&format!("'?' expects Result, got {}", other.display()), sp, env, stack)),
        },
        VmExpr::Index(obj, idx, sp) => {
            let o = eval_e(obj, vars, env, stack)?;
            let i = eval_e(idx, vars, env, stack)?;
            match (o, i) {
                (Value::List(l), Value::Num(n)) => {
                    let b = l.borrow();
                    let idx_i = if n < 0.0 { (b.len() as isize + n as isize) as usize } else { n as usize };
                    Ok(b.get(idx_i).cloned().unwrap_or(Value::Null))
                }
                (Value::Str(s), Value::Num(n)) => {
                    let chars: Vec<char> = s.chars().collect();
                    let idx_i = if n < 0.0 { (chars.len() as isize + n as isize) as usize } else { n as usize };
                    Ok(chars.get(idx_i).map(|c| Value::Str(c.to_string())).unwrap_or(Value::Null))
                }
                (Value::Bytes(b), Value::Num(n)) => {
                    let br = b.borrow();
                    let idx_i = if n < 0.0 { (br.len() as isize + n as isize) as usize } else { n as usize };
                    Ok(br.get(idx_i).map(|&x| Value::Num(x as f64)).unwrap_or(Value::Null))
                }
                (Value::Map(m), Value::Str(k)) => Ok(m.borrow().get(&k).cloned().unwrap_or(Value::Null)),
                (Value::Json(j), Value::Str(k)) => Ok(Value::Json(j.get(&k).cloned().unwrap_or(serde_json::Value::Null))),
                (Value::Json(j), Value::Num(n)) => Ok(Value::Json(j.get(n as usize).cloned().unwrap_or(serde_json::Value::Null))),
                _ => Err(fmt_err("Invalid index operation", sp, env, stack)),
            }
        }
        VmExpr::Field(obj, field, sp) => match eval_e(obj, vars, env, stack)? {
            Value::Map(m) => Ok(m.borrow().get(field).cloned().unwrap_or(Value::Null)),
            Value::Json(j) => Ok(Value::Json(j.get(field).cloned().unwrap_or(serde_json::Value::Null))),
            _ => Err(fmt_err(&format!("Cannot access '.{}'", field), sp, env, stack)),
        },
        VmExpr::MethodCall(obj, method, args, sp) => {
            let recv = eval_e(obj, vars, env, stack)?;
            if let Value::Json(ref j) = recv {
                return Ok(match method.as_str() {
                    "as_str" => Value::Str(match j { serde_json::Value::String(s) => s.clone(), other => other.to_string() }),
                    "as_num" => Value::Num(j.as_f64().unwrap_or(0.0)),
                    "as_bool" => Value::Bool(j.as_bool().unwrap_or(false)),
                    _ => Value::Json(j.get(method).cloned().unwrap_or(serde_json::Value::Null)),
                });
            }
            let mut vals = vec![recv.clone()];
            for a in args { vals.push(eval_e(a, vars, env, stack)?); }
            if let Value::Map(ref m) = recv {
                if let Some(t) = m.borrow().get("_type").map(|v| v.display()) {
                    if let Some((params, body)) = env.methods.get(&(t.clone(), method.clone())) {
                        stack.push((format!("{}.{}", t, method), sp.start));
                        let res = invoke_closure(params, body, &HashMap::new(), vals, env, stack);
                        stack.pop();
                        return res;
                    }
                    if let Some(derives) = env.derives.get(&t) {
                        let fields = env.structs.get(&t).cloned().unwrap_or_default();
                        let mb = m.borrow();
                        if method == "show" && derives.iter().any(|d| d == "Show") {
                            let parts: Vec<String> = fields.iter().map(|f| {
                                let v = mb.get(f).map(|x| x.display()).unwrap_or_else(|| "null".into());
                                format!("{}: {}", f, v)
                            }).collect();
                            return Ok(Value::Str(format!("{} {{ {} }}", t, parts.join(", "))));
                        }
                        if method == "eq" && derives.iter().any(|d| d == "Eq") {
                            let Some(Value::Map(other)) = vals.get(1) else { return Ok(Value::Bool(false)); };
                            let ob = other.borrow();
                            let same_t = ob.get("_type").map(|x| x.display()).as_deref() == Some(t.as_str());
                            let all_eq = same_t && fields.iter().all(|f| {
                                let a = mb.get(f).map(|x| x.display()).unwrap_or_default();
                                let b = ob.get(f).map(|x| x.display()).unwrap_or_default();
                                a == b
                            });
                            return Ok(Value::Bool(all_eq));
                        }
                        if method == "to_json" && derives.iter().any(|d| d == "Json") {
                            let mut obj = serde_json::Map::new();
                            for f in &fields {
                                let jv = match mb.get(f) {
                                    Some(Value::Num(n)) => serde_json::Value::from(*n),
                                    Some(Value::Bool(b)) => serde_json::Value::Bool(*b),
                                    Some(Value::Str(s)) => serde_json::Value::String(s.clone()),
                                    Some(Value::Json(j)) => j.clone(),
                                    Some(other) => serde_json::Value::String(other.display()),
                                    None => serde_json::Value::Null,
                                };
                                obj.insert(f.clone(), jv);
                            }
                            return Ok(Value::Str(serde_json::Value::Object(obj).to_string()));
                        }
                    }
                    return Err(fmt_err(&format!("No method '{}' on '{}'", method, t), sp, env, stack));
                }
            }
            Err(fmt_err(&format!("Cannot call '.{}()'", method), sp, env, stack))
        }
        VmExpr::Bin(l, op, r, sp) => {
            if op == "and" {
                let lv = eval_e(l, vars, env, stack)?;
                return Ok(Value::Bool(lv.truthy() && eval_e(r, vars, env, stack)?.truthy()));
            }
            if op == "or" {
                let lv = eval_e(l, vars, env, stack)?;
                return Ok(Value::Bool(lv.truthy() || eval_e(r, vars, env, stack)?.truthy()));
            }
            let lv = eval_e(l, vars, env, stack)?;
            let rv = eval_e(r, vars, env, stack)?;
            match (lv, op.as_str(), rv) {
                (Value::Num(a), "+", Value::Num(b)) => Ok(Value::Num(a + b)),
                (Value::Num(a), "-", Value::Num(b)) => Ok(Value::Num(a - b)),
                (Value::Num(a), "*", Value::Num(b)) => Ok(Value::Num(a * b)),
                (Value::Num(a), "/", Value::Num(b)) => Ok(Value::Num(a / b)),
                (Value::Num(a), "%", Value::Num(b)) => Ok(Value::Num(a % b)),
                (Value::Str(a), "+", Value::Str(b)) => Ok(Value::Str(a + &b)),
                (Value::Num(a), "==", Value::Num(b)) => Ok(Value::Bool((a - b).abs() < 1e-9)),
                (Value::Num(a), "!=", Value::Num(b)) => Ok(Value::Bool((a - b).abs() >= 1e-9)),
                (Value::Num(a), "<", Value::Num(b)) => Ok(Value::Bool(a < b)),
                (Value::Num(a), "<=", Value::Num(b)) => Ok(Value::Bool(a <= b)),
                (Value::Num(a), ">", Value::Num(b)) => Ok(Value::Bool(a > b)),
                (Value::Num(a), ">=", Value::Num(b)) => Ok(Value::Bool(a >= b)),
                (Value::Str(a), "==", Value::Str(b)) => Ok(Value::Bool(a == b)),
                (Value::Str(a), "!=", Value::Str(b)) => Ok(Value::Bool(a != b)),
                (Value::Str(a), "<", Value::Str(b)) => Ok(Value::Bool(a < b)),
                (Value::Str(a), "<=", Value::Str(b)) => Ok(Value::Bool(a <= b)),
                (Value::Str(a), ">", Value::Str(b)) => Ok(Value::Bool(a > b)),
                (Value::Str(a), ">=", Value::Str(b)) => Ok(Value::Bool(a >= b)),
                (Value::Bool(a), "==", Value::Bool(b)) => Ok(Value::Bool(a == b)),
                (Value::Bool(a), "!=", Value::Bool(b)) => Ok(Value::Bool(a != b)),
                _ => Err(fmt_err(&format!("Unsupported op '{}'", op), sp, env, stack)),
            }
        }
        VmExpr::Call(name, args, sp) => {
            let mut vals = Vec::new();
            for a in args { vals.push(eval_e(a, vars, env, stack)?); }
            if let Some(Value::Closure(params, body, cap)) = vars.get(name).cloned() {
                stack.push((name.clone(), sp.start));
                let r = invoke_closure(&params, &body, &cap, vals, env, stack);
                stack.pop();
                return r;
            }
            stack.push((name.clone(), sp.start));
            let r = call_fn(name, vals, env, stack).map_err(|m| if m.contains("\nStack") { m } else { fmt_err(&m, sp, env, stack) });
            stack.pop();
            r
        }
    }
}

fn invoke_closure(
    params: &[String],
    body: &[VmStmt],
    cap: &HashMap<String, Value>,
    args: Vec<Value>,
    env: &Env,
    stack: &mut Vec<(String, usize)>,
) -> Result<Value, String> {
    let mut local = cap.clone();
    for (p, v) in params.iter().zip(args.into_iter()) {
        local.insert(p.clone(), v);
    }
    match exec_block(body, &mut local, env, stack)? {
        Flow::Return(v) => Ok(v),
        _ => Ok(Value::Null),
    }
}

pub fn call_fn(
    name: &str,
    args: Vec<Value>,
    env: &Env,
    stack: &mut Vec<(String, usize)>,
) -> Result<Value, String> {
    if let Some(res) = crate::stdlib::call_stdlib(name, args.clone()) {
        return res;
    }
    if let Some(res) = crate::gui_gpu::call_gui_gpu(name, args.clone()) {
        return res;
    }
    match name {
        "print" => { println!("{}", args.iter().map(|v| v.display()).collect::<Vec<_>>().join(" ")); Ok(Value::Null) }
        "throw" => Err(args.first().map(|v| v.display()).unwrap_or_else(|| "Error".into())),
        "str" => Ok(Value::Str(args.first().map(|v| v.display()).unwrap_or_default())),
        "num" => match args.first() {
            Some(Value::Num(n)) => Ok(Value::Num(*n)),
            Some(Value::Str(s)) => Ok(Value::Num(s.trim().parse::<f64>().unwrap_or(0.0))),
            Some(Value::Json(j)) => Ok(Value::Num(j.as_f64().unwrap_or(0.0))),
            _ => Ok(Value::Num(0.0)),
        },
        "len" => match args.first() {
            Some(Value::Str(s)) => Ok(Value::Num(s.chars().count() as f64)),
            Some(Value::Bytes(b)) => Ok(Value::Num(b.borrow().len() as f64)),
            Some(Value::List(l)) => Ok(Value::Num(l.borrow().len() as f64)),
            Some(Value::Map(m)) => Ok(Value::Num(m.borrow().len() as f64)),
            Some(Value::Json(j)) => Ok(Value::Num(match j {
                serde_json::Value::Array(a) => a.len() as f64,
                serde_json::Value::Object(o) => o.len() as f64,
                serde_json::Value::String(s) => s.chars().count() as f64,
                _ => 0.0,
            })),
            _ => Ok(Value::Num(0.0)),
        },
        "push" => {
            if let (Some(Value::List(l)), Some(v)) = (args.first(), args.get(1)) { l.borrow_mut().push(v.clone()); }
            Ok(Value::Null)
        }
        "range" => {
            let (a, b) = match args.as_slice() {
                [Value::Num(n)] => (0i64, *n as i64),
                [Value::Num(a), Value::Num(b)] => (*a as i64, *b as i64),
                _ => (0, 0),
            };
            Ok(Value::List(Rc::new(RefCell::new((a..b).map(|i| Value::Num(i as f64)).collect()))))
        }
        "substr" => {
            if let (Some(Value::Str(s)), Some(Value::Num(a)), Some(Value::Num(b))) = (args.first(), args.get(1), args.get(2)) {
                let chars: Vec<char> = s.chars().collect();
                let (i, j) = ((*a as usize).min(chars.len()), (*b as usize).min(chars.len()));
                Ok(Value::Str(if i <= j { chars[i..j].iter().collect() } else { String::new() }))
            } else { Ok(Value::Str(String::new())) }
        }
        "split" => {
            if let (Some(Value::Str(s)), Some(Value::Str(sep))) = (args.first(), args.get(1)) {
                let parts = if sep.is_empty() { s.chars().map(|c| Value::Str(c.to_string())).collect() }
                    else { s.split(sep.as_str()).map(|p| Value::Str(p.to_string())).collect() };
                Ok(Value::List(Rc::new(RefCell::new(parts))))
            } else { Ok(Value::List(Rc::new(RefCell::new(vec![])))) }
        }
        "join" => {
            if let Some(Value::Task(arc)) = args.first() {
                let h = arc.lock().unwrap().take().ok_or("Task already joined")?;
                h.join().map_err(|_| "Thread panicked".to_string())?
            } else if let (Some(Value::List(l)), Some(Value::Str(sep))) = (args.first(), args.get(1)) {
                Ok(Value::Str(l.borrow().iter().map(|v| v.display()).collect::<Vec<_>>().join(sep)))
            } else { Ok(Value::Str(String::new())) }
        }
        "trim" => Ok(Value::Str(args.first().map(|v| v.display().trim().to_string()).unwrap_or_default())),
        "upper" => Ok(Value::Str(args.first().map(|v| v.display().to_uppercase()).unwrap_or_default())),
        "lower" => Ok(Value::Str(args.first().map(|v| v.display().to_lowercase()).unwrap_or_default())),
        "replace" => {
            if let (Some(s), Some(from), Some(to)) = (args.first(), args.get(1), args.get(2)) {
                Ok(Value::Str(s.display().replace(&from.display(), &to.display())))
            } else { Ok(Value::Str(String::new())) }
        }
        "contains" => match (args.first(), args.get(1)) {
            (Some(Value::Str(s)), Some(sub)) => Ok(Value::Bool(s.contains(&sub.display()))),
            (Some(Value::List(l)), Some(item)) => Ok(Value::Bool(l.borrow().iter().any(|x| x.display() == item.display()))),
            _ => Ok(Value::Bool(false)),
        },
        "sorted" => {
            if let Some(Value::List(l)) = args.first() {
                let mut v = l.borrow().clone();
                v.sort_by(|a, b| a.display().cmp(&b.display()));
                Ok(Value::List(Rc::new(RefCell::new(v))))
            } else { Ok(Value::List(Rc::new(RefCell::new(vec![])))) }
        }
        "map" => {
            if let (Some(Value::List(l)), Some(Value::Closure(p, b, cap))) = (args.first(), args.get(1)) {
                let mut out = Vec::new();
                for item in l.borrow().clone() { out.push(invoke_closure(p, b, cap, vec![item], env, stack)?); }
                Ok(Value::List(Rc::new(RefCell::new(out))))
            } else { Err("map(list, fn) expects a list and a function".into()) }
        }
        "filter" => {
            if let (Some(Value::List(l)), Some(Value::Closure(p, b, cap))) = (args.first(), args.get(1)) {
                let mut out = Vec::new();
                for item in l.borrow().clone() {
                    if invoke_closure(p, b, cap, vec![item.clone()], env, stack)?.truthy() { out.push(item); }
                }
                Ok(Value::List(Rc::new(RefCell::new(out))))
            } else { Err("filter(list, fn) expects a list and a function".into()) }
        }
        "reduce" => {
            if let (Some(Value::List(l)), Some(init), Some(Value::Closure(p, b, cap))) = (args.first(), args.get(1), args.get(2)) {
                let mut acc = init.clone();
                for item in l.borrow().clone() { acc = invoke_closure(p, b, cap, vec![acc, item], env, stack)?; }
                Ok(acc)
            } else { Err("reduce(list, init, fn) expects (list, init, fn)".into()) }
        }
        "starts_with" => {
            if let (Some(Value::Str(s)), Some(Value::Str(p))) = (args.first(), args.get(1)) {
                Ok(Value::Bool(s.starts_with(p.as_str())))
            } else { Ok(Value::Bool(false)) }
        }
        "has" => match (args.first(), args.get(1)) {
            (Some(Value::Map(m)), Some(Value::Str(k))) => Ok(Value::Bool(m.borrow().contains_key(k))),
            (Some(Value::Json(j)), Some(Value::Str(k))) => Ok(Value::Bool(j.get(k).is_some())),
            _ => Ok(Value::Bool(false)),
        },
        "keys" => match args.first() {
            Some(Value::Map(m)) => {
                let mut ks: Vec<String> = m.borrow().keys().cloned().collect();
                ks.sort();
                Ok(Value::List(Rc::new(RefCell::new(ks.into_iter().map(Value::Str).collect()))))
            }
            Some(Value::Json(serde_json::Value::Object(o))) => {
                let mut ks: Vec<String> = o.keys().cloned().collect();
                ks.sort();
                Ok(Value::List(Rc::new(RefCell::new(ks.into_iter().map(Value::Str).collect()))))
            }
            _ => Ok(Value::List(Rc::new(RefCell::new(vec![])))),
        },
        "sqrt" => Ok(Value::Num(args.first().and_then(|v| if let Value::Num(n) = v { Some(n.sqrt()) } else { None }).unwrap_or(0.0))),
        "sin"  => Ok(Value::Num(args.first().and_then(|v| if let Value::Num(n) = v { Some(n.sin()) } else { None }).unwrap_or(0.0))),
        "cos"  => Ok(Value::Num(args.first().and_then(|v| if let Value::Num(n) = v { Some(n.cos()) } else { None }).unwrap_or(0.0))),
        "abs"  => Ok(Value::Num(args.first().and_then(|v| if let Value::Num(n) = v { Some(n.abs()) } else { None }).unwrap_or(0.0))),
        "round"=> Ok(Value::Num(args.first().and_then(|v| if let Value::Num(n) = v { Some(n.round()) } else { None }).unwrap_or(0.0))),
        "min"  => match (args.first(), args.get(1)) { (Some(Value::Num(a)), Some(Value::Num(b))) => Ok(Value::Num(a.min(*b))), _ => Ok(Value::Num(0.0)) },
        "max"  => match (args.first(), args.get(1)) { (Some(Value::Num(a)), Some(Value::Num(b))) => Ok(Value::Num(a.max(*b))), _ => Ok(Value::Num(0.0)) },
        "ok" => Ok(Value::ResultOk(Box::new(args.into_iter().next().unwrap_or(Value::Null)))),
        "err" => Ok(Value::ResultErr(Box::new(args.into_iter().next().unwrap_or(Value::Null)))),
        "is_ok" => Ok(Value::Bool(matches!(args.first(), Some(Value::ResultOk(_))))),
        "some" => Ok(Value::OptionSome(Box::new(args.into_iter().next().unwrap_or(Value::Null)))),
        "none" => Ok(Value::OptionNone),
        "is_some" => Ok(Value::Bool(matches!(args.first(), Some(Value::OptionSome(_))))),
        "unwrap" => match args.into_iter().next() {
            Some(Value::ResultOk(v)) | Some(Value::OptionSome(v)) => Ok(*v),
            Some(Value::ResultErr(e)) => Err(format!("unwrap on Err: {}", e.display())),
            _ => Err("unwrap on None/invalid value".into()),
        },
        "read_file" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            fs::read_to_string(&p).map(Value::Str).map_err(|e| format!("read_file '{}': {}", p, e))
        }
        "write_file" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            let c = args.get(1).map(|v| v.display()).unwrap_or_default();
            if let Some(parent) = std::path::Path::new(&p).parent() { let _ = fs::create_dir_all(parent); }
            fs::write(&p, c).map_err(|e| format!("write_file '{}': {}", p, e))?;
            Ok(Value::Null)
        }
        "read_bytes" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            fs::read(&p).map(|b| Value::Bytes(Rc::new(RefCell::new(b)))).map_err(|e| format!("read_bytes '{}': {}", p, e))
        }
        "write_bytes" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            let bytes = match args.get(1) {
                Some(Value::Bytes(b)) => b.borrow().clone(),
                Some(Value::List(l)) => l.borrow().iter().map(|v| if let Value::Num(n) = v { *n as u8 } else { 0 }).collect(),
                _ => return Err("write_bytes expects (path, Bytes|List)".into()),
            };
            if let Some(parent) = std::path::Path::new(&p).parent() { let _ = fs::create_dir_all(parent); }
            fs::write(&p, bytes).map_err(|e| format!("write_bytes '{}': {}", p, e))?;
            Ok(Value::Null)
        }
        "cli_args" => Ok(Value::List(Rc::new(RefCell::new(env.cli_args.iter().map(|s| Value::Str(s.clone())).collect())))),
        "json_parse" => {
            let raw = args.first().map(|v| v.display()).unwrap_or_default();
            let parsed: serde_json::Value = serde_json::from_str(&raw).map_err(|e| format!("json_parse: {}", e))?;
            Ok(json_to_val(&parsed))
        }
        "json_stringify" => {
            let jv = val_to_json(args.first().unwrap_or(&Value::Null), 0)?;
            Ok(Value::Str(serde_json::to_string(&jv).unwrap_or_default()))
        }
        "exec" => {
            let cmd = args.first().map(|v| v.display()).unwrap_or_default();
            let cmd_args: Vec<String> = match args.get(1) {
                Some(Value::List(l)) => l.borrow().iter().map(|v| v.display()).collect(),
                _ => vec![],
            };
            let out = std::process::Command::new(&cmd).args(&cmd_args).output().map_err(|e| format!("exec '{}': {}", cmd, e))?;
            let mut m = HashMap::new();
            m.insert("status".into(), Value::Num(out.status.code().unwrap_or(-1) as f64));
            m.insert("stdout".into(), Value::Str(String::from_utf8_lossy(&out.stdout).to_string()));
            m.insert("stderr".into(), Value::Str(String::from_utf8_lossy(&out.stderr).to_string()));
            Ok(Value::Map(Rc::new(RefCell::new(m))))
        }
        "env_get" => Ok(Value::Str(std::env::var(args.first().map(|v| v.display()).unwrap_or_default()).unwrap_or_default())),
        "env_set" => {
            if let (Some(k), Some(v)) = (args.first(), args.get(1)) { std::env::set_var(k.display(), v.display()); }
            Ok(Value::Null)
        }
        "list_dir" => {
            let p = args.first().map(|v| v.display()).unwrap_or_else(|| ".".into());
            let mut out = Vec::new();
            for e in fs::read_dir(&p).map_err(|e| format!("list_dir '{}': {}", p, e))? {
                if let Ok(entry) = e { out.push(Value::Str(entry.file_name().to_string_lossy().to_string())); }
            }
            Ok(Value::List(Rc::new(RefCell::new(out))))
        }
        "mkdir" => { fs::create_dir_all(&args.first().map(|v| v.display()).unwrap_or_default()).map_err(|e| e.to_string())?; Ok(Value::Null) }
        "rm" => { let p = args.first().map(|v| v.display()).unwrap_or_default(); let _ = fs::remove_file(&p).or_else(|_| fs::remove_dir_all(&p)); Ok(Value::Null) }
        "path_exists" | "fs_exists" => Ok(Value::Bool(std::path::Path::new(&args.first().map(|v| v.display()).unwrap_or_default()).exists())),
        "path_normalize" => {
            let raw = args.first().map(|v| v.display()).unwrap_or_default();
            let norm = raw.replace('\\', "/");
            let abs = norm.starts_with('/');
            let mut segs: Vec<&str> = Vec::new();
            for s in norm.split('/') {
                if s.is_empty() || s == "." { continue; }
                if s == ".." {
                    if let Some(&last) = segs.last() {
                        if last != ".." { segs.pop(); continue; }
                    }
                    if !abs { segs.push(".."); }
                } else {
                    segs.push(s);
                }
            }
            let out = if abs { format!("/{}", segs.join("/")) } else if segs.is_empty() { ".".into() } else { segs.join("/") };
            Ok(Value::Str(out))
        }
        "path_join" => {
            let mut parts: Vec<String> = Vec::new();
            match args.first() {
                Some(Value::List(l)) => {
                    for x in l.borrow().iter() {
                        let s = x.display().replace('\\', "/");
                        let trimmed = s.trim_matches('/');
                        if !trimmed.is_empty() { parts.push(trimmed.to_string()); }
                    }
                }
                _ => {
                    for x in &args {
                        let s = x.display().replace('\\', "/");
                        let trimmed = s.trim_matches('/');
                        if !trimmed.is_empty() { parts.push(trimmed.to_string()); }
                    }
                }
            }
            let joined = parts.join("/");
            let lead = args.first().and_then(|v| if let Value::List(l) = v { l.borrow().first().map(|f| f.display().replace('\\', "/").starts_with('/')) } else { Some(v.display().replace('\\', "/").starts_with('/')) }).unwrap_or(false);
            Ok(Value::Str(if lead { format!("/{}", joined) } else { joined }))
        }
        "path_dirname" => {
            let raw = args.first().map(|v| v.display()).unwrap_or_default().replace('\\', "/");
            let t = raw.trim_end_matches('/');
            if t.is_empty() { return Ok(Value::Str(if raw.starts_with('/') { "/".into() } else { ".".into() })); }
            match t.rfind('/') {
                Some(0) => Ok(Value::Str("/".into())),
                Some(idx) => Ok(Value::Str(t[..idx].to_string())),
                None => Ok(Value::Str(".".into())),
            }
        }
        "path_basename" => {
            let raw = args.first().map(|v| v.display()).unwrap_or_default().replace('\\', "/");
            let t = raw.trim_end_matches('/');
            if t.is_empty() { return Ok(Value::Str(String::new())); }
            Ok(Value::Str(t.rsplit('/').next().unwrap_or(t).to_string()))
        }
        "path_ext" => {
            let raw = args.first().map(|v| v.display()).unwrap_or_default().replace('\\', "/");
            let base = raw.trim_end_matches('/').rsplit('/').next().unwrap_or("");
            match base.rfind('.') {
                Some(0) | None => Ok(Value::Str(String::new())),
                Some(i) => Ok(Value::Str(base[i + 1..].to_string())),
            }
        }
        "fs_mkdir_all" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            fs::create_dir_all(&p).map_err(|e| format!("fs_mkdir_all '{}': {}", p, e))?;
            Ok(Value::Null)
        }
        "fs_read_text" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            let bytes = fs::read(&p).map_err(|e| format!("fs_read_text '{}': {}", p, e))?;
            let text = String::from_utf8(bytes).map_err(|_| format!("fs_read_text '{}': invalid UTF-8", p))?;
            Ok(Value::Str(text))
        }
        "fs_write_text" => {
            let p = args.first().map(|v| v.display()).unwrap_or_default();
            let c = args.get(1).map(|v| v.display()).unwrap_or_default();
            if let Some(parent) = std::path::Path::new(&p).parent() {
                if !parent.as_os_str().is_empty() { let _ = fs::create_dir_all(parent); }
            }
            fs::write(&p, c).map_err(|e| format!("fs_write_text '{}': {}", p, e))?;
            Ok(Value::Null)
        }
        "fs_list_dir" => {
            let p = args.first().map(|v| v.display()).unwrap_or_else(|| ".".into());
            let mut out = Vec::new();
            for e in fs::read_dir(&p).map_err(|e| format!("fs_list_dir '{}': {}", p, e))? {
                if let Ok(entry) = e { out.push(entry.file_name().to_string_lossy().to_string()); }
            }
            out.sort();
            Ok(Value::List(Rc::new(RefCell::new(out.into_iter().map(Value::Str).collect()))))
        }
        "str_trim" => Ok(Value::Str(args.first().map(|v| v.display().trim().to_string()).unwrap_or_default())),
        "str_starts_with" => {
            let s = args.first().map(|v| v.display()).unwrap_or_default();
            let p = args.get(1).map(|v| v.display()).unwrap_or_default();
            Ok(Value::Bool(s.starts_with(&p)))
        }
        "str_ends_with" => {
            let s = args.first().map(|v| v.display()).unwrap_or_default();
            let p = args.get(1).map(|v| v.display()).unwrap_or_default();
            Ok(Value::Bool(s.ends_with(&p)))
        }
        "str_contains" => {
            let s = args.first().map(|v| v.display()).unwrap_or_default();
            let p = args.get(1).map(|v| v.display()).unwrap_or_default();
            Ok(Value::Bool(s.contains(&p)))
        }
        "str_replace" => {
            let s = args.first().map(|v| v.display()).unwrap_or_default();
            let old = args.get(1).map(|v| v.display()).unwrap_or_default();
            let new_s = args.get(2).map(|v| v.display()).unwrap_or_default();
            if old.is_empty() { return Ok(Value::Str(s)); }
            Ok(Value::Str(s.replace(&old, &new_s)))
        }
        "unit_convert" => {
            let val = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).ok_or("unit_convert: expected numeric value")?;
            let from = args.get(1).map(|v| v.display()).unwrap_or_default();
            let to = args.get(2).map(|v| v.display()).unwrap_or_default();
            let to_m = |u: &str| -> Result<f64, String> {
                match u {
                    "m" => Ok(1.0),
                    "mm" => Ok(0.001),
                    "cm" => Ok(0.01),
                    "ft" => Ok(0.3048),
                    "in" => Ok(0.0254),
                    _ => Err(format!("unit_convert: unknown unit '{}'", u)),
                }
            };
            Ok(Value::Num(val * to_m(&from)? / to_m(&to)?))
        }
        "unit_area_rect" => {
            let w = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).ok_or("unit_area_rect: expected width")?;
            let d = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).ok_or("unit_area_rect: expected depth")?;
            let u = args.get(2).map(|v| v.display()).unwrap_or_else(|| "m".into());
            let f = match u.as_str() { "m" => 1.0, "mm" => 0.001, "cm" => 0.01, "ft" => 0.3048, "in" => 0.0254, _ => return Err(format!("unit_area_rect: unknown unit '{}'", u)) };
            Ok(Value::Num((w * f) * (d * f)))
        }
        "unit_volume_box" => {
            let w = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).ok_or("unit_volume_box: expected width")?;
            let d = args.get(1).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).ok_or("unit_volume_box: expected depth")?;
            let h = args.get(2).and_then(|v| if let Value::Num(n) = v { Some(*n) } else { None }).ok_or("unit_volume_box: expected height")?;
            let u = args.get(3).map(|v| v.display()).unwrap_or_else(|| "m".into());
            let f = match u.as_str() { "m" => 1.0, "mm" => 0.001, "cm" => 0.01, "ft" => 0.3048, "in" => 0.0254, _ => return Err(format!("unit_volume_box: unknown unit '{}'", u)) };
            Ok(Value::Num((w * f) * (d * f) * (h * f)))
        }
        "sleep" => {
            let ms = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n as u64) } else { None }).unwrap_or(0);
            std::thread::sleep(std::time::Duration::from_millis(ms));
            Ok(Value::Null)
        }
        "now_ms" => Ok(Value::Num(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as f64).unwrap_or(0.0))),
        "tcp_send" => {
            use std::io::{Read, Write};
            let addr = args.first().map(|v| v.display()).unwrap_or_default();
            let payload = args.get(1).map(|v| v.display()).unwrap_or_default();
            let mut stream = std::net::TcpStream::connect(&addr).map_err(|e| format!("tcp_send '{}': {}", addr, e))?;
            stream.write_all(payload.as_bytes()).map_err(|e| e.to_string())?;
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut resp = String::new();
            let _ = stream.read_to_string(&mut resp);
            Ok(Value::Str(resp))
        }
        "http_serve" => {
            let port = args.first().and_then(|v| if let Value::Num(n) = v { Some(*n as u16) } else { None }).unwrap_or(8080);
            let Some(Value::Closure(params, body, cap)) = args.get(1) else {
                return Err("http_serve(port, handler_fn) expects (port, fn)".into());
            };
            let server = tiny_http::Server::http(format!("127.0.0.1:{}", port)).map_err(|e| format!("http_serve: {}", e))?;
            println!("[Shilp HTTP] Listening on http://127.0.0.1:{}", port);
            for mut req in server.incoming_requests() {
                let method = req.method().as_str().to_string();
                let url = req.url().to_string();
                let mut req_body = String::new();
                let _ = req.as_reader().read_to_string(&mut req_body);
                let out = invoke_closure(params, body, cap, vec![Value::Str(method), Value::Str(url), Value::Str(req_body)], env, stack)
                    .unwrap_or_else(|e| Value::Str(format!("Error: {}", e)));
                let _ = req.respond(tiny_http::Response::from_string(out.display()));
            }
            Ok(Value::Null)
        }
        "spawn" => {
            let target = args.into_iter().next().ok_or("spawn expects fn or closure")?;
            let env_c = Env {
                fns: env.fns.clone(), fn_meta: env.fn_meta.clone(), structs: env.structs.clone(),
                enums: env.enums.clone(), derives: env.derives.clone(), methods: env.methods.clone(),
                cli_args: vec![], src: env.src.clone(), file: env.file.clone(),
            };
            let handle = std::thread::Builder::new().stack_size(8 * 1024 * 1024).spawn(move || {
                let mut st = Vec::new();
                match target {
                    Value::Closure(ps, b, cap) => invoke_closure(&ps, &b, &cap, vec![], &env_c, &mut st),
                    Value::Str(fname) => call_fn(&fname, vec![], &env_c, &mut st),
                    _ => Err("spawn expects closure or function name".into()),
                }
            }).map_err(|e| format!("spawn: {}", e))?;
            Ok(Value::Task(Arc::new(Mutex::new(Some(handle)))))
        }
        "chan" => {
            let (tx, rx) = mpsc::channel();
            Ok(Value::Chan(Arc::new(Mutex::new(rx)), tx))
        }
        "chan_send" => {
            let Some(Value::Chan(_, tx)) = args.first() else { return Err("chan_send expects Chan".into()); };
            let val = args.get(1).cloned().unwrap_or(Value::Null);
            tx.send(val).map_err(|e| format!("chan_send: {}", e))?;
            Ok(Value::Null)
        }
        "chan_recv" => {
            let Some(Value::Chan(rx, _)) = args.first() else { return Err("chan_recv expects Chan".into()); };
            rx.lock().unwrap().recv().map_err(|e| format!("chan_recv: {}", e))
        }
        "mutex" => Ok(Value::MutexVal(Arc::new(Mutex::new(args.into_iter().next().unwrap_or(Value::Null))))),
        "mutex_get" => {
            let Some(Value::MutexVal(m)) = args.first() else { return Err("mutex_get expects Mutex".into()); };
            Ok(m.lock().unwrap().clone())
        }
        "mutex_set" => {
            let Some(Value::MutexVal(m)) = args.first() else { return Err("mutex_set expects Mutex".into()); };
            *m.lock().unwrap() = args.get(1).cloned().unwrap_or(Value::Null);
            Ok(Value::Null)
        }
        "compile_arch" => {
            let file = args.first().map(|v| v.display()).unwrap_or_default();
            let src = fs::read_to_string(&file).map_err(|e| format!("compile_arch '{}': {}", file, e))?;
            let tokens = lex(&src).map_err(|(m, _)| format!("lex error: {}", m))?;
            let mut p = crate::parser::Parser::new(tokens, &file, &src);
            let ast = p.parse_program().map_err(|_| "parse error in architectural file".to_string())?;
            let building = crate::eval::evaluate(ast, &file, &src).map_err(|_| "eval error".to_string())?;
            let ok = crate::rules::check_rules(&file, &src, &building);
            let solids = crate::geom3d::build_3d_solids(&building);
            let mut m = HashMap::new();
            m.insert("ok".into(), Value::Bool(ok));
            m.insert("building".into(), Value::Str(building.name));
            m.insert("levels".into(), Value::Num(building.levels.len() as f64));
            m.insert("solids".into(), Value::Num(solids.len() as f64));
            Ok(Value::Map(Rc::new(RefCell::new(m))))
        }
        "exit" => std::process::exit(args.first().and_then(|v| if let Value::Num(n) = v { Some(*n as i32) } else { None }).unwrap_or(0)),
        _ => {
            if let Some(fields) = env.structs.get(name) {
                let mut m = HashMap::new();
                m.insert("_type".into(), Value::Str(name.to_string()));
                for (f, v) in fields.iter().zip(args.into_iter()) { m.insert(f.clone(), v); }
                return Ok(Value::Map(Rc::new(RefCell::new(m))));
            }
            if let Some((ename, arity)) = env.enums.get(name) {
                if args.len() != *arity {
                    return Err(format!("Enum variant '{}::{}' expects {} arg(s), got {}", ename, name, arity, args.len()));
                }
                let mut m = HashMap::new();
                m.insert("_enum".into(), Value::Str(ename.clone()));
                m.insert("_tag".into(), Value::Str(name.to_string()));
                m.insert("_fields".into(), Value::List(Rc::new(RefCell::new(args))));
                return Ok(Value::Map(Rc::new(RefCell::new(m))));
            }
            let Some((params, body)) = env.fns.get(name) else {
                return Err(format!("Undefined function '{}'", name));
            };
            let mut local = HashMap::new();
            for (p, v) in params.iter().zip(args.into_iter()) { local.insert(p.clone(), v); }
            if let Some(meta) = env.fn_meta.get(name) {
                for req_e in &meta.requires {
                    let ok = eval_e(req_e, &mut local, env, stack)?.truthy();
                    if !ok {
                        return Err(format!("Contract violated (requires) in '{}'", name));
                    }
                }
            }
            let ret = match exec_block(body, &mut local, env, stack)? {
                Flow::Return(v) => v,
                _ => Value::Null,
            };
            if let Some(meta) = env.fn_meta.get(name) {
                if !meta.ensures.is_empty() {
                    local.insert("result".into(), ret.clone());
                    for ens_e in &meta.ensures {
                        let ok = eval_e(ens_e, &mut local, env, stack)?.truthy();
                        if !ok {
                            return Err(format!("Contract violated (ensures) in '{}'", name));
                        }
                    }
                }
            }
            Ok(ret)
        }
    }
}

pub fn exec_block(
    stmts: &[VmStmt],
    vars: &mut HashMap<String, Value>,
    env: &Env,
    stack: &mut Vec<(String, usize)>,
) -> Result<Flow, String> {
    for s in stmts {
        match s {
            VmStmt::FnDef(_, _, _, _, _, _)
            | VmStmt::StructDef(_, _, _, _, _)
            | VmStmt::EnumDef(_, _, _)
            | VmStmt::TraitDef(_, _, _)
            | VmStmt::ImplBlock(_, _, _, _)
            | VmStmt::UseMod(_, _) => {}
            VmStmt::Match(scrut, arms, sp) => {
                let val = eval_e(scrut, vars, env, stack)?;
                let (tag, payload) = match val {
                    Value::Map(ref m) => {
                        let mb = m.borrow();
                        let t = mb.get("_tag").map(|v| v.display()).unwrap_or_default();
                        let f = match mb.get("_fields") {
                            Some(Value::List(l)) => l.borrow().clone(),
                            _ => vec![],
                        };
                        (t, f)
                    }
                    other => (other.display(), vec![]),
                };
                let mut matched = false;
                for (pat, binds, body) in arms {
                    if pat == "_" || *pat == tag {
                        matched = true;
                        let saved: Vec<(String, Option<Value>)> = binds.iter().map(|b| (b.clone(), vars.get(b).cloned())).collect();
                        for (b, v) in binds.iter().zip(payload.iter()) {
                            vars.insert(b.clone(), v.clone());
                        }
                        let res = exec_block(body, vars, env, stack)?;
                        for (b, prev) in saved {
                            match prev {
                                Some(pv) => { vars.insert(b, pv); }
                                None => { vars.remove(&b); }
                            }
                        }
                        match res {
                            Flow::None => {}
                            flow => return Ok(flow),
                        }
                        break;
                    }
                }
                if !matched {
                    return Err(fmt_err(&format!("Non-exhaustive match for tag '{}'", tag), sp, env, stack));
                }
            }
            VmStmt::Let(n, _, e, _) | VmStmt::Assign(n, e, _) => {
                let v = eval_e(e, vars, env, stack)?;
                vars.insert(n.clone(), v);
            }
            VmStmt::IndexAssign(n, idx, e, sp) => {
                let iv = eval_e(idx, vars, env, stack)?;
                let val = eval_e(e, vars, env, stack)?;
                let Some(target) = vars.get(n).cloned() else {
                    return Err(fmt_err(&format!("Undefined variable '{}'", n), sp, env, stack));
                };
                match (target, iv) {
                    (Value::List(l), Value::Num(i)) => {
                        let mut b = l.borrow_mut();
                        let len = b.len() as i64;
                        let mut pos = i as i64;
                        if pos < 0 { pos += len; }
                        if pos < 0 || pos >= len {
                            return Err(fmt_err(&format!("List index {} out of bounds (len {})", i, len), sp, env, stack));
                        }
                        b[pos as usize] = val;
                    }
                    (Value::Map(m), Value::Str(k)) => { m.borrow_mut().insert(k, val); }
                    _ => return Err(fmt_err("Invalid index assignment target", sp, env, stack)),
                }
            }
            VmStmt::ExprStmt(e, _) => { eval_e(e, vars, env, stack)?; }
            VmStmt::Return(e, _) => {
                let v = match e { Some(ex) => eval_e(ex, vars, env, stack)?, None => Value::Null };
                return Ok(Flow::Return(v));
            }
            VmStmt::Break(_) => return Ok(Flow::Break),
            VmStmt::Continue(_) => return Ok(Flow::Continue),
            VmStmt::If(c, t, f, _) => {
                let b = if eval_e(c, vars, env, stack)?.truthy() { t } else { f };
                match exec_block(b, vars, env, stack)? {
                    Flow::None => {}
                    flow => return Ok(flow),
                }
            }
            VmStmt::While(c, b, _) => {
                while eval_e(c, vars, env, stack)?.truthy() {
                    match exec_block(b, vars, env, stack)? {
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::Break => break,
                        Flow::Continue | Flow::None => {}
                    }
                }
            }
            VmStmt::For(var, iter, b, sp) => {
                let Value::List(l) = eval_e(iter, vars, env, stack)? else {
                    return Err(fmt_err("'for' expects List", sp, env, stack));
                };
                let items = l.borrow().clone();
                for it in items {
                    vars.insert(var.clone(), it);
                    match exec_block(b, vars, env, stack)? {
                        Flow::Return(v) => return Ok(Flow::Return(v)),
                        Flow::Break => break,
                        Flow::Continue | Flow::None => {}
                    }
                }
            }
            VmStmt::TryCatch(try_b, err_var, catch_b, _) => {
                match exec_block(try_b, vars, env, stack) {
                    Ok(Flow::None) => {}
                    Ok(flow) => return Ok(flow),
                    Err(msg) => {
                        vars.insert(err_var.clone(), Value::Str(msg));
                        match exec_block(catch_b, vars, env, stack)? {
                            Flow::None => {}
                            flow => return Ok(flow),
                        }
                    }
                }
            }
            VmStmt::Verify(vname, var, start_e, end_e, step_e, body, _) => {
                let s = match eval_e(start_e, vars, env, stack)? { Value::Num(n) => n, _ => return Err("verify start must be Num".into()) };
                let e = match eval_e(end_e, vars, env, stack)? { Value::Num(n) => n, _ => return Err("verify end must be Num".into()) };
                let step = match step_e {
                    Some(se) => match eval_e(se, vars, env, stack)? { Value::Num(n) if n > 0.0 => n, _ => return Err("verify step must be positive Num".into()) },
                    None => 1.0,
                };
                let mut cur = s;
                let mut count = 0usize;
                while cur <= e + 1e-9 {
                    vars.insert(var.clone(), Value::Num(cur));
                    if let Err(err) = exec_block(body, vars, env, stack) {
                        return Err(format!("verify '{}' failed at {} = {}: {}", vname, var, cur, err));
                    }
                    count += 1;
                    if count > 100_000 {
                        return Err(format!("verify '{}' exceeded 100000 iterations", vname));
                    }
                    cur += step;
                }
                println!("VERIFY PASS {} ({} cases)", vname, count);
            }
        }
    }
    Ok(Flow::None)
}

pub fn register_defs(stmts: &[VmStmt], env: &mut Env, flat_out: &mut Vec<VmStmt>) -> Result<(), String> {
    for s in stmts {
        match s {
            VmStmt::FnDef(n, ps, _, meta, b, _) => {
                let pnames: Vec<String> = ps.iter().map(|(p, _)| p.clone()).collect();
                env.fns.insert(n.clone(), (pnames, b.clone()));
                env.fn_meta.insert(n.clone(), meta.clone());
                flat_out.push(s.clone());
            }
            VmStmt::StructDef(n, _, fs, derives, _) => {
                let fnames: Vec<String> = fs.iter().map(|(f, _)| f.clone()).collect();
                env.structs.insert(n.clone(), fnames);
                if !derives.is_empty() {
                    env.derives.insert(n.clone(), derives.clone());
                }
                flat_out.push(s.clone());
            }
            VmStmt::EnumDef(ename, variants, _) => {
                for (vname, vfields) in variants {
                    env.enums.insert(vname.clone(), (ename.clone(), vfields.len()));
                }
                flat_out.push(s.clone());
            }
            VmStmt::ImplBlock(t, _, ms, _) => {
                for (m, ps, _, b) in ms {
                    let pnames: Vec<String> = ps.iter().map(|(p, _)| p.clone()).collect();
                    env.methods.insert((t.clone(), m.clone()), (pnames, b.clone()));
                }
                flat_out.push(s.clone());
            }
            VmStmt::UseMod(path, _) => {
                let Some(mod_file) = crate::pkg::resolve_module(path) else {
                    return Err(format!("use '{}': module not found (checked local path and .shilp_deps/)", path.join(".")));
                };
                let msrc = fs::read_to_string(&mod_file).map_err(|e| format!("use '{}': {}", mod_file, e))?;
                let mtoks = lex(&msrc).map_err(|(m, sp)| format!("Lex error in '{}' at {:?}: {}", mod_file, sp, m))?;
                let mstmts = Parser::new(mtoks).parse_program()?;
                register_defs(&mstmts, env, flat_out)?;
            }
            other => flat_out.push(other.clone()),
        }
    }
    Ok(())
}

pub fn run_script(file: &str, cli_args: Vec<String>) -> Result<(), String> {
    let src = fs::read_to_string(file).map_err(|e| format!("Cannot read '{}': {}", file, e))?;
    let tokens = lex(&src).map_err(|(m, sp)| format!("Lex error at {:?}: {}", sp, m))?;
    let stmts = Parser::new(tokens).parse_program()?;
    let mut env = Env {
        fns: HashMap::new(), fn_meta: HashMap::new(), structs: HashMap::new(),
        enums: HashMap::new(), derives: HashMap::new(), methods: HashMap::new(),
        cli_args, src: src.clone(), file: file.to_string(),
    };
    let mut all_stmts = Vec::new();
    register_defs(&stmts, &mut env, &mut all_stmts)?;
    crate::typecheck::check_program(&all_stmts, file, &src)?;
    let mut globals = HashMap::new();
    let mut stack = Vec::new();
    exec_block(&all_stmts, &mut globals, &env, &mut stack)?;
    Ok(())
}

pub fn run_repl() {
    use std::io::{self, Write};
    println!("Shilp Interactive REPL (type 'exit' to quit)");
    let mut env = Env {
        fns: HashMap::new(), fn_meta: HashMap::new(), structs: HashMap::new(),
        enums: HashMap::new(), derives: HashMap::new(), methods: HashMap::new(),
        cli_args: vec![], src: String::new(), file: "<repl>".into(),
    };
    let mut vars = HashMap::new();
    let stdin = io::stdin();
    loop {
        print!("slp> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 { break; }
        let trimmed = line.trim();
        if trimmed == "exit" || trimmed == "quit" { break; }
        if trimmed.is_empty() { continue; }
        env.src = trimmed.to_string();
        match lex(trimmed) {
            Ok(tokens) => match Parser::new(tokens).parse_program() {
                Ok(stmts) => {
                    let mut all = Vec::new();
                    if let Err(err) = register_defs(&stmts, &mut env, &mut all) { eprintln!("Error: {}", err); continue; }
                    let mut stack = Vec::new();
                    if let [VmStmt::ExprStmt(e, _)] = all.as_slice() {
                        match eval_e(e, &mut vars, &env, &mut stack) {
                            Ok(v) if !matches!(v, Value::Null) => println!("{}", v.display()),
                            Ok(_) => {}
                            Err(err) => eprintln!("Error: {}", err),
                        }
                    } else if let Err(err) = exec_block(&all, &mut vars, &env, &mut stack) {
                        eprintln!("Error: {}", err);
                    }
                }
                Err(err) => eprintln!("Parse error: {}", err),
            },
            Err((m, _)) => eprintln!("Lex error: {}", m),
        }
    }
}
