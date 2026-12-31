use crate::vm_ast::{VmExpr, VmStmt};
use ariadne::{Color, Label, Report, ReportKind, Source};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

#[derive(Clone, Debug, PartialEq)]
pub enum Ty {
    Var(usize),
    Num,
    Str,
    Bool,
    Bytes,
    Json,
    Null,
    Handle,
    Ptr,
    Any,
    List(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Struct(String),
    StructApp(String, Vec<Ty>),
    Enum(String),
    Fn(Vec<Ty>, Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    Option(Box<Ty>),
    Task(Box<Ty>),
    Chan(Box<Ty>),
    Mutex(Box<Ty>),
}

impl Ty {
    pub fn display(&self, ctx: &TcCtx) -> String {
        let r = ctx.resolve(self);
        match r {
            Ty::Var(id) => format!("T{}", id),
            Ty::Num => "Num".into(),
            Ty::Str => "Str".into(),
            Ty::Bool => "Bool".into(),
            Ty::Bytes => "Bytes".into(),
            Ty::Json => "Json".into(),
            Ty::Null => "Null".into(),
            Ty::Handle => "Handle".into(),
            Ty::Ptr => "Ptr".into(),
            Ty::Any => "Any".into(),
            Ty::List(t) => format!("List<{}>", t.display(ctx)),
            Ty::Map(k, v) => format!("Map<{}, {}>", k.display(ctx), v.display(ctx)),
            Ty::Struct(n) => n,
            Ty::StructApp(n, args) => format!(
                "{}<{}>",
                n,
                args.iter().map(|a| a.display(ctx)).collect::<Vec<_>>().join(", ")
            ),
            Ty::Enum(n) => n,
            Ty::Fn(ps, ret) => format!(
                "fn({}) -> {}",
                ps.iter().map(|p| p.display(ctx)).collect::<Vec<_>>().join(", "),
                ret.display(ctx)
            ),
            Ty::Result(ok, err) => format!("Result<{}, {}>", ok.display(ctx), err.display(ctx)),
            Ty::Option(t) => format!("Option<{}>", t.display(ctx)),
            Ty::Task(t) => format!("Task<{}>", t.display(ctx)),
            Ty::Chan(t) => format!("Chan<{}>", t.display(ctx)),
            Ty::Mutex(t) => format!("Mutex<{}>", t.display(ctx)),
        }
    }
}

fn builtin_effect(name: &str) -> Option<&'static str> {
    match name {
        "read_file" | "write_file" | "read_bytes" | "write_bytes" | "ls" | "mkdir" | "rm"
        | "img_load" | "img_save" | "arch_build" | "compile_arch" => Some("Fs"),
        "http_get" | "http_post" | "udp_bind" | "udp_send" | "udp_recv"
        | "ws_connect" | "ws_send" | "ws_recv" => Some("Net"),
        "sql_open" | "sql_exec" | "sql_query" => Some("Sql"),
        "ffi_open" | "ffi_call" | "ffi_call1" | "ffi_call2"
        | "ptr_alloc" | "ptr_free" | "ptr_read_u8" | "ptr_read_i32" | "ptr_read_f64"
        | "ptr_write_u8" | "ptr_write_i32" | "ptr_write_f64" => Some("Ffi"),
        "gpu_compile" | "gpu_buffer" | "gpu_dispatch" | "gpu_read"
        | "win_open" | "win_poll" | "win_clear" | "win_rect" | "win_line"
        | "win_circle" | "win_present" => Some("Gpu"),
        _ => None,
    }
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub code: String,
    pub message: String,
    pub span: Range<usize>,
}

pub struct TcCtx {
    next_var: usize,
    subs: HashMap<usize, Ty>,
    pub span_types: HashMap<(usize, usize), String>,
    structs: HashMap<String, Vec<(String, Ty)>>,
    struct_generics: HashMap<String, Vec<usize>>,
    enums: HashMap<String, Vec<(String, Vec<Ty>)>>,
    enum_variants: HashMap<String, (String, Vec<Ty>)>,
    traits: HashMap<String, Vec<(String, usize)>>,
    methods: HashMap<(String, String), (Vec<Ty>, Ty)>,
    fns: HashMap<String, (Vec<Ty>, Ty)>,
    fn_effects: HashMap<String, HashSet<String>>,
    fn_fails: HashMap<String, HashSet<String>>,
    fn_declared_fails: HashMap<String, HashSet<String>>,
    fn_generics: HashMap<String, Vec<usize>>,
    fn_calls: HashMap<String, HashSet<String>>,
    fn_uncaught_calls: HashMap<String, HashSet<String>>,
    cur_effects: HashSet<String>,
    cur_fails: HashSet<String>,
    cur_calls: HashSet<String>,
    cur_uncaught_calls: HashSet<String>,
    freed_ptrs: HashSet<String>,
    last_diag: Option<Diagnostic>,
    file: String,
    src: String,
}

impl TcCtx {
    fn new(file: &str, src: &str) -> Self {
        Self {
            next_var: 0,
            subs: HashMap::new(),
            span_types: HashMap::new(),
            structs: HashMap::new(),
            struct_generics: HashMap::new(),
            enums: HashMap::new(),
            enum_variants: HashMap::new(),
            traits: HashMap::new(),
            methods: HashMap::new(),
            fns: HashMap::new(),
            fn_effects: HashMap::new(),
            fn_fails: HashMap::new(),
            fn_declared_fails: HashMap::new(),
            fn_generics: HashMap::new(),
            fn_calls: HashMap::new(),
            fn_uncaught_calls: HashMap::new(),
            cur_effects: HashSet::new(),
            cur_fails: HashSet::new(),
            cur_calls: HashSet::new(),
            cur_uncaught_calls: HashSet::new(),
            freed_ptrs: HashSet::new(),
            last_diag: None,
            file: file.to_string(),
            src: src.to_string(),
        }
    }

    fn instantiate(&mut self, ty: &Ty, mapping: &HashMap<usize, Ty>) -> Ty {
        match ty {
            Ty::Var(id) => mapping.get(id).cloned().unwrap_or_else(|| ty.clone()),
            Ty::List(t) => Ty::List(Box::new(self.instantiate(t, mapping))),
            Ty::Map(k, v) => Ty::Map(Box::new(self.instantiate(k, mapping)), Box::new(self.instantiate(v, mapping))),
            Ty::StructApp(n, args) => Ty::StructApp(n.clone(), args.iter().map(|a| self.instantiate(a, mapping)).collect()),
            Ty::Result(o, e) => Ty::Result(Box::new(self.instantiate(o, mapping)), Box::new(self.instantiate(e, mapping))),
            Ty::Option(t) => Ty::Option(Box::new(self.instantiate(t, mapping))),
            Ty::Task(t) => Ty::Task(Box::new(self.instantiate(t, mapping))),
            Ty::Chan(t) => Ty::Chan(Box::new(self.instantiate(t, mapping))),
            Ty::Mutex(t) => Ty::Mutex(Box::new(self.instantiate(t, mapping))),
            Ty::Fn(ps, r) => Ty::Fn(
                ps.iter().map(|p| self.instantiate(p, mapping)).collect(),
                Box::new(self.instantiate(r, mapping)),
            ),
            other => other.clone(),
        }
    }

    fn fresh(&mut self) -> Ty {
        let id = self.next_var;
        self.next_var += 1;
        Ty::Var(id)
    }

    fn resolve(&self, t: &Ty) -> Ty {
        match t {
            Ty::Var(id) => {
                if let Some(bound) = self.subs.get(id) {
                    self.resolve(bound)
                } else {
                    Ty::Var(*id)
                }
            }
            Ty::List(x) => Ty::List(Box::new(self.resolve(x))),
            Ty::Map(k, v) => Ty::Map(Box::new(self.resolve(k)), Box::new(self.resolve(v))),
            Ty::StructApp(n, args) => Ty::StructApp(n.clone(), args.iter().map(|a| self.resolve(a)).collect()),
            Ty::Fn(ps, r) => Ty::Fn(
                ps.iter().map(|p| self.resolve(p)).collect(),
                Box::new(self.resolve(r)),
            ),
            Ty::Result(o, e) => Ty::Result(Box::new(self.resolve(o)), Box::new(self.resolve(e))),
            Ty::Option(x) => Ty::Option(Box::new(self.resolve(x))),
            Ty::Task(x) => Ty::Task(Box::new(self.resolve(x))),
            Ty::Chan(x) => Ty::Chan(Box::new(self.resolve(x))),
            Ty::Mutex(x) => Ty::Mutex(Box::new(self.resolve(x))),
            other => other.clone(),
        }
    }

