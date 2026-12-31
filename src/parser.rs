use crate::ast::{Arg, BinOp, Cond, DoorPlacement, Expr, Param, Requirement, Stmt};
use crate::lexer::{Token, TokenKind};
use ariadne::{Color, Label, Report, ReportKind, Source};
use std::collections::HashMap;
use std::ops::Range;

type FnDef = (Vec<String>, Expr);

fn subst(e: &Expr, m: &HashMap<String, Expr>, sp: &Range<usize>) -> Expr {
    match e {
        Expr::Ident { name, .. } => match m.get(name) {
            Some(r) => r.clone(),
            None => Expr::Ident { name: name.clone(), span: sp.clone() },
        },
        Expr::NumLit { num, .. } => Expr::NumLit { num: *num, span: sp.clone() },
        Expr::StrLit { s, .. } => Expr::StrLit { s: s.clone(), span: sp.clone() },
        Expr::UnitLit { num, unit, .. } => Expr::UnitLit { num: *num, unit: unit.clone(), span: sp.clone() },
        Expr::ListLit { items, .. } => Expr::ListLit { items: items.iter().map(|i| subst(i, m, sp)).collect(), span: sp.clone() },
        Expr::Call { name, args, .. } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| subst(a, m, sp)).collect(),
            span: sp.clone(),
        },
        Expr::Binary { left, op, right, .. } => Expr::Binary {
            left: Box::new(subst(left, m, sp)),
            op: *op,
            right: Box::new(subst(right, m, sp)),
            span: sp.clone(),
        },
    }
}

