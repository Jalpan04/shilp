use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Clone)]
pub enum Value {
    Num(f64),
    Str(String),
    Bool(bool),
    Bytes(Rc<RefCell<Vec<u8>>>),
    Json(serde_json::Value),
    List(Rc<RefCell<Vec<Value>>>),
    Map(Rc<RefCell<HashMap<String, Value>>>),
    Closure(Vec<String>, Vec<VmStmt>, HashMap<String, Value>),
    ResultOk(Box<Value>),
    ResultErr(Box<Value>),
    OptionSome(Box<Value>),
    OptionNone,
    Task(Arc<Mutex<Option<JoinHandle<Result<Value, String>>>>>),
    Chan(Arc<Mutex<mpsc::Receiver<Value>>>, mpsc::Sender<Value>),
    MutexVal(Arc<Mutex<Value>>),
    Handle(u64),
    Ptr(usize),
    Null,
}

// Send wrapper for cross-thread spawn/channel values where needed
unsafe impl Send for Value {}

impl Value {
    pub fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Num(n) => *n != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::Bytes(b) => !b.borrow().is_empty(),
            Value::Json(j) => match j {
                serde_json::Value::Null => false,
                serde_json::Value::Bool(b) => *b,
                serde_json::Value::Number(n) => n.as_f64().unwrap_or(0.0) != 0.0,
                serde_json::Value::String(s) => !s.is_empty(),
                serde_json::Value::Array(a) => !a.is_empty(),
                serde_json::Value::Object(o) => !o.is_empty(),
            },
            Value::List(l) => !l.borrow().is_empty(),
            Value::Map(m) => !m.borrow().is_empty(),
            Value::Closure(_, _, _) | Value::Handle(_) | Value::Ptr(_) | Value::Task(_) | Value::Chan(_, _) | Value::MutexVal(_) => true,
            Value::ResultOk(_) | Value::OptionSome(_) => true,
            Value::ResultErr(_) | Value::OptionNone | Value::Null => false,
        }
    }

    pub fn display(&self) -> String {
        match self {
            Value::Num(n) => {
                if (n - n.round()).abs() < 1e-9 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{}", n)
                }
            }
            Value::Str(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Bytes(b) => format!("<bytes len={}>", b.borrow().len()),
            Value::Json(j) => match j {
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Null => "null".into(),
                other => other.to_string(),
            },
            Value::List(l) => format!(
                "[{}]",
                l.borrow().iter().map(|v| v.display()).collect::<Vec<_>>().join(", ")
            ),
            Value::Map(m) => {
                let b = m.borrow();
                if let Some(t) = b.get("_type") {
                    let mut fields: Vec<String> = b
                        .iter()
                        .filter(|(k, _)| k.as_str() != "_type")
                        .map(|(k, v)| format!("{}={}", k, v.display()))
                        .collect();
                    fields.sort();
                    format!("{}({})", t.display(), fields.join(", "))
                } else {
                    "<map>".into()
                }
            }
            Value::Closure(_, _, _) => "<fn>".into(),
            Value::ResultOk(v) => format!("Ok({})", v.display()),
            Value::ResultErr(e) => format!("Err({})", e.display()),
            Value::OptionSome(v) => format!("Some({})", v.display()),
            Value::OptionNone => "None".into(),
            Value::Task(_) => "<task>".into(),
            Value::Chan(_, _) => "<chan>".into(),
            Value::MutexVal(_) => "<mutex>".into(),
            Value::Handle(id) => format!("<handle #{}>", id),
            Value::Ptr(addr) => format!("0x{:x}", addr),
            Value::Null => "null".into(),
        }
    }
}

#[derive(Clone)]
pub enum VmExpr {
    Num(f64, Range<usize>),
    Str(String, Range<usize>),
    Bool(bool, Range<usize>),
    Ident(String, Range<usize>),
    List(Vec<VmExpr>, Range<usize>),
    MapLit(Vec<(VmExpr, VmExpr)>, Range<usize>),
    Index(Box<VmExpr>, Box<VmExpr>, Range<usize>),
    Field(Box<VmExpr>, String, Range<usize>),
    MethodCall(Box<VmExpr>, String, Vec<VmExpr>, Range<usize>),
    Call(String, Vec<VmExpr>, Range<usize>),
    Lambda(Vec<String>, Box<VmExpr>, Range<usize>),
    UnaryNot(Box<VmExpr>, Range<usize>),
    UnaryNeg(Box<VmExpr>, Range<usize>),
    TryProp(Box<VmExpr>, Range<usize>),
    Bin(Box<VmExpr>, String, Box<VmExpr>, Range<usize>),
}