    fn occurs(&self, id: usize, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Var(v) => v == id,
            Ty::List(x) | Ty::Option(x) | Ty::Task(x) | Ty::Chan(x) | Ty::Mutex(x) => {
                self.occurs(id, &x)
            }
            Ty::StructApp(_, args) => args.iter().any(|a| self.occurs(id, a)),
            Ty::Map(k, v) | Ty::Result(k, v) => self.occurs(id, &k) || self.occurs(id, &v),
            Ty::Fn(ps, r) => ps.iter().any(|p| self.occurs(id, p)) || self.occurs(id, &r),
            _ => false,
        }
    }

    fn err(&mut self, code: &str, msg: &str, span: Range<usize>) {
        self.last_diag = Some(Diagnostic {
            code: code.to_string(),
            message: msg.to_string(),
            span: span.clone(),
        });
        if !self.file.is_empty() && !self.file.starts_with("file:") && span.end <= self.src.len() {
            Report::build(ReportKind::Error, (&self.file, span.clone()))
                .with_code(code)
                .with_message(msg)
                .with_label(Label::new((&self.file, span)).with_color(Color::Red))
                .finish()
                .eprint((&self.file, Source::from(&self.src)))
                .unwrap();
        }
    }

    fn unify(&mut self, a: &Ty, b: &Ty, span: Range<usize>) -> Result<Ty, String> {
        let ra = self.resolve(a);
        let rb = self.resolve(b);
        if ra == rb {
            return Ok(ra);
        }
        if matches!(ra, Ty::Any) {
            return Ok(rb);
        }
        if matches!(rb, Ty::Any) {
            return Ok(ra);
        }
        match (ra, rb) {
            (Ty::Var(id), other) | (other, Ty::Var(id)) => {
                if self.occurs(id, &other) {
                    let msg = format!("Recursive type detected involving '{}'", other.display(self));
                    self.err("type.recursive", &msg, span);
                    return Err(msg);
                }
                self.subs.insert(id, other.clone());
                Ok(other)
            }
            (Ty::List(x), Ty::List(y)) => Ok(Ty::List(Box::new(self.unify(&x, &y, span)?))),
            (Ty::StructApp(n1, a1), Ty::StructApp(n2, a2)) if n1 == n2 && a1.len() == a2.len() => {
                let mut out = Vec::new();
                for (x, y) in a1.iter().zip(a2.iter()) {
                    out.push(self.unify(x, y, span.clone())?);
                }
                Ok(Ty::StructApp(n1, out))
            }
            (Ty::StructApp(n1, _), Ty::Struct(n2)) | (Ty::Struct(n2), Ty::StructApp(n1, _)) if n1 == n2 => {
                Ok(Ty::Struct(n1))
            }
            (Ty::Map(k1, v1), Ty::Map(k2, v2)) => Ok(Ty::Map(
                Box::new(self.unify(&k1, &k2, span.clone())?),
                Box::new(self.unify(&v1, &v2, span)?),
            )),
            (Ty::Result(o1, e1), Ty::Result(o2, e2)) => Ok(Ty::Result(
                Box::new(self.unify(&o1, &o2, span.clone())?),
                Box::new(self.unify(&e1, &e2, span)?),
            )),
            (Ty::Option(x), Ty::Option(y)) => Ok(Ty::Option(Box::new(self.unify(&x, &y, span)?))),
            (Ty::Task(x), Ty::Task(y)) => Ok(Ty::Task(Box::new(self.unify(&x, &y, span)?))),
            (Ty::Chan(x), Ty::Chan(y)) => Ok(Ty::Chan(Box::new(self.unify(&x, &y, span)?))),
            (Ty::Mutex(x), Ty::Mutex(y)) => Ok(Ty::Mutex(Box::new(self.unify(&x, &y, span)?))),
            (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) if p1.len() == p2.len() => {
                let mut ps = Vec::new();
                for (a1, a2) in p1.iter().zip(p2.iter()) {
                    ps.push(self.unify(a1, a2, span.clone())?);
                }
                Ok(Ty::Fn(ps, Box::new(self.unify(&r1, &r2, span)?)))
            }
            // Json & Null interop for explicit null-checks / optional fields
            (Ty::Null, other) | (other, Ty::Null)
                if matches!(other, Ty::Str | Ty::Map(_, _) | Ty::List(_) | Ty::Struct(_) | Ty::Json | Ty::Option(_)) =>
            {
                Ok(other)
            }
            (l, r) => {
                let msg = format!("Type mismatch: expected '{}', found '{}'", l.display(self), r.display(self));
                self.err("type.mismatch", &msg, span);
                Err(msg)
            }
        }
    }

    fn parse_ty_name(&mut self, name: &str) -> Ty {
        match name {
            "Num" | "Int" | "Float" => Ty::Num,
            "Str" | "String" => Ty::Str,
            "Bool" => Ty::Bool,
            "Bytes" => Ty::Bytes,
            "Json" => Ty::Json,
            "Null" => Ty::Null,
            "Handle" => Ty::Handle,
            "Ptr" => Ty::Ptr,
            "Any" => Ty::Any,
            "List" => Ty::List(Box::new(self.fresh())),
            "Map" => Ty::Map(Box::new(Ty::Str), Box::new(self.fresh())),
            "Result" => Ty::Result(Box::new(self.fresh()), Box::new(Ty::Str)),
            "Option" => Ty::Option(Box::new(self.fresh())),
            "Task" => Ty::Task(Box::new(self.fresh())),
            "Chan" => Ty::Chan(Box::new(self.fresh())),
            "Mutex" => Ty::Mutex(Box::new(self.fresh())),
            other => {
                if self.enums.contains_key(other) {
                    Ty::Enum(other.to_string())
                } else {
                    Ty::Struct(other.to_string())
                }
            }
        }
    }