pub struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    file: &'a str,
    src: &'a str,
    fns: HashMap<String, FnDef>,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: Vec<Token>, file: &'a str, src: &'a str) -> Self {
        Self { tokens, pos: 0, file, src, fns: HashMap::new() }
    }

    fn peek(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or_else(|| self.tokens.last().unwrap())
    }

    fn advance(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        tok
    }

    fn error(&self, msg: &str, span: Range<usize>) {
        Report::build(ReportKind::Error, (self.file, span.clone()))
            .with_code("syntax.error")
            .with_message(msg)
            .with_label(Label::new((self.file, span)).with_color(Color::Red))
            .finish()
            .eprint((self.file, Source::from(self.src)))
            .unwrap();
    }

    fn expect(&mut self, expected: TokenKind, msg: &str) -> Result<Token, ()> {
        if self.peek().kind == expected {
            Ok(self.advance())
        } else {
            let span = self.peek().span.clone();
            self.error(msg, span);
            Err(())
        }
    }

    fn expect_ident_or_kw(&mut self, msg: &str) -> Result<(String, Range<usize>), ()> {
        let tok = self.peek().clone();
        let name = match &tok.kind {
            TokenKind::Ident(n) => Some(n.clone()),
            TokenKind::Above => Some("above".into()),
            TokenKind::Below => Some("below".into()),
            TokenKind::Room => Some("room".into()),
            TokenKind::Door => Some("door".into()),
            TokenKind::Window => Some("window".into()),
            TokenKind::CurtainWall => Some("curtain_wall".into()),
            TokenKind::Stair => Some("stair".into()),
            TokenKind::Ramp => Some("ramp".into()),
            TokenKind::Railing => Some("railing".into()),
            TokenKind::Site => Some("site".into()),
            TokenKind::Level => Some("level".into()),
            TokenKind::Wall => Some("wall".into()),
            TokenKind::Slab => Some("slab".into()),
            TokenKind::Void => Some("void".into()),
            TokenKind::Roof => Some("roof".into()),
            TokenKind::Dome => Some("dome".into()),
            TokenKind::Balcony => Some("balcony".into()),
            TokenKind::Column => Some("column".into()),
            TokenKind::Beam => Some("beam".into()),
            TokenKind::Grid => Some("grid".into()),
            _ => None,
        };
        if let Some(n) = name {
            self.advance();
            Ok((n, tok.span))
        } else {
            self.error(msg, tok.span);
            Err(())
        }
    }

    fn skip_newlines(&mut self) {
        while self.peek().kind == TokenKind::Newline {
            self.advance();
        }
    }

    pub fn parse_program(&mut self) -> Result<Vec<Stmt>, ()> {
        let mut stmts = Vec::new();
        self.skip_newlines();
        while self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_stmt()?);
            self.skip_newlines();
        }
        Ok(stmts)
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, ()> {
        self.expect(TokenKind::Colon, "Expected ':' before indented block")?;
        self.expect(TokenKind::Newline, "Expected newline after ':'")?;
        self.skip_newlines();
        self.expect(TokenKind::Indent, "Expected indented block")?;

        let mut stmts = Vec::new();
        while self.peek().kind != TokenKind::Dedent && self.peek().kind != TokenKind::Eof {
            stmts.push(self.parse_stmt()?);
            self.skip_newlines();
        }
        if self.peek().kind == TokenKind::Dedent {
            self.advance();
        }
        Ok(stmts)
    }

    fn parse_stmt(&mut self) -> Result<Stmt, ()> {
        let start = self.peek().span.start;
        match self.peek().kind.clone() {
            TokenKind::Use => {
                self.advance();
                let mut path = Vec::new();
                let (first, mut end_s) = self.expect_ident_or_kw("Expected module path after 'use'")?;
                path.push(first);
                while self.peek().kind == TokenKind::Dot {
                    self.advance();
                    let (seg, s) = self.expect_ident_or_kw("Expected identifier after '.'")?;
                    end_s = s;
                    path.push(seg);
                }
                Ok(Stmt::Use { path, span: start..end_s.end })
            }
            TokenKind::Let => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected variable name after 'let'")?;
                self.expect(TokenKind::Eq, "Expected '=' in let binding")?;
                let expr = self.parse_expr()?;
                Ok(Stmt::Let { name, expr })
            }
            TokenKind::Site => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected site name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Site { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Grid => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected grid name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Grid { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Building => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected building name")?;
                self.expect(TokenKind::On, "Expected 'on <Site>'")?;
                let (site, _) = self.expect_ident_or_kw("Expected site name")?;
                let body = self.parse_block()?;
                Ok(Stmt::Building { name, site, body, span: start..self.peek().span.start })
            }
            TokenKind::Component => self.parse_component(),
            TokenKind::Level => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected level name")?;
                let args = if self.peek().kind == TokenKind::LParen { self.parse_args()? } else { vec![] };
                let rel = if matches!(self.peek().kind, TokenKind::Above | TokenKind::Below) {
                    let dir = if self.advance().kind == TokenKind::Above { "above" } else { "below" };
                    let (target, _) = self.expect_ident_or_kw("Expected target level name")?;
                    Some((dir.into(), target))
                } else {
                    None
                };
                let body = self.parse_block()?;
                Ok(Stmt::Level { name, args, rel, body, span: start..self.peek().span.start })
            }
            TokenKind::Repeat => {
                self.advance();
                self.expect(TokenKind::Level, "Expected 'level' after 'repeat'")?;
                let (prefix, _) = self.expect_ident_or_kw("Expected level prefix")?;
                let TokenKind::Number(s_num) = self.peek().kind else {
                    self.error("Expected start floor number", self.peek().span.clone());
                    return Err(());
                };
                self.advance();
                self.expect(TokenKind::DotDot, "Expected '..'")?;
                let TokenKind::Number(e_num) = self.peek().kind else {
                    self.error("Expected end floor number", self.peek().span.clone());
                    return Err(());
                };
                self.advance();
                let args = if self.peek().kind == TokenKind::LParen { self.parse_args()? } else { vec![] };
                let body = self.parse_block()?;
                Ok(Stmt::RepeatLevel { prefix, start: s_num as i64, end: e_num as i64, args, body, span: start..self.peek().span.start })
            }
            TokenKind::Room => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected room name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Room { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Wall => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected wall name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Wall { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Door => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected door name")?;
                let args = self.parse_args()?;
                let placement = if self.peek().kind == TokenKind::Between {
                    self.advance();
                    let (a, _) = self.expect_ident_or_kw("Expected first room name")?;
                    self.expect(TokenKind::Comma, "Expected ','")?;
                    let (b, _) = self.expect_ident_or_kw("Expected second room name")?;
                    DoorPlacement::Between(a, b)
                } else if self.peek().kind == TokenKind::On {
                    self.advance();
                    let (target, _) = self.expect_ident_or_kw("Expected room or wall name")?;
                    if self.peek().kind == TokenKind::Dot {
                        self.advance();
                        self.expect(TokenKind::Wall, "Expected 'wall'")?;
                        self.expect(TokenKind::LParen, "Expected '('")?;
                        let (dir, _) = self.expect_ident_or_kw("Expected wall direction")?;
                        self.expect(TokenKind::RParen, "Expected ')'")?;
                        DoorPlacement::ExteriorWall(target, dir)
                    } else {
                        DoorPlacement::OnWall { wall: target, offset_m: None }
                    }
                } else {
                    let s = self.peek().span.clone();
                    self.error("Expected 'between RoomA, RoomB', 'on Room.wall(Dir)', or 'on WallName'", s);
                    return Err(());
                };
                Ok(Stmt::Door { name, args, placement, span: start..self.peek().span.start })
            }
            TokenKind::Window => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected window name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::On, "Expected 'on Room.wall(Direction)' or 'on WallName'")?;
                let (room, end_sp) = self.expect_ident_or_kw("Expected room or wall name")?;
                let (wall_dir, final_end) = if self.peek().kind == TokenKind::Dot {
                    self.advance();
                    self.expect(TokenKind::Wall, "Expected 'wall'")?;
                    self.expect(TokenKind::LParen, "Expected '('")?;
                    let (dir, _) = self.expect_ident_or_kw("Expected wall direction")?;
                    let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                    (dir, end_p.span.end)
                } else {
                    ("ON_WALL".into(), end_sp.end)
                };
                Ok(Stmt::Window { name, args, room, wall_dir, span: start..final_end })
            }
            TokenKind::CurtainWall => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected curtain wall name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::On, "Expected 'on Room.wall(Direction)'")?;
                let (room, _) = self.expect_ident_or_kw("Expected room name")?;
                self.expect(TokenKind::Dot, "Expected '.'")?;
                self.expect(TokenKind::Wall, "Expected 'wall'")?;
                self.expect(TokenKind::LParen, "Expected '('")?;
                let (wall_dir, _) = self.expect_ident_or_kw("Expected wall direction")?;
                let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(Stmt::CurtainWall { name, args, room, wall_dir, span: start..end_p.span.end })
            }
            TokenKind::Stair => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected stair name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::Connects, "Expected 'connects LevelA, LevelB'")?;
                let (from_lvl, _) = self.expect_ident_or_kw("Expected lower level")?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                let (to_lvl, end_s) = self.expect_ident_or_kw("Expected upper level")?;
                Ok(Stmt::Stair { name, args, from_lvl, to_lvl, span: start..end_s.end })
            }
            TokenKind::Railing => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected railing name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::On, "Expected 'on <Target>'")?;
                let (target, end_s) = self.expect_ident_or_kw("Expected stair or slab name")?;
                Ok(Stmt::Railing { name, args, target, span: start..end_s.end })
            }
            TokenKind::Column => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected column name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::At, "Expected 'at (x, y)'")?;
                self.expect(TokenKind::LParen, "Expected '('")?;
                let x = self.parse_expr()?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                let y = self.parse_expr()?;
                let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(Stmt::Column { name, args, x, y, span: start..end_p.span.end })
            }
            TokenKind::Beam => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected beam name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::Between, "Expected 'between (x1, y1), (x2, y2)'")?;
                self.expect(TokenKind::LParen, "Expected '('")?;
                let x1 = self.parse_expr()?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                let y1 = self.parse_expr()?;
                self.expect(TokenKind::RParen, "Expected ')'")?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                self.expect(TokenKind::LParen, "Expected '('")?;
                let x2 = self.parse_expr()?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                let y2 = self.parse_expr()?;
                let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(Stmt::Beam { name, args, from: (x1, y1), to: (x2, y2), span: start..end_p.span.end })
            }
            TokenKind::Slab => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected slab name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Slab { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Void => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected void name")?;
                let args = self.parse_args()?;
                self.expect(TokenKind::At, "Expected 'at (x, y)'")?;
                self.expect(TokenKind::LParen, "Expected '('")?;
                let x = self.parse_expr()?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                let y = self.parse_expr()?;
                let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(Stmt::Void { name, args, x, y, span: start..end_p.span.end })
            }
            TokenKind::Roof => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected roof name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Roof { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Dome => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected dome name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Dome { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Balcony => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected balcony name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Balcony { name, args, span: start..self.peek().span.start })
            }
            TokenKind::PolarArray => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected array name")?;
                let args = self.parse_args()?;
                Ok(Stmt::PolarArray { name, args, span: start..self.peek().span.start })
            }
            TokenKind::RectArray => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected array name")?;
                let args = self.parse_args()?;
                Ok(Stmt::RectArray { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Ramp => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected ramp name")?;
                let args = self.parse_args()?;
                Ok(Stmt::Ramp { name, args, span: start..self.peek().span.start })
            }
            TokenKind::Waive => {
                self.advance();
                let (rule_name, _) = self.expect_ident_or_kw("Expected rule name to waive")?;
                self.expect(TokenKind::For, "Expected 'for'")?;
                let (target_name, _) = self.expect_ident_or_kw("Expected element name")?;
                self.expect(TokenKind::Comma, "Expected ','")?;
                let (k, _) = self.expect_ident_or_kw("Expected 'reason'")?;
                if k != "reason" {
                    self.error("Expected 'reason = \"...\"'", self.peek().span.clone());
                    return Err(());
                }
                self.expect(TokenKind::Eq, "Expected '='")?;
                let reason = if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                    self.advance();
                    s
                } else {
                    self.error("Expected string reason", self.peek().span.clone());
                    return Err(());
                };
                Ok(Stmt::Waive { rule_name, target_name, reason, span: start..self.peek().span.start })
            }
            TokenKind::Rule => self.parse_rule(),
            TokenKind::Fn => {
                self.advance();
                let (name, _) = self.expect_ident_or_kw("Expected function name")?;
                self.expect(TokenKind::LParen, "Expected '('")?;
                let mut params = Vec::new();
                while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                    params.push(self.expect_ident_or_kw("Expected parameter name")?.0);
                    if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
                }
                self.expect(TokenKind::RParen, "Expected ')'")?;
                self.expect(TokenKind::Eq, "Expected '=' before function body expression")?;
                let body = self.parse_expr()?;
                self.fns.insert(name, (params, body));
                Ok(Stmt::Nop)
            }
            TokenKind::For => {
                self.advance();
                let (var, _) = self.expect_ident_or_kw("Expected loop variable")?;
                self.expect(TokenKind::In, "Expected 'in'")?;
                let iter = if matches!(&self.peek().kind, TokenKind::Ident(n) if n == "range") {
                    self.parse_range()?
                } else {
                    self.parse_expr()?
                };
                let body = self.parse_block()?;
                Ok(Stmt::For { var, iter, body, span: start..self.peek().span.start })
            }
            TokenKind::If => {
                self.advance();
                let cond = self.parse_cond()?;
                let then_body = self.parse_block()?;
                self.skip_newlines();
                let else_body = if self.peek().kind == TokenKind::Else {
                    self.advance();
                    if self.peek().kind == TokenKind::If {
                        vec![self.parse_stmt()?]
                    } else {
                        self.parse_block()?
                    }
                } else {
                    vec![]
                };
                Ok(Stmt::If { cond, then_body, else_body })
            }
            TokenKind::Enum => {
                self.advance();
                let _ = self.expect_ident_or_kw("Expected enum name")?;
                self.expect(TokenKind::Colon, "Expected ':'")?;
                self.expect(TokenKind::Newline, "Expected newline")?;
                self.skip_newlines();
                self.expect(TokenKind::Indent, "Expected indented enum variants")?;
                let mut variants = Vec::new();
                while self.peek().kind != TokenKind::Dedent && self.peek().kind != TokenKind::Eof {
                    match self.peek().kind {
                        TokenKind::Comma | TokenKind::Newline => { self.advance(); }
                        _ => variants.push(self.expect_ident_or_kw("Expected variant name")?.0),
                    }
                }
                if self.peek().kind == TokenKind::Dedent { self.advance(); }
                Ok(Stmt::Enum { variants })
            }
            TokenKind::Match => {
                self.advance();
                let subject = self.parse_expr()?;
                self.expect(TokenKind::Colon, "Expected ':'")?;
                self.expect(TokenKind::Newline, "Expected newline")?;
                self.skip_newlines();
                self.expect(TokenKind::Indent, "Expected indented match arms")?;
                let mut arms = Vec::new();
                while self.peek().kind != TokenKind::Dedent && self.peek().kind != TokenKind::Eof {
                    let pat = self.parse_expr()?;
                    let body = self.parse_block()?;
                    arms.push((pat, body));
                    self.skip_newlines();
                }
                if self.peek().kind == TokenKind::Dedent { self.advance(); }
                Ok(Stmt::Match { subject, arms })
            }
            TokenKind::Test => {
                self.advance();
                let TokenKind::StringLit(name) = self.peek().kind.clone() else {
                    self.error("Expected test name string", self.peek().span.clone());
                    return Err(());
                };
                self.advance();
                self.expect(TokenKind::Colon, "Expected ':'")?;
                self.expect(TokenKind::Newline, "Expected newline")?;
                self.skip_newlines();
                self.expect(TokenKind::Indent, "Expected indented test body")?;
                let mut asserts = Vec::new();
                while self.peek().kind != TokenKind::Dedent && self.peek().kind != TokenKind::Eof {
                    self.expect(TokenKind::Assert, "Expected 'assert'")?;
                    asserts.push(self.parse_cond()?);
                    self.skip_newlines();
                }
                if self.peek().kind == TokenKind::Dedent { self.advance(); }
                Ok(Stmt::Test { name, asserts })
            }
            TokenKind::Ident(name) => {
                let n = name.clone();
                self.advance();
                if self.peek().kind == TokenKind::LParen {
                    self.advance();
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
                    }
                    let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                    Ok(Stmt::EvalCall { name: n, args, span: start..end_p.span.end })
                } else {
                    self.error("Unexpected statement", start..self.peek().span.end);
                    Err(())
                }
            }
            _ => {
                let span = self.peek().span.clone();
                self.error("Unexpected statement", span);
                Err(())
            }
        }
    }

    fn parse_component(&mut self) -> Result<Stmt, ()> {
        self.advance();
        let (name, _) = self.expect_ident_or_kw("Expected component name")?;
        self.expect(TokenKind::LParen, "Expected '('")?;
        let mut params = Vec::new();
        while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
            let (p_name, _) = self.expect_ident_or_kw("Expected parameter name")?;
            if self.peek().kind == TokenKind::Colon {
                self.advance();
                let _ = self.expect_ident_or_kw("Expected type annotation")?;
            }
            let default = if self.peek().kind == TokenKind::Eq {
                self.advance();
                Some(self.parse_expr()?)
            } else {
                None
            };
            params.push(Param { name: p_name, default });
            if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
        }
        self.expect(TokenKind::RParen, "Expected ')'")?;
        self.expect(TokenKind::Colon, "Expected ':'")?;
        self.expect(TokenKind::Newline, "Expected newline")?;
        self.skip_newlines();
        self.expect(TokenKind::Indent, "Expected indented component body")?;

        let mut requires = Vec::new();
        while self.peek().kind != TokenKind::Dedent && self.peek().kind != TokenKind::Eof {
            if self.peek().kind == TokenKind::Requires {
                let r_start = self.advance().span.start;
                let (field, _) = self.expect_ident_or_kw("Expected parameter name")?;
                let op = self.parse_cmp_op()?;
                let rhs = self.parse_expr()?;
                let end = rhs.span().end;
                requires.push(Requirement { field, op, rhs, span: r_start..end });
            } else {
                self.advance();
            }
            self.skip_newlines();
        }
        if self.peek().kind == TokenKind::Dedent { self.advance(); }
        Ok(Stmt::Component { name, params, requires })
    }

    fn parse_cond(&mut self) -> Result<Cond, ()> {
        let left = self.parse_expr()?;
        let op = self.parse_cmp_op()?;
        let right = self.parse_expr()?;
        let span = left.span().start..right.span().end;
        Ok(Cond { left, op, right, span })
    }

    fn parse_range(&mut self) -> Result<Expr, ()> {
        let start = self.advance().span.start;
        self.expect(TokenKind::LParen, "Expected '(' after range")?;
        let mut nums = Vec::new();
        while let TokenKind::Number(n) = self.peek().kind {
            nums.push(n);
            self.advance();
            if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
        }
        let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
        let span = start..end_p.span.end;
        let (lo, hi) = match nums.as_slice() {
            [n] => (0.0, *n),
            [a, b] => (*a, *b),
            _ => {
                self.error("range expects 1 or 2 numeric literals", span);
                return Err(());
            }
        };
        let items = (lo as i64..hi as i64).map(|i| Expr::NumLit { num: i as f64, span: span.clone() }).collect();
        Ok(Expr::ListLit { items, span })
    }

    fn parse_cmp_op(&mut self) -> Result<String, ()> {
        match self.peek().kind {
            TokenKind::Ne => { self.advance(); Ok("!=".into()) }
            TokenKind::Ge => { self.advance(); Ok(">=".into()) }
            TokenKind::Le => { self.advance(); Ok("<=".into()) }
            TokenKind::Gt => { self.advance(); Ok(">".into()) }
            TokenKind::Lt => { self.advance(); Ok("<".into()) }
            TokenKind::EqEq => { self.advance(); Ok("==".into()) }
            _ => {
                let s = self.peek().span.clone();
                self.error("Expected comparison operator (>=, <=, >, <, ==)", s);
                Err(())
            }
        }
    }

    fn parse_rule(&mut self) -> Result<Stmt, ()> {
        let start = self.advance().span.start;
        let (name, _) = self.expect_ident_or_kw("Expected rule name")?;
        self.expect(TokenKind::LParen, "Expected '('")?;
        let (_, _) = self.expect_ident_or_kw("Expected parameter name")?;
        self.expect(TokenKind::Colon, "Expected ':'")?;
        let (target, _) = self.expect_ident_or_kw("Expected element type")?;
        self.expect(TokenKind::RParen, "Expected ')'")?;

        let mut when_field = None;
        let mut when_val = None;
        if self.peek().kind == TokenKind::When {
            self.advance();
            let _ = self.expect_ident_or_kw("Expected parameter name")?;
            self.expect(TokenKind::Dot, "Expected '.'")?;
            when_field = Some(self.expect_ident_or_kw("Expected property")?.0);
            self.expect(TokenKind::EqEq, "Expected '=='")?;
            when_val = Some(self.expect_ident_or_kw("Expected variant value")?.0);
        }

        self.expect(TokenKind::Colon, "Expected ':'")?;
        self.expect(TokenKind::Newline, "Expected newline")?;
        self.skip_newlines();
        self.expect(TokenKind::Indent, "Expected indented rule body")?;

        let mut clause = String::from("custom rule");
        let mut field = String::new();
        let mut op = String::new();
        let mut rhs = Expr::NumLit { num: 0.0, span: start..start };
        let mut is_warn = false;

        while self.peek().kind != TokenKind::Dedent && self.peek().kind != TokenKind::Eof {
            match self.peek().kind {
                TokenKind::Clause => {
                    self.advance();
                    if let TokenKind::StringLit(s) = self.peek().kind.clone() {
                        clause = s;
                        self.advance();
                    }
                }
                TokenKind::Require | TokenKind::WarnIf => {
                    is_warn = self.advance().kind == TokenKind::WarnIf;
                    let _ = self.expect_ident_or_kw("Expected parameter name")?;
                    self.expect(TokenKind::Dot, "Expected '.'")?;
                    field = self.expect_ident_or_kw("Expected property name")?.0;
                    op = self.parse_cmp_op()?;
                    rhs = self.parse_expr()?;
                }
                _ => { self.advance(); }
            }
            self.skip_newlines();
        }
        if self.peek().kind == TokenKind::Dedent { self.advance(); }
        Ok(Stmt::Rule { name, target, when_field, when_val, clause, field, op, rhs, is_warn, span: start..self.peek().span.start })
    }

    fn parse_args(&mut self) -> Result<Vec<Arg>, ()> {
        self.expect(TokenKind::LParen, "Expected '('")?;
        let mut args = Vec::new();
        while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
            let arg_start = self.peek().span.start;
            let key = if self.tokens.get(self.pos + 1).map(|t| &t.kind) == Some(&TokenKind::Eq) {
                let (k, _) = self.expect_ident_or_kw("Expected argument name")?;
                self.advance();
                Some(k)
            } else {
                None
            };
            let val = self.parse_expr()?;
            let arg_end = val.span().end;
            args.push(Arg { key, val, span: arg_start..arg_end });

            if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
        }
        self.expect(TokenKind::RParen, "Expected ')'")?;
        Ok(args)
    }

    fn parse_expr(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_term()?;
        while matches!(self.peek().kind, TokenKind::Plus | TokenKind::Minus) {
            let op = if self.advance().kind == TokenKind::Plus { BinOp::Add } else { BinOp::Sub };
            let right = self.parse_term()?;
            let span = left.span().start..right.span().end;
            left = Expr::Binary { left: Box::new(left), op, right: Box::new(right), span };
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Expr, ()> {
        let mut left = self.parse_primary()?;
        while matches!(self.peek().kind, TokenKind::Star | TokenKind::Slash) {
            let op = if self.advance().kind == TokenKind::Star { BinOp::Mul } else { BinOp::Div };
            let right = self.parse_primary()?;
            let span = left.span().start..right.span().end;
            left = Expr::Binary { left: Box::new(left), op, right: Box::new(right), span };
        }
        Ok(left)
    }

    fn parse_primary(&mut self) -> Result<Expr, ()> {
        let tok = self.advance();
        match tok.kind {
            TokenKind::UnitNum(num, unit) => Ok(Expr::UnitLit { num, unit, span: tok.span }),
            TokenKind::Number(num) => Ok(Expr::NumLit { num, span: tok.span }),
            TokenKind::StringLit(s) => Ok(Expr::StrLit { s, span: tok.span }),
            TokenKind::Ident(name) => {
                if self.peek().kind == TokenKind::LParen {
                    self.advance();
                    let mut args = Vec::new();
                    while self.peek().kind != TokenKind::RParen && self.peek().kind != TokenKind::Eof {
                        args.push(self.parse_expr()?);
                        if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
                    }
                    let end_p = self.expect(TokenKind::RParen, "Expected ')'")?;
                    let span = tok.span.start..end_p.span.end;
                    if let Some((params, body)) = self.fns.get(&name).cloned() {
                        if params.len() != args.len() {
                            self.error(&format!("Function '{}' expects {} argument(s)", name, params.len()), span);
                            return Err(());
                        }
                        let m: HashMap<String, Expr> = params.into_iter().zip(args).collect();
                        Ok(subst(&body, &m, &span))
                    } else {
                        Ok(Expr::Call { name, args, span })
                    }
                } else {
                    Ok(Expr::Ident { name, span: tok.span })
                }
            }
            TokenKind::LBracket => {
                let mut items = Vec::new();
                while self.peek().kind != TokenKind::RBracket && self.peek().kind != TokenKind::Eof {
                    items.push(self.parse_expr()?);
                    if self.peek().kind == TokenKind::Comma { self.advance(); } else { break; }
                }
                let end_b = self.expect(TokenKind::RBracket, "Expected ']'")?;
                Ok(Expr::ListLit { items, span: tok.span.start..end_b.span.end })
            }
            TokenKind::LParen => {
                let expr = self.parse_expr()?;
                self.expect(TokenKind::RParen, "Expected ')'")?;
                Ok(expr)
            }
            _ => {
                self.error("Expected number, unit value, list, or variable", tok.span);
                Err(())
            }
        }
    }
}
