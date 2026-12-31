use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dim {
    Scalar,
    Length,
    Area,
    Volume,
    Angle,
    Force,
    Pressure,
    Mass,
    Density,
    Moment,
    LinearLoad,
    Temperature,
    Energy,
    Power,
    Currency,
}

#[derive(Debug, Clone, Copy)]
pub struct Quantity {
    pub val: f64,
    pub dim: Dim,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinOp {
    Add, Sub, Mul, Div,
}

#[derive(Debug, Clone)]
pub enum Expr {
    UnitLit { num: f64, unit: String, span: Range<usize> },
    NumLit { num: f64, span: Range<usize> },
    StrLit { s: String, span: Range<usize> },
    Ident { name: String, span: Range<usize> },
    ListLit { items: Vec<Expr>, span: Range<usize> },
    Binary { left: Box<Expr>, op: BinOp, right: Box<Expr>, span: Range<usize> },
    Call { name: String, args: Vec<Expr>, span: Range<usize> },
}

impl Expr {
    pub fn span(&self) -> Range<usize> {
        match self {
            Expr::UnitLit { span, .. }
            | Expr::NumLit { span, .. }
            | Expr::StrLit { span, .. }
            | Expr::Ident { span, .. }
            | Expr::ListLit { span, .. }
            | Expr::Binary { span, .. }
            | Expr::Call { span, .. } => span.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Cond {
    pub left: Expr,
    pub op: String,
    pub right: Expr,
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct TestResult {
    pub name: String,
    pub failures: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub key: Option<String>,
    pub val: Expr,
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub default: Option<Expr>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Requirement {
    pub field: String,
    pub op: String,
    pub rhs: Expr,
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub enum DoorPlacement {
    Between(String, String),
    ExteriorWall(String, String),
    OnWall { wall: String, offset_m: Option<f64> },
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum Stmt {
    Use { path: Vec<String>, span: Range<usize> },
    Let { name: String, expr: Expr },
    Site { name: String, args: Vec<Arg>, span: Range<usize> },
    Grid { name: String, args: Vec<Arg>, span: Range<usize> },
    Building { name: String, site: String, body: Vec<Stmt>, span: Range<usize> },
    Component { name: String, params: Vec<Param>, requires: Vec<Requirement> },
    Level {
        name: String,
        args: Vec<Arg>,
        rel: Option<(String, String)>,
        body: Vec<Stmt>,
        span: Range<usize>,
    },
    RepeatLevel {
        prefix: String,
        start: i64,
        end: i64,
        args: Vec<Arg>,
        body: Vec<Stmt>,
        span: Range<usize>,
    },
    Room { name: String, args: Vec<Arg>, span: Range<usize> },
    Wall { name: String, args: Vec<Arg>, span: Range<usize> },
    Door { name: String, args: Vec<Arg>, placement: DoorPlacement, span: Range<usize> },
    Window { name: String, args: Vec<Arg>, room: String, wall_dir: String, span: Range<usize> },
    CurtainWall { name: String, args: Vec<Arg>, room: String, wall_dir: String, span: Range<usize> },
    Stair { name: String, args: Vec<Arg>, from_lvl: String, to_lvl: String, span: Range<usize> },
    Railing { name: String, args: Vec<Arg>, target: String, span: Range<usize> },
    Column { name: String, args: Vec<Arg>, x: Expr, y: Expr, span: Range<usize> },
    PolarArray { name: String, args: Vec<Arg>, span: Range<usize> },
    RectArray { name: String, args: Vec<Arg>, span: Range<usize> },
    Beam { name: String, args: Vec<Arg>, from: (Expr, Expr), to: (Expr, Expr), span: Range<usize> },
    Slab { name: String, args: Vec<Arg>, span: Range<usize> },
    Void { name: String, args: Vec<Arg>, x: Expr, y: Expr, span: Range<usize> },
    Roof { name: String, args: Vec<Arg>, span: Range<usize> },
    Ramp { name: String, args: Vec<Arg>, span: Range<usize> },
    Dome { name: String, args: Vec<Arg>, span: Range<usize> },
    Balcony { name: String, args: Vec<Arg>, span: Range<usize> },
    Waive { rule_name: String, target_name: String, reason: String, span: Range<usize> },
    For { var: String, iter: Expr, body: Vec<Stmt>, span: Range<usize> },
    If { cond: Cond, then_body: Vec<Stmt>, else_body: Vec<Stmt> },
    Enum { variants: Vec<String> },
    Match { subject: Expr, arms: Vec<(Expr, Vec<Stmt>)> },
    Test { name: String, asserts: Vec<Cond> },
    EvalCall { name: String, args: Vec<Expr>, span: Range<usize> },
    Nop,
    Rule {
        name: String,
        target: String,
        when_field: Option<String>,
        when_val: Option<String>,
        clause: String,
        field: String,
        op: String,
        rhs: Expr,
        is_warn: bool,
        span: Range<usize>,
    },
}

// Evaluated ArchiCAD-Baseline Architectural Model
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Site {
    pub name: String,
    pub width_m: f64,
    pub depth_m: f64,
    pub setback_front: f64,
    pub setback_rear: f64,
    pub setback_left: f64,
    pub setback_right: f64,
    pub north_deg: f64,
    pub slope_x: f64,
    pub slope_y: f64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct AxisGrid {
    pub name: String,
    pub x_axes: Vec<f64>,
    pub y_axes: Vec<f64>,
}

#[derive(Debug, Clone)]
pub struct Room {
    pub name: String,
    pub kind: String,
    pub finish: String,
    pub width_m: f64,
    pub depth_m: f64,
    pub x: f64,
    pub y: f64,
    pub points: Vec<(f64, f64)>,
    pub span: Range<usize>,
}

impl Room {
    /// Returns true polygon area via the Shoelace formula, or width * depth for rectangles.
    pub fn area_m2(&self) -> f64 {
        if self.points.len() >= 3 {
            let n = self.points.len();
            let s: f64 = (0..n)
                .map(|i| {
                    let j = (i + 1) % n;
                    self.points[i].0 * self.points[j].1 - self.points[j].0 * self.points[i].1
                })
                .sum();
            0.5 * s.abs()
        } else {
            self.width_m * self.depth_m
        }
    }
}

#[derive(Debug, Clone)]
pub struct WallSegment {
    pub id: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub thickness_m: f64,
    pub bulge: f64,
    pub height_m: f64,
    pub is_exterior: bool,
    pub material: String,
    pub role: String, // "LoadBearing" | "Partition"
}

#[derive(Debug, Clone)]
pub struct Door {
    pub name: String,
    pub width_m: f64,
    pub height_m: f64,
    pub material: String,
    pub placement: DoorPlacement,
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Window {
    pub name: String,
    pub width_m: f64,
    pub height_m: f64,
    pub sill_m: f64,
    pub room: String,
    pub wall_dir: String,
    pub wall_offset_m: Option<f64>,
    pub span: Range<usize>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct CurtainWall {
    pub name: String,
    pub grid_w_m: f64,
    pub grid_h_m: f64,
    pub room: String,
    pub wall_dir: String,
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Column {
    pub name: String,
    pub width_m: f64,
    pub depth_m: f64,
    pub material: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone)]
pub struct Beam {
    pub name: String,
    pub width_m: f64,
    pub depth_m: f64,
    pub material: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Slab {
    pub name: String,
    pub thickness_m: f64,
    pub material: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct SlabVoid {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width_m: f64,
    pub depth_m: f64,
    pub span: Range<usize>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Roof {
    pub name: String,
    pub slope_deg: f64,
    pub overhang_m: f64,
    pub material: String,
}

#[derive(Debug, Clone)]
pub struct Stair {
    pub name: String,
    pub width_m: f64,
    pub riser_m: f64,
    pub tread_m: f64,
    pub x: f64,
    pub y: f64,
    pub from_lvl: String,
    pub to_lvl: String,
    pub shape: String,
    pub span: Range<usize>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Railing {
    pub name: String,
    pub height_m: f64,
    pub target: String,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct Level {
    pub name: String,
    pub elevation_m: f64,
    pub height_m: f64,
    pub rooms: Vec<Room>,
    pub walls: Vec<WallSegment>,
    pub doors: Vec<Door>,
    pub windows: Vec<Window>,
    pub curtain_walls: Vec<CurtainWall>,
    pub columns: Vec<Column>,
    pub beams: Vec<Beam>,
    pub slabs: Vec<Slab>,
    pub voids: Vec<SlabVoid>,
}

#[derive(Debug, Clone)]
pub struct Waiver {
    pub rule_name: String,
    pub target_name: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct EvaluatedRule {
    pub name: String,
    pub target: String,
    pub when_field: Option<String>,
    pub when_val: Option<String>,
    pub clause: String,
    pub field: String,
    pub op: String,
    pub threshold: Quantity,
    pub is_warn: bool,
    pub span: Range<usize>,
}

#[derive(Debug, Clone)]
pub struct Ramp {
    pub name: String,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub width_m: f64,
    pub z1: f64,
    pub z2: f64,
}

#[derive(Debug, Clone)]
pub struct Balcony {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width_m: f64,
    pub depth_m: f64,
    pub z_m: f64,
}

#[derive(Debug, Clone)]
pub struct Dome {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub radius_m: f64,
    pub height_m: f64,
    pub z_base_m: f64,
}

#[derive(Debug, Clone)]
pub struct Building {
    pub name: String,
    pub site: Option<Site>,
    pub grid: Option<AxisGrid>,
    pub levels: Vec<Level>,
    pub stairs: Vec<Stair>,
    pub railings: Vec<Railing>,
    pub roofs: Vec<Roof>,
    pub domes: Vec<Dome>,
    pub ramps: Vec<Ramp>,
    pub balconies: Vec<Balcony>,
    pub rules: Vec<EvaluatedRule>,
    pub waivers: Vec<Waiver>,
    pub tests: Vec<TestResult>,
}