    fn check_expr(&mut self, e: &VmExpr, env: &HashMap<String, Ty>) -> Result<Ty, String> {
        let ty = match e {
            VmExpr::Num(_, _) => Ty::Num,
            VmExpr::Str(_, _) => Ty::Str,
            VmExpr::Bool(_, _) => Ty::Bool,
            VmExpr::Ident(n, sp) => {
                if let Some(t) = env.get(n) {
                    t.clone()
                } else if let Some((ps, ret)) = self.fns.get(n) {
                    Ty::Fn(ps.clone(), Box::new(ret.clone()))
                } else if let Some((ename, vfields)) = self.enum_variants.get(n) {
                    if vfields.is_empty() {
                        Ty::Enum(ename.clone())
                    } else {
                        Ty::Fn(vfields.clone(), Box::new(Ty::Enum(ename.clone())))
                    }
                } else {
                    let hint = env
                        .keys()
                        .find(|k| k.eq_ignore_ascii_case(n) || k.starts_with(n.as_str()))
                        .map(|k| format!(" (did you mean '{}'?)", k))
                        .unwrap_or_default();
                    let msg = format!("Undefined variable '{}'{}", n, hint);
                    self.err("name.undefined", &msg, sp.clone());
                    return Err(msg);
                }
            }
            VmExpr::List(items, sp) => {
                let elem = self.fresh();
                for it in items {
                    let it_ty = self.check_expr(it, env)?;
                    self.unify(&elem, &it_ty, it.span())?;
                }
                let _ = sp;
                Ty::List(Box::new(self.resolve(&elem)))
            }
            VmExpr::MapLit(pairs, _) => {
                let kt = self.fresh();
                let mut vt: Option<Ty> = None;
                let mut hetero = false;
                for (k, v) in pairs {
                    let k_ty = self.check_expr(k, env)?;
                    let v_ty = self.check_expr(v, env)?;
                    self.unify(&kt, &k_ty, k.span())?;
                    if !hetero {
                        let rv = self.resolve(&v_ty);
                        match &vt {
                            None => vt = Some(rv),
                            Some(prev) => {
                                let rp = self.resolve(prev);
                                if std::mem::discriminant(&rp) != std::mem::discriminant(&rv) {
                                    hetero = true;
                                }
                            }
                        }
                    }
                }
                let final_v = if hetero { Ty::Any } else { vt.map(|t| self.resolve(&t)).unwrap_or_else(|| self.fresh()) };
                Ty::Map(Box::new(self.resolve(&kt)), Box::new(final_v))
            }
            VmExpr::UnaryNot(x, _) => {
                self.check_expr(x, env)?;
                Ty::Bool
            }
            VmExpr::UnaryNeg(x, sp) => {
                let t = self.check_expr(x, env)?;
                self.unify(&t, &Ty::Num, sp.clone())?;
                Ty::Num
            }
            VmExpr::TryProp(x, sp) => {
                let t = self.check_expr(x, env)?;
                let ok_t = self.fresh();
                let err_t = self.fresh();
                self.unify(&t, &Ty::Result(Box::new(ok_t.clone()), Box::new(err_t)), sp.clone())?;
                self.resolve(&ok_t)
            }
            VmExpr::Index(obj, idx, sp) => {
                let o = self.check_expr(obj, env)?;
                let i = self.check_expr(idx, env)?;
                match self.resolve(&o) {
                    Ty::List(elem) => {
                        self.unify(&i, &Ty::Num, idx.span())?;
                        *elem
                    }
                    Ty::Str => {
                        self.unify(&i, &Ty::Num, idx.span())?;
                        Ty::Str
                    }
                    Ty::Bytes => {
                        self.unify(&i, &Ty::Num, idx.span())?;
                        Ty::Num
                    }
                    Ty::Json => Ty::Json,
                    Ty::Any => Ty::Any,
                    Ty::Map(k, v) => {
                        self.unify(&i, &k, idx.span())?;
                        *v
                    }
                    Ty::Var(_) => {
                        let v = self.fresh();
                        if matches!(self.resolve(&i), Ty::Num) {
                            v
                        } else {
                            let _ = self.unify(&o, &Ty::Map(Box::new(i), Box::new(Ty::Any)), sp.clone());
                            Ty::Any
                        }
                    }
                    other => {
                        let msg = format!("Cannot index into type '{}'", other.display(self));
                        self.err("type.index", &msg, sp.clone());
                        return Err(msg);
                    }
                }
            }
            VmExpr::Field(obj, field, sp) => {
                let o = self.check_expr(obj, env)?;
                match self.resolve(&o) {
                    Ty::Struct(sname) => {
                        if let Some(fields) = self.structs.get(&sname) {
                            if let Some((_, ft)) = fields.iter().find(|(fnm, _)| fnm == field) {
                                ft.clone()
                            } else {
                                let msg = format!("Struct '{}' has no field '{}'", sname, field);
                                self.err("type.unknown_field", &msg, sp.clone());
                                return Err(msg);
                            }
                        } else {
                            self.fresh()
                        }
                    }
                    Ty::StructApp(sname, targs) => {
                        if let Some(fields) = self.structs.get(&sname).cloned() {
                            if let Some((_, ft)) = fields.iter().find(|(fnm, _)| fnm == field) {
                                if let Some(gids) = self.struct_generics.get(&sname).cloned() {
                                    let mapping: HashMap<usize, Ty> = gids.into_iter().zip(targs.into_iter()).collect();
                                    self.instantiate(ft, &mapping)
                                } else {
                                    ft.clone()
                                }
                            } else {
                                let msg = format!("Struct '{}' has no field '{}'", sname, field);
                                self.err("type.unknown_field", &msg, sp.clone());
                                return Err(msg);
                            }
                        } else {
                            self.fresh()
                        }
                    }
                    Ty::Map(_, v) => *v,
                    Ty::Json => Ty::Json,
                    Ty::Any => Ty::Any,
                    Ty::Var(_) => self.fresh(),
                    other => {
                        let msg = format!("Cannot access '.{}' on '{}'", field, other.display(self));
                        self.err("type.field", &msg, sp.clone());
                        return Err(msg);
                    }
                }
            }
            VmExpr::MethodCall(obj, method, args, sp) => {
                let o = self.check_expr(obj, env)?;
                let mut arg_tys = Vec::new();
                for a in args {
                    arg_tys.push(self.check_expr(a, env)?);
                }
                match self.resolve(&o) {
                    Ty::Json => match method.as_str() {
                        "as_str" => Ty::Str,
                        "as_num" => Ty::Num,
                        "as_bool" => Ty::Bool,
                        _ => Ty::Json,
                    },
                    Ty::Struct(sname) | Ty::StructApp(sname, _) => {
                        let mkey = format!("{}::{}", sname, method);
                        self.cur_calls.insert(mkey.clone());
                        self.cur_uncaught_calls.insert(mkey);
                        if let Some((ps, ret)) = self.methods.get(&(sname.clone(), method.clone())).cloned() {
                            if ps.len() != arg_tys.len() + 1 {
                                let msg = format!(
                                    "Method '{}.{}' expects {} arg(s), got {}",
                                    sname,
                                    method,
                                    ps.len().saturating_sub(1),
                                    arg_tys.len()
                                );
                                self.err("type.arity", &msg, sp.clone());
                                return Err(msg);
                            }
                            for (expected, actual) in ps.iter().skip(1).zip(arg_tys.iter()) {
                                self.unify(expected, actual, sp.clone())?;
                            }
                            ret
                        } else {
                            let msg = format!("Struct '{}' has no method '{}'", sname, method);
                            self.err("type.unknown_method", &msg, sp.clone());
                            return Err(msg);
                        }
                    }
                    Ty::Var(_) => self.fresh(),
                    other => {
                        let msg = format!("No method '{}' on type '{}'", method, other.display(self));
                        self.err("type.method", &msg, sp.clone());
                        return Err(msg);
                    }
                }
            }
            VmExpr::Lambda(params, body, _) => {
                let mut sub_env = env.clone();
                let mut ptys = Vec::new();
                for p in params {
                    let pt = self.fresh();
                    ptys.push(pt.clone());
                    sub_env.insert(p.clone(), pt);
                }
                let rty = self.check_expr(body, &sub_env)?;
                Ty::Fn(ptys, Box::new(rty))
            }
            VmExpr::Bin(l, op, r, sp) => {
                let lt = self.check_expr(l, env)?;
                let rt = self.check_expr(r, env)?;
                match op.as_str() {
                    "and" | "or" => Ty::Bool,
                    "==" | "!=" => {
                        self.unify(&lt, &rt, sp.clone())?;
                        Ty::Bool
                    }
                    "<" | "<=" | ">" | ">=" => {
                        let u = self.unify(&lt, &rt, sp.clone())?;
                        if !matches!(self.resolve(&u), Ty::Num | Ty::Str | Ty::Var(_) | Ty::Any) {
                            let msg = format!("Cannot compare values of type '{}'", u.display(self));
                            self.err("type.cmp", &msg, sp.clone());
                            return Err(msg);
                        }
                        Ty::Bool
                    }
                    "+" => {
                        let u = self.unify(&lt, &rt, sp.clone())?;
                        match self.resolve(&u) {
                            Ty::Num | Ty::Str | Ty::Var(_) | Ty::Any => u,
                            other => {
                                let msg = format!("Operator '+' not supported on '{}'", other.display(self));
                                self.err("type.add", &msg, sp.clone());
                                return Err(msg);
                            }
                        }
                    }
                    "-" | "*" | "/" | "%" => {
                        if matches!(self.resolve(&lt), Ty::Any) || matches!(self.resolve(&rt), Ty::Any) {
                            let msg = format!(
                                "Operator '{}' requires typed Num operands (cannot use untyped 'Any' from heterogeneous Map)",
                                op
                            );
                            self.err("type.any_arith", &msg, sp.clone());
                            return Err(msg);
                        }
                        self.unify(&lt, &Ty::Num, l.span())?;
                        self.unify(&rt, &Ty::Num, r.span())?;
                        Ty::Num
                    }
                    _ => self.fresh(),
                }
            }
            VmExpr::Call(name, args, sp) => {
                if let Some(eff) = builtin_effect(name) {
                    self.cur_effects.insert(eff.to_string());
                }
                if name == "ptr_free" {
                    if let Some(VmExpr::Ident(pname, psp)) = args.first() {
                        if self.freed_ptrs.contains(pname) {
                            let msg = format!("Double free detected on pointer '{}'", pname);
                            self.err("mem.double_free", &msg, psp.clone());
                            return Err(msg);
                        }
                        self.freed_ptrs.insert(pname.clone());
                    }
                } else {
                    for a in args {
                        if let VmExpr::Ident(pname, psp) = a {
                            if self.freed_ptrs.contains(pname) {
                                let msg = format!("Use after ptr_free detected on pointer '{}'", pname);
                                self.err("mem.use_after_free", &msg, psp.clone());
                                return Err(msg);
                            }
                        }
                    }
                }
                let mut atys = Vec::new();
                for a in args {
                    atys.push(self.check_expr(a, env)?);
                }
                if let Some(Ty::Fn(ps, ret)) = env.get(name).cloned() {
                    if ps.len() != atys.len() {
                        let msg = format!("Closure '{}' expects {} arg(s), got {}", name, ps.len(), atys.len());
                        self.err("type.arity", &msg, sp.clone());
                        return Err(msg);
                    }
                    for (p, a) in ps.iter().zip(atys.iter()) {
                        self.unify(p, a, sp.clone())?;
                    }
                    return Ok(*ret);
                }
                if let Some(fields) = self.structs.get(name).cloned() {
                    if fields.len() != atys.len() {
                        let msg = format!("Struct '{}' expects {} field(s), got {}", name, fields.len(), atys.len());
                        self.err("type.arity", &msg, sp.clone());
                        return Err(msg);
                    }
                    if let Some(gids) = self.struct_generics.get(name).cloned() {
                        let mut mapping = HashMap::new();
                        let mut inst_args = Vec::new();
                        for gid in gids {
                            let tv = self.fresh();
                            inst_args.push(tv.clone());
                            mapping.insert(gid, tv);
                        }
                        for ((_, ft), a) in fields.iter().zip(atys.iter()) {
                            let inst_ft = self.instantiate(ft, &mapping);
                            self.unify(&inst_ft, a, sp.clone())?;
                        }
                        return Ok(Ty::StructApp(name.clone(), inst_args));
                    }
                    for ((_, ft), a) in fields.iter().zip(atys.iter()) {
                        self.unify(ft, a, sp.clone())?;
                    }
                    return Ok(Ty::Struct(name.clone()));
                }
                if let Some((ename, vfields)) = self.enum_variants.get(name).cloned() {
                    if vfields.len() != atys.len() {
                        let msg = format!("Enum variant '{}::{}' expects {} arg(s), got {}", ename, name, vfields.len(), atys.len());
                        self.err("type.arity", &msg, sp.clone());
                        return Err(msg);
                    }
                    for (ft, a) in vfields.iter().zip(atys.iter()) {
                        self.unify(ft, a, sp.clone())?;
                    }
                    return Ok(Ty::Enum(ename));
                }
                if name == "throw" {
                    let tag = match args.first() {
                        Some(VmExpr::Str(s, _)) => s.split(':').next().unwrap_or("Error").trim().to_string(),
                        _ => "Error".into(),
                    };
                    self.cur_fails.insert(tag);
                }
                if let Some((ps, ret)) = self.fns.get(name).cloned() {
                    self.cur_calls.insert(name.clone());
                    self.cur_uncaught_calls.insert(name.clone());
                    if let Some(df) = self.fn_declared_fails.get(name) {
                        for e in df { self.cur_fails.insert(e.clone()); }
                    }
                    let (inst_ps, inst_ret) = if let Some(gids) = self.fn_generics.get(name).cloned() {
                        let mut m = HashMap::new();
                        for gid in gids { m.insert(gid, self.fresh()); }
                        (
                            ps.iter().map(|p| self.instantiate(p, &m)).collect::<Vec<_>>(),
                            self.instantiate(&ret, &m),
                        )
                    } else {
                        (ps, ret)
                    };
                    if inst_ps.len() != atys.len() {
                        let msg = format!("Function '{}' expects {} arg(s), got {}", name, inst_ps.len(), atys.len());
                        self.err("type.arity", &msg, sp.clone());
                        return Err(msg);
                    }
                    for (p, a) in inst_ps.iter().zip(atys.iter()) {
                        self.unify(p, a, sp.clone())?;
                    }
                    return Ok(self.resolve(&inst_ret));
                }
                self.check_builtin(name, &atys, sp.clone())?
            }
        };
        let sp = e.span();
        self.span_types.insert((sp.start, sp.end), ty.display(self));
        Ok(ty)
    }