impl VmExpr {
    pub fn span(&self) -> Range<usize> {
        match self {
            VmExpr::Num(_, s)
            | VmExpr::Str(_, s)
            | VmExpr::Bool(_, s)
            | VmExpr::Ident(_, s)
            | VmExpr::List(_, s)
            | VmExpr::MapLit(_, s)
            | VmExpr::Index(_, _, s)
            | VmExpr::Field(_, _, s)
            | VmExpr::MethodCall(_, _, _, s)
            | VmExpr::Call(_, _, s)
            | VmExpr::Lambda(_, _, s)
            | VmExpr::UnaryNot(_, s)
            | VmExpr::UnaryNeg(_, s)
            | VmExpr::TryProp(_, s)
            | VmExpr::Bin(_, _, _, s) => s.clone(),
        }
    }
}

#[derive(Clone, Default)]
pub struct FnMeta {
    pub generics: Vec<String>,
    pub needs: Option<Vec<String>>,
    pub fails: Option<Vec<String>>,
    pub requires: Vec<VmExpr>,
    pub ensures: Vec<VmExpr>,
}

#[allow(dead_code)]
#[derive(Clone)]
pub enum VmStmt {
    Let(String, Option<String>, VmExpr, Range<usize>),
    Assign(String, VmExpr, Range<usize>),
    IndexAssign(String, VmExpr, VmExpr, Range<usize>),
    ExprStmt(VmExpr, Range<usize>),
    Return(Option<VmExpr>, Range<usize>),
    Break(Range<usize>),
    Continue(Range<usize>),
    If(VmExpr, Vec<VmStmt>, Vec<VmStmt>, Range<usize>),
    While(VmExpr, Vec<VmStmt>, Range<usize>),
    For(String, VmExpr, Vec<VmStmt>, Range<usize>),
    FnDef(String, Vec<(String, Option<String>)>, Option<String>, FnMeta, Vec<VmStmt>, Range<usize>),
    StructDef(String, Vec<String>, Vec<(String, Option<String>)>, Vec<String>, Range<usize>),
    EnumDef(String, Vec<(String, Vec<(String, Option<String>)>)>, Range<usize>),
    Match(VmExpr, Vec<(String, Vec<String>, Vec<VmStmt>)>, Range<usize>),
    TraitDef(String, Vec<(String, usize)>, Range<usize>),
    ImplBlock(String, Option<String>, Vec<(String, Vec<(String, Option<String>)>, Option<String>, Vec<VmStmt>)>, Range<usize>),
    UseMod(Vec<String>, Range<usize>),
    TryCatch(Vec<VmStmt>, String, Vec<VmStmt>, Range<usize>),
    Verify(String, String, VmExpr, VmExpr, Option<VmExpr>, Vec<VmStmt>, Range<usize>),
}

#[allow(dead_code)]
impl VmStmt {
    pub fn span(&self) -> Range<usize> {
        match self {
            VmStmt::Let(_, _, _, s)
            | VmStmt::Assign(_, _, s)
            | VmStmt::IndexAssign(_, _, _, s)
            | VmStmt::ExprStmt(_, s)
            | VmStmt::Return(_, s)
            | VmStmt::Break(s)
            | VmStmt::Continue(s)
            | VmStmt::If(_, _, _, s)
            | VmStmt::While(_, _, s)
            | VmStmt::For(_, _, _, s)
            | VmStmt::FnDef(_, _, _, _, _, s)
            | VmStmt::StructDef(_, _, _, _, s)
            | VmStmt::EnumDef(_, _, s)
            | VmStmt::Match(_, _, s)
            | VmStmt::TraitDef(_, _, s)
            | VmStmt::ImplBlock(_, _, _, s)
            | VmStmt::UseMod(_, s)
            | VmStmt::TryCatch(_, _, _, s)
            | VmStmt::Verify(_, _, _, _, _, _, s) => s.clone(),
        }
    }
}