    fn check_builtin(&mut self, name: &str, args: &[Ty], sp: Range<usize>) -> Result<Ty, String> {
        let req = |ctx: &mut TcCtx, n: usize| -> Result<(), String> {
            if args.len() < n {
                let msg = format!("Builtin '{}' expects at least {} arg(s), got {}", name, n, args.len());
                ctx.err("type.arity", &msg, sp.clone());
                Err(msg)
            } else {
                Ok(())
            }
        };
        match name {
            "throw" => {
                req(self, 1)?;
                Ok(Ty::Null)
            }
            "print" | "sleep" | "exit" => {
                if name == "sleep" || name == "exit" {
                    req(self, 1)?;
                    self.unify(&args[0], &Ty::Num, sp)?;
                }
                Ok(Ty::Null)
            }
            "str" => { req(self, 1)?; Ok(Ty::Str) }
            "num" => { req(self, 1)?; Ok(Ty::Num) }
            "len" => { req(self, 1)?; Ok(Ty::Num) }
            "push" => {
                req(self, 2)?;
                let elem = self.fresh();
                self.unify(&args[0], &Ty::List(Box::new(elem.clone())), sp.clone())?;
                self.unify(&elem, &args[1], sp)?;
                Ok(Ty::Null)
            }
            "range" => {
                req(self, 1)?;
                for a in args { self.unify(a, &Ty::Num, sp.clone())?; }
                Ok(Ty::List(Box::new(Ty::Num)))
            }
            "substr" => {
                req(self, 3)?;
                self.unify(&args[0], &Ty::Str, sp.clone())?;
                self.unify(&args[1], &Ty::Num, sp.clone())?;
                self.unify(&args[2], &Ty::Num, sp)?;
                Ok(Ty::Str)
            }
            "split" => {
                req(self, 2)?;
                self.unify(&args[0], &Ty::Str, sp.clone())?;
                self.unify(&args[1], &Ty::Str, sp)?;
                Ok(Ty::List(Box::new(Ty::Str)))
            }
            "join" => {
                if args.len() == 1 {
                    let inner = self.fresh();
                    self.unify(&args[0], &Ty::Task(Box::new(inner.clone())), sp)?;
                    Ok(self.resolve(&inner))
                } else {
                    req(self, 2)?;
                    let elem = self.fresh();
                    self.unify(&args[0], &Ty::List(Box::new(elem)), sp.clone())?;
                    self.unify(&args[1], &Ty::Str, sp)?;
                    Ok(Ty::Str)
                }
            }
            "trim" | "upper" | "lower" => {
                req(self, 1)?;
                self.unify(&args[0], &Ty::Str, sp)?;
                Ok(Ty::Str)
            }
            "replace" => {
                req(self, 3)?;
                self.unify(&args[0], &Ty::Str, sp.clone())?;
                self.unify(&args[1], &Ty::Str, sp.clone())?;
                self.unify(&args[2], &Ty::Str, sp)?;
                Ok(Ty::Str)
            }
            "starts_with" => {
                req(self, 2)?;
                self.unify(&args[0], &Ty::Str, sp.clone())?;
                self.unify(&args[1], &Ty::Str, sp)?;
                Ok(Ty::Bool)
            }
            "contains" | "has" => { req(self, 2)?; Ok(Ty::Bool) }
            "keys" => { req(self, 1)?; Ok(Ty::List(Box::new(Ty::Str))) }
            "sorted" => {
                req(self, 1)?;
                let el = self.fresh();
                self.unify(&args[0], &Ty::List(Box::new(el.clone())), sp)?;
                Ok(Ty::List(Box::new(self.resolve(&el))))
            }
            "map" => {
                req(self, 2)?;
                let a_t = self.fresh();
                let b_t = self.fresh();
                self.unify(&args[0], &Ty::List(Box::new(a_t.clone())), sp.clone())?;
                self.unify(&args[1], &Ty::Fn(vec![a_t], Box::new(b_t.clone())), sp)?;
                Ok(Ty::List(Box::new(self.resolve(&b_t))))
            }
            "filter" => {
                req(self, 2)?;
                let a_t = self.fresh();
                let ret_t = self.fresh();
                self.unify(&args[0], &Ty::List(Box::new(a_t.clone())), sp.clone())?;
                self.unify(&args[1], &Ty::Fn(vec![a_t.clone()], Box::new(ret_t)), sp)?;
                Ok(Ty::List(Box::new(self.resolve(&a_t))))
            }
            "reduce" => {
                req(self, 3)?;
                let el_t = self.fresh();
                let acc_t = args[1].clone();
                self.unify(&args[0], &Ty::List(Box::new(el_t.clone())), sp.clone())?;
                self.unify(&args[2], &Ty::Fn(vec![acc_t.clone(), el_t], Box::new(acc_t.clone())), sp)?;
                Ok(self.resolve(&acc_t))
            }
            "sqrt" | "sin" | "cos" | "abs" | "round" => {
                req(self, 1)?;
                self.unify(&args[0], &Ty::Num, sp)?;
                Ok(Ty::Num)
            }
            "min" | "max" => {
                req(self, 2)?;
                self.unify(&args[0], &Ty::Num, sp.clone())?;
                self.unify(&args[1], &Ty::Num, sp)?;
                Ok(Ty::Num)
            }
            "read_file" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Str) }
            "write_file" => { req(self, 2)?; self.unify(&args[0], &Ty::Str, sp.clone())?; Ok(Ty::Null) }
            "read_bytes" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Bytes) }
            "write_bytes" => { req(self, 2)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Null) }
            "cli_args" | "list_dir" => Ok(Ty::List(Box::new(Ty::Str))),
            "now_ms" => Ok(Ty::Num),
            "json_parse" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Json) }
            "json_stringify" => { req(self, 1)?; Ok(Ty::Str) }
            "path_join" => { req(self, 1)?; Ok(Ty::Str) }
            "path_dirname" | "path_basename" | "path_ext" | "path_normalize" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Str) }
            "fs_exists" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Bool) }
            "fs_mkdir_all" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Null) }
            "fs_read_text" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Str) }
            "fs_write_text" => { req(self, 2)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Null) }
            "fs_list_dir" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::List(Box::new(Ty::Str))) }
            "str_trim" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Str) }
            "str_starts_with" | "str_ends_with" | "str_contains" => { req(self, 2)?; self.unify(&args[0], &Ty::Str, sp.clone())?; self.unify(&args[1], &Ty::Str, sp)?; Ok(Ty::Bool) }
            "str_replace" => { req(self, 3)?; self.unify(&args[0], &Ty::Str, sp.clone())?; self.unify(&args[1], &Ty::Str, sp.clone())?; self.unify(&args[2], &Ty::Str, sp)?; Ok(Ty::Str) }
            "unit_convert" => { req(self, 3)?; self.unify(&args[0], &Ty::Num, sp.clone())?; self.unify(&args[1], &Ty::Str, sp.clone())?; self.unify(&args[2], &Ty::Str, sp)?; Ok(Ty::Num) }
            "unit_area_rect" => { req(self, 3)?; self.unify(&args[0], &Ty::Num, sp.clone())?; self.unify(&args[1], &Ty::Num, sp.clone())?; self.unify(&args[2], &Ty::Str, sp)?; Ok(Ty::Num) }
            "unit_volume_box" => { req(self, 4)?; self.unify(&args[0], &Ty::Num, sp.clone())?; self.unify(&args[1], &Ty::Num, sp.clone())?; self.unify(&args[2], &Ty::Num, sp.clone())?; self.unify(&args[3], &Ty::Str, sp)?; Ok(Ty::Num) }
            "http_get" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Str) }
            "http_post" => { req(self, 2)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Str) }
            "http_serve" => { req(self, 2)?; Ok(Ty::Null) }
            "tcp_send" => { req(self, 2)?; Ok(Ty::Str) }
            "udp_bind" => { req(self, 1)?; Ok(Ty::Handle) }
            "udp_send" => { req(self, 3)?; Ok(Ty::Null) }
            "udp_recv" => { req(self, 1)?; Ok(Ty::Str) }
            "ws_connect" => { req(self, 1)?; Ok(Ty::Handle) }
            "ws_send" => { req(self, 2)?; Ok(Ty::Null) }
            "ws_recv" => { req(self, 1)?; Ok(Ty::Str) }
            "sql_open" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Handle) }
            "sql_exec" => { req(self, 2)?; self.unify(&args[0], &Ty::Handle, sp)?; Ok(Ty::Num) }
            "sql_query" => { req(self, 2)?; self.unify(&args[0], &Ty::Handle, sp)?; Ok(Ty::List(Box::new(Ty::Json))) }
            "regex_match" => { req(self, 2)?; Ok(Ty::Bool) }
            "regex_find_all" => { req(self, 2)?; Ok(Ty::List(Box::new(Ty::Str))) }
            "regex_replace" => { req(self, 3)?; Ok(Ty::Str) }
            "sha256" | "hmac_sha256" | "base64_encode" => { req(self, 1)?; Ok(Ty::Str) }
            "base64_decode" => { req(self, 1)?; Ok(Ty::Bytes) }
            "gzip_compress" => { req(self, 1)?; Ok(Ty::Bytes) }
            "gzip_decompress" => { req(self, 1)?; Ok(Ty::Bytes) }
            "zip_create" | "zip_extract" => { req(self, 2)?; Ok(Ty::Null) }
            "img_load" => { req(self, 1)?; Ok(Ty::Handle) }
            "img_new" => { req(self, 2)?; Ok(Ty::Handle) }
            "img_set_pixel" | "img_save" => { req(self, 2)?; Ok(Ty::Null) }
            "img_get_pixel" => { req(self, 3)?; Ok(Ty::Str) }
            "img_resize" => { req(self, 3)?; Ok(Ty::Handle) }
            "ok" => { req(self, 1)?; Ok(Ty::Result(Box::new(args[0].clone()), Box::new(self.fresh()))) }
            "err" => { req(self, 1)?; Ok(Ty::Result(Box::new(self.fresh()), Box::new(args[0].clone()))) }
            "is_ok" | "is_some" => { req(self, 1)?; Ok(Ty::Bool) }
            "unwrap" => { req(self, 1)?; Ok(self.fresh()) }
            "some" => { req(self, 1)?; Ok(Ty::Option(Box::new(args[0].clone()))) }
            "none" => Ok(Ty::Option(Box::new(self.fresh()))),
            "spawn" => { req(self, 1)?; Ok(Ty::Task(Box::new(self.fresh()))) }
            "chan" => Ok(Ty::Chan(Box::new(self.fresh()))),
            "chan_send" => {
                req(self, 2)?;
                let inner = self.fresh();
                self.unify(&args[0], &Ty::Chan(Box::new(inner.clone())), sp.clone())?;
                self.unify(&inner, &args[1], sp)?;
                Ok(Ty::Null)
            }
            "chan_recv" => {
                req(self, 1)?;
                let inner = self.fresh();
                self.unify(&args[0], &Ty::Chan(Box::new(inner.clone())), sp)?;
                Ok(self.resolve(&inner))
            }
            "mutex" => { req(self, 1)?; Ok(Ty::Mutex(Box::new(args[0].clone()))) }
            "mutex_get" => {
                req(self, 1)?;
                let inner = self.fresh();
                self.unify(&args[0], &Ty::Mutex(Box::new(inner.clone())), sp)?;
                Ok(self.resolve(&inner))
            }
            "mutex_set" => {
                req(self, 2)?;
                let inner = self.fresh();
                self.unify(&args[0], &Ty::Mutex(Box::new(inner.clone())), sp.clone())?;
                self.unify(&inner, &args[1], sp)?;
                Ok(Ty::Null)
            }
            "ffi_open" => { req(self, 1)?; self.unify(&args[0], &Ty::Str, sp)?; Ok(Ty::Handle) }
            "ffi_call" => { req(self, 4)?; Ok(Ty::Num) }
            "ptr_alloc" => { req(self, 1)?; self.unify(&args[0], &Ty::Num, sp)?; Ok(Ty::Ptr) }
            "ptr_read_u8" | "ptr_read_i32" | "ptr_read_f64" => { req(self, 2)?; self.unify(&args[0], &Ty::Ptr, sp)?; Ok(Ty::Num) }
            "ptr_write_u8" | "ptr_write_i32" | "ptr_write_f64" => { req(self, 3)?; self.unify(&args[0], &Ty::Ptr, sp)?; Ok(Ty::Null) }
            "ptr_free" => { req(self, 1)?; self.unify(&args[0], &Ty::Ptr, sp)?; Ok(Ty::Null) }
            "win_open" => { req(self, 3)?; Ok(Ty::Handle) }
            "win_poll" => { req(self, 1)?; Ok(Ty::Bool) }
            "win_clear" | "win_rect" | "win_line" | "win_circle" | "win_present" => { req(self, 1)?; Ok(Ty::Null) }
            "key_down" => { req(self, 2)?; Ok(Ty::Bool) }
            "mouse_pos" => { req(self, 1)?; Ok(Ty::List(Box::new(Ty::Num))) }
            "gpu_compile" => { req(self, 2)?; Ok(Ty::Handle) }
            "gpu_buffer" => { req(self, 1)?; Ok(Ty::Handle) }
            "gpu_read" => { req(self, 1)?; Ok(Ty::List(Box::new(Ty::Num))) }
            "gpu_dispatch" => { req(self, 5)?; Ok(Ty::Null) }
            "exec" => { req(self, 1)?; Ok(Ty::Map(Box::new(Ty::Str), Box::new(Ty::Any))) }
            "env_get" => { req(self, 1)?; Ok(Ty::Str) }
            "env_set" | "mkdir" | "rm" => { req(self, 1)?; Ok(Ty::Null) }
            "path_exists" => { req(self, 1)?; Ok(Ty::Bool) }
            "compile_arch" | "arch_build" => { req(self, 1)?; Ok(Ty::Map(Box::new(Ty::Str), Box::new(Ty::Any))) }
            "arch_new" => { req(self, 3)?; Ok(Ty::Handle) }
            "arch_room" | "arch_wall" | "arch_door" | "arch_window" => { req(self, 2)?; Ok(Ty::Null) }
            _ => {
                let msg = format!("Undefined function '{}'", name);
                self.err("name.undefined_fn", &msg, sp);
                Err(msg)
            }
        }
    }

    fn check_block(
        &mut self,
        stmts: &[VmStmt],
        env: &mut HashMap<String, Ty>,
        ret_ty: Option<&Ty>,
        in_loop: usize,
    ) -> Result<(), String> {
        for s in stmts {
            match s {
                VmStmt::FnDef(_, _, _, _, _, _)
                | VmStmt::StructDef(_, _, _, _, _)
                | VmStmt::EnumDef(_, _, _)
                | VmStmt::TraitDef(_, _, _)
                | VmStmt::ImplBlock(_, _, _, _)
                | VmStmt::UseMod(_, _) => {}
                VmStmt::Match(scrut, arms, sp) => {
                    let raw_st = self.check_expr(scrut, env)?;
                    let st = self.resolve(&raw_st);
                    let enum_name = match &st {
                        Ty::Enum(e) => Some(e.clone()),
                        _ => None,
                    };
                    let mut covered = HashSet::new();
                    let mut has_wild = false;
                    for (pat, binds, body) in arms {
                        let mut arm_env = env.clone();
                        if pat == "_" {
                            has_wild = true;
                        } else if let Some(ref ename) = enum_name {
                            let variants = self.enums.get(ename).cloned().unwrap_or_default();
                            if let Some((_, vfields)) = variants.iter().find(|(vn, _)| vn == pat) {
                                if binds.len() != vfields.len() {
                                    let msg = format!("Match arm '{}::{}' expects {} binding(s), got {}", ename, pat, vfields.len(), binds.len());
                                    self.err("type.arity", &msg, sp.clone());
                                    return Err(msg);
                                }
                                for (b, vt) in binds.iter().zip(vfields.iter()) {
                                    arm_env.insert(b.clone(), vt.clone());
                                }
                                covered.insert(pat.clone());
                            } else {
                                let msg = format!("Unknown variant '{}' for enum '{}'", pat, ename);
                                self.err("type.unknown_variant", &msg, sp.clone());
                                return Err(msg);
                            }
                        } else {
                            for b in binds {
                                arm_env.insert(b.clone(), self.fresh());
                            }
                        }
                        self.check_block(body, &mut arm_env, ret_ty, in_loop)?;
                    }
                    if let Some(ref ename) = enum_name {
                        if !has_wild {
                            let missing: Vec<String> = self
                                .enums
                                .get(ename)
                                .cloned()
                                .unwrap_or_default()
                                .into_iter()
                                .map(|(vn, _)| vn)
                                .filter(|vn| !covered.contains(vn))
                                .collect();
                            if !missing.is_empty() {
                                let msg = format!("Non-exhaustive match on enum '{}': missing variant(s) {}", ename, missing.join(", "));
                                self.err("type.non_exhaustive_match", &msg, sp.clone());
                                return Err(msg);
                            }
                        }
                    }
                }
                VmStmt::Let(name, ann, expr, sp) => {
                    let et = self.check_expr(expr, env)?;
                    let bound = if let Some(tname) = ann {
                        let expected = self.parse_ty_name(tname);
                        self.unify(&expected, &et, sp.clone())?
                    } else {
                        et
                    };
                    self.freed_ptrs.remove(name);
                    env.insert(name.clone(), bound);
                }
                VmStmt::Assign(name, expr, sp) => {
                    let et = self.check_expr(expr, env)?;
                    if let Some(prev) = env.get(name).cloned() {
                        self.unify(&prev, &et, sp.clone())?;
                    } else {
                        env.insert(name.clone(), et);
                    }
                    self.freed_ptrs.remove(name);
                }
                VmStmt::IndexAssign(name, idx, expr, sp) => {
                    let it = self.check_expr(idx, env)?;
                    let vt = self.check_expr(expr, env)?;
                    if let Some(target) = env.get(name).cloned() {
                        match self.resolve(&target) {
                            Ty::List(el) => {
                                self.unify(&it, &Ty::Num, idx.span())?;
                                self.unify(&el, &vt, sp.clone())?;
                            }
                            Ty::Map(k, v) => {
                                self.unify(&k, &it, idx.span())?;
                                self.unify(&v, &vt, sp.clone())?;
                            }
                            _ => {}
                        }
                    }
                }
                VmStmt::ExprStmt(e, _) => {
                    self.check_expr(e, env)?;
                }
                VmStmt::Return(e, sp) => {
                    let rt = match e {
                        Some(ex) => self.check_expr(ex, env)?,
                        None => Ty::Null,
                    };
                    if let Some(expected) = ret_ty {
                        self.unify(expected, &rt, sp.clone())?;
                    }
                }
                VmStmt::Break(sp) | VmStmt::Continue(sp) => {
                    if in_loop == 0 {
                        let msg = "'break'/'continue' used outside of a loop".to_string();
                        self.err("control.loop", &msg, sp.clone());
                        return Err(msg);
                    }
                }
                VmStmt::If(cond, tb, eb, _) => {
                    self.check_expr(cond, env)?;
                    let base_freed = self.freed_ptrs.clone();
                    let mut t_env = env.clone();
                    self.freed_ptrs = base_freed.clone();
                    self.check_block(tb, &mut t_env, ret_ty, in_loop)?;
                    let t_freed = self.freed_ptrs.clone();
                    let mut e_env = env.clone();
                    self.freed_ptrs = base_freed;
                    self.check_block(eb, &mut e_env, ret_ty, in_loop)?;
                    let e_freed = self.freed_ptrs.clone();
                    // Union freed pointers conservatively across branches
                    self.freed_ptrs = t_freed.union(&e_freed).cloned().collect();
                    // Propagate shared variable bindings updated in either branch
                    for (k, v) in t_env {
                        if env.contains_key(&k) {
                            env.insert(k, v);
                        }
                    }
                    for (k, v) in e_env {
                        if env.contains_key(&k) && !matches!(self.resolve(&env[&k]), Ty::Var(_)) {
                            let _ = self.unify(&env[&k].clone(), &v, cond.span());
                        } else if env.contains_key(&k) {
                            env.insert(k, v);
                        }
                    }
                }
                VmStmt::While(cond, body, sp) => {
                    self.check_expr(cond, env)?;
                    let pre_freed = self.freed_ptrs.clone();
                    let mut b_env = env.clone();
                    self.check_block(body, &mut b_env, ret_ty, in_loop + 1)?;
                    let newly_freed: Vec<String> = self.freed_ptrs.difference(&pre_freed).cloned().collect();
                    for fp in newly_freed {
                        if env.contains_key(&fp) {
                            let msg = format!("Potential double free on pointer '{}' inside loop", fp);
                            self.err("mem.loop_double_free", &msg, sp.clone());
                            return Err(msg);
                        }
                    }
                }
                VmStmt::For(var, iter, body, sp) => {
                    let it_ty = self.check_expr(iter, env)?;
                    let elem = self.fresh();
                    self.unify(&it_ty, &Ty::List(Box::new(elem.clone())), sp.clone())?;
                    let pre_freed = self.freed_ptrs.clone();
                    let mut b_env = env.clone();
                    b_env.insert(var.clone(), self.resolve(&elem));
                    self.check_block(body, &mut b_env, ret_ty, in_loop + 1)?;
                    let newly_freed: Vec<String> = self.freed_ptrs.difference(&pre_freed).cloned().collect();
                    for fp in newly_freed {
                        if env.contains_key(&fp) {
                            let msg = format!("Potential double free on pointer '{}' inside loop", fp);
                            self.err("mem.loop_double_free", &msg, sp.clone());
                            return Err(msg);
                        }
                    }
                }
                VmStmt::TryCatch(tb, err_var, cb, _) => {
                    let saved_fails = self.cur_fails.clone();
                    let saved_uncaught = self.cur_uncaught_calls.clone();
                    let mut t_env = env.clone();
                    self.check_block(tb, &mut t_env, ret_ty, in_loop)?;
                    self.cur_fails = saved_fails;
                    self.cur_uncaught_calls = saved_uncaught;
                    let mut c_env = env.clone();
                    c_env.insert(err_var.clone(), Ty::Str);
                    self.check_block(cb, &mut c_env, ret_ty, in_loop)?;
                }
                VmStmt::Verify(_, var, start_e, end_e, step_e, body, _) => {
                    let st = self.check_expr(start_e, env)?;
                    let et = self.check_expr(end_e, env)?;
                    self.unify(&st, &Ty::Num, start_e.span())?;
                    self.unify(&et, &Ty::Num, end_e.span())?;
                    if let Some(se) = step_e {
                        let spt = self.check_expr(se, env)?;
                        self.unify(&spt, &Ty::Num, se.span())?;
                    }
                    let mut b_env = env.clone();
                    b_env.insert(var.clone(), Ty::Num);
                    self.check_block(body, &mut b_env, ret_ty, in_loop)?;
                }
            }
        }
        Ok(())
    }
}

/// Runs strict Hindley-Milner + dimensional type inference over all functions, structs, traits, and statements.
pub fn check_program(stmts: &[VmStmt], file: &str, src: &str) -> Result<HashMap<(usize, usize), String>, String> {
    check_program_diag(stmts, file, src).map_err(|d| d.message)
}

pub fn check_program_diag(stmts: &[VmStmt], file: &str, src: &str) -> Result<HashMap<(usize, usize), String>, Diagnostic> {
    let mut ctx = TcCtx::new(file, src);
    match check_program_inner(&mut ctx, stmts) {
        Ok(()) => Ok(ctx.span_types),
        Err(msg) => Err(ctx.last_diag.unwrap_or(Diagnostic {
            code: "type.error".into(),
            message: msg,
            span: 0..0,
        })),
    }
}

fn check_program_inner(ctx: &mut TcCtx, stmts: &[VmStmt]) -> Result<(), String> {
    let mut fns_to_check = Vec::new();
    let mut methods_to_check = Vec::new();

    // Pass 1: Register all structs, traits, function signatures, and impl methods
    for s in stmts {
        match s {
            VmStmt::StructDef(name, generics, fields, derives, _) => {
                let mut gmap: HashMap<String, Ty> = HashMap::new();
                let mut gids = Vec::new();
                for g in generics {
                    let tv = ctx.fresh();
                    if let Ty::Var(id) = tv { gids.push(id); }
                    gmap.insert(g.clone(), tv);
                }
                if !gids.is_empty() {
                    ctx.struct_generics.insert(name.clone(), gids);
                }
                let fs = fields
                    .iter()
                    .map(|(fnm, ann)| {
                        let t = ann
                            .as_deref()
                            .map(|a| gmap.get(a).cloned().unwrap_or_else(|| ctx.parse_ty_name(a)))
                            .unwrap_or_else(|| ctx.fresh());
                        (fnm.clone(), t)
                    })
                    .collect();
                ctx.structs.insert(name.clone(), fs);
                for d in derives {
                    match d.as_str() {
                        "Show" => {
                            ctx.methods.insert((name.clone(), "show".into()), (vec![Ty::Struct(name.clone())], Ty::Str));
                        }
                        "Eq" => {
                            ctx.methods.insert(
                                (name.clone(), "eq".into()),
                                (vec![Ty::Struct(name.clone()), Ty::Struct(name.clone())], Ty::Bool),
                            );
                        }
                        "Json" => {
                            ctx.methods.insert((name.clone(), "to_json".into()), (vec![Ty::Struct(name.clone())], Ty::Str));
                        }
                        _ => {}
                    }
                }
            }
            VmStmt::EnumDef(ename, variants, _) => {
                let mut vlist = Vec::new();
                for (vname, vfields) in variants {
                    let ftys: Vec<Ty> = vfields
                        .iter()
                        .map(|(_, ann)| ann.as_deref().map(|a| ctx.parse_ty_name(a)).unwrap_or_else(|| ctx.fresh()))
                        .collect();
                    ctx.enum_variants.insert(vname.clone(), (ename.clone(), ftys.clone()));
                    vlist.push((vname.clone(), ftys));
                }
                ctx.enums.insert(ename.clone(), vlist);
            }
            VmStmt::TraitDef(name, reqs, _) => {
                ctx.traits.insert(name.clone(), reqs.clone());
            }
            VmStmt::FnDef(name, params, ret_ann, meta, body, sp) => {
                let mut gmap: HashMap<String, Ty> = HashMap::new();
                let mut gids = Vec::new();
                for g in &meta.generics {
                    let tv = ctx.fresh();
                    if let Ty::Var(id) = tv { gids.push(id); }
                    gmap.insert(g.clone(), tv);
                }
                if !gids.is_empty() {
                    ctx.fn_generics.insert(name.clone(), gids);
                }
                let ps: Vec<Ty> = params
                    .iter()
                    .map(|(_, ann)| match ann.as_deref() {
                        Some(a) => gmap.get(a).cloned().unwrap_or_else(|| ctx.parse_ty_name(a)),
                        None => ctx.fresh(),
                    })
                    .collect();
                let rt = match ret_ann.as_deref() {
                    Some(a) => gmap.get(a).cloned().unwrap_or_else(|| ctx.parse_ty_name(a)),
                    None => ctx.fresh(),
                };
                if let Some(ref fs) = meta.fails {
                    ctx.fn_declared_fails.insert(name.clone(), fs.iter().cloned().collect());
                }
                ctx.fns.insert(name.clone(), (ps.clone(), rt.clone()));
                fns_to_check.push((name.clone(), params.clone(), ps, rt, meta.clone(), body.clone(), sp.clone()));
            }
            VmStmt::ImplBlock(sname, trait_opt, ms, sp) => {
                if let Some(tname) = trait_opt {
                    let Some(reqs) = ctx.traits.get(tname).cloned() else {
                        let msg = format!("Unknown trait '{}'", tname);
                        ctx.err("type.unknown_trait", &msg, sp.clone());
                        return Err(msg);
                    };
                    for (req_m, req_arity) in reqs {
                        let found = ms.iter().find(|(m, ps, _, _)| m == &req_m && ps.len() == req_arity);
                        if found.is_none() {
                            let msg = format!("Struct '{}' missing trait method '{}' (arity {}) for '{}'", sname, req_m, req_arity, tname);
                            ctx.err("type.trait_missing", &msg, sp.clone());
                            return Err(msg);
                        }
                    }
                }
                for (mname, params, ret_ann, body) in ms {
                    let mut ps = Vec::new();
                    for (idx, (_, ann)) in params.iter().enumerate() {
                        if idx == 0 {
                            ps.push(Ty::Struct(sname.clone()));
                        } else {
                            ps.push(ann.as_deref().map(|a| ctx.parse_ty_name(a)).unwrap_or_else(|| ctx.fresh()));
                        }
                    }
                    let rt = ret_ann.as_deref().map(|a| ctx.parse_ty_name(a)).unwrap_or_else(|| ctx.fresh());
                    ctx.methods.insert((sname.clone(), mname.clone()), (ps.clone(), rt.clone()));
                    methods_to_check.push((sname.clone(), mname.clone(), params.clone(), ps, rt, body.clone()));
                }
            }
            _ => {}
        }
    }

    // Pass 2: Infer & verify every function and method body (plus contracts, effects, fails, ptr safety)
    let mut declared_needs: Vec<(String, HashSet<String>, Range<usize>)> = Vec::new();
    let mut declared_fails_list: Vec<(String, HashSet<String>, Range<usize>)> = Vec::new();
    for (name, params, ps, rt, meta, body, sp) in fns_to_check {
        let mut env = HashMap::new();
        for ((pnm, _), pt) in params.iter().zip(ps.iter()) {
            env.insert(pnm.clone(), pt.clone());
        }
        ctx.cur_effects.clear();
        ctx.cur_fails.clear();
        ctx.cur_calls.clear();
        ctx.cur_uncaught_calls.clear();
        ctx.freed_ptrs.clear();
        for req_e in &meta.requires {
            let t = ctx.check_expr(req_e, &mut env)?;
            ctx.unify(&t, &Ty::Bool, req_e.span())?;
        }
        ctx.check_block(&body, &mut env, Some(&rt), 0)?;
        if !meta.ensures.is_empty() {
            let mut ens_env = env.clone();
            ens_env.insert("result".into(), ctx.resolve(&rt));
            for ens_e in &meta.ensures {
                let t = ctx.check_expr(ens_e, &mut ens_env)?;
                ctx.unify(&t, &Ty::Bool, ens_e.span())?;
            }
        }
        ctx.fn_effects.insert(name.clone(), ctx.cur_effects.clone());
        ctx.fn_fails.insert(name.clone(), ctx.cur_fails.clone());
        ctx.fn_calls.insert(name.clone(), ctx.cur_calls.clone());
        ctx.fn_uncaught_calls.insert(name.clone(), ctx.cur_uncaught_calls.clone());
        if let Some(needs) = meta.needs {
            let allowed: HashSet<String> = needs.into_iter().collect();
            declared_needs.push((name.clone(), allowed, sp.clone()));
        }
        if let Some(fails) = meta.fails {
            let allowed: HashSet<String> = fails.into_iter().collect();
            declared_fails_list.push((name, allowed, sp));
        }
    }

    for (sname, mname, params, ps, rt, body) in methods_to_check {
        let mut env = HashMap::new();
        for ((pnm, _), pt) in params.iter().zip(ps.iter()) {
            env.insert(pnm.clone(), pt.clone());
        }
        ctx.cur_effects.clear();
        ctx.cur_fails.clear();
        ctx.cur_calls.clear();
        ctx.cur_uncaught_calls.clear();
        ctx.freed_ptrs.clear();
        ctx.check_block(&body, &mut env, Some(&rt), 0)?;
        let mkey = format!("{}::{}", sname, mname);
        ctx.fn_effects.insert(mkey.clone(), ctx.cur_effects.clone());
        ctx.fn_fails.insert(mkey.clone(), ctx.cur_fails.clone());
        ctx.fn_calls.insert(mkey.clone(), ctx.cur_calls.clone());
        ctx.fn_uncaught_calls.insert(mkey, ctx.cur_uncaught_calls.clone());
    }

    // Transitive effect (all calls) & failure (uncaught calls only) propagation
    let mut changed = true;
    while changed {
        changed = false;
        let keys: Vec<String> = ctx.fn_calls.keys().cloned().collect();
        for f in keys {
            let callees: Vec<String> = ctx.fn_calls.get(&f).cloned().unwrap_or_default().into_iter().collect();
            for c in callees {
                if let Some(ceffs) = ctx.fn_effects.get(&c).cloned() {
                    let fe = ctx.fn_effects.entry(f.clone()).or_default();
                    for ef in ceffs {
                        if fe.insert(ef) {
                            changed = true;
                        }
                    }
                }
            }
            let ucallees: Vec<String> = ctx.fn_uncaught_calls.get(&f).cloned().unwrap_or_default().into_iter().collect();
            for c in ucallees {
                if let Some(cfails) = ctx.fn_fails.get(&c).cloned() {
                    let ff = ctx.fn_fails.entry(f.clone()).or_default();
                    for er in cfails {
                        if ff.insert(er) {
                            changed = true;
                        }
                    }
                }
            }
        }
    }
    for (fname, allowed, sp) in declared_needs {
        if let Some(used) = ctx.fn_effects.get(&fname) {
            let mut undeclared: Vec<String> = used.iter().filter(|e| !allowed.contains(*e)).cloned().collect();
            undeclared.sort();
            if let Some(first) = undeclared.first() {
                let msg = format!(
                    "Function '{}' uses undeclared effect '{}' (declare `needs {{ {} }}`)",
                    fname,
                    first,
                    undeclared.join(", ")
                );
                ctx.err("effect.undeclared", &msg, sp);
                return Err(msg);
            }
        }
    }
    for (fname, allowed, sp) in declared_fails_list {
        if let Some(used) = ctx.fn_fails.get(&fname) {
            let mut undeclared: Vec<String> = used.iter().filter(|e| !allowed.contains(*e)).cloned().collect();
            undeclared.sort();
            if let Some(first) = undeclared.first() {
                let msg = format!(
                    "Function '{}' can fail with undeclared error '{}' (declare `fails {{ {} }}`)",
                    fname,
                    first,
                    undeclared.join(", ")
                );
                ctx.err("fail.undeclared", &msg, sp);
                return Err(msg);
            }
        }
    }

    // Pass 3: Check top-level script body
    ctx.freed_ptrs.clear();
    let mut top_env = HashMap::new();
    ctx.check_block(stmts, &mut top_env, None, 0)?;

    Ok(())
}
