//! The syntax tree. It mirrors what was written; meaning is added later.

use crate::diag::{Source, Span};
use crate::units::Unit;

#[derive(Clone, Debug)]
pub struct Expr {
    pub k: EK,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
}

#[derive(Clone, Debug)]
pub enum EK {
    /// A number, with the unit written after it if there was one.
    Num(f64, Option<Unit>),
    /// A name, with the number of primes after it (`height'`).
    Name(String, u8),
    Neg(Box<Expr>),
    Bin(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// `(1, 0)`: a vector.
    Vec(Vec<Expr>),
    /// `air.x`
    Dot(Box<Expr>, u8),
    /// A shape used as a value: 1 inside, 0 outside, a fraction on the edge.
    Shape(Box<Shape>),
    When(Box<Expr>, Box<Cond>, Option<Box<Expr>>),
    /// Only inside questions: `highest desk`, `desk at 5 min`.
    Reading(String, How),
}

#[derive(Clone, Debug)]
pub enum Cond {
    /// `a > b`, softened over a width if `~ w` is given.
    Cmp { gt: bool, a: Expr, b: Expr, soft: Option<Expr>, span: Span },
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
    Not(Box<Cond>),
}

#[derive(Clone, Debug)]
pub enum Shape {
    Circle(Vec<Expr>),
    Rect(Vec<Expr>),
    Line(Vec<Expr>),
    Cuboid(Vec<Expr>),
    Sphere(Vec<Expr>),
    Any(Box<Shape>, Box<Shape>),
    Both(Box<Shape>, Box<Shape>),
    Outside(Box<Shape>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum How {
    End,
    Highest,
    Lowest,
    /// Averaged over the run.
    Mean,
    At(f64),
}

#[derive(Clone, Debug)]
pub enum Space {
    Grid { n: Vec<usize>, wrap: [bool; 3], size: Option<Vec<(f64, bool)>> },
    Cells { n: usize, size: Option<(f64, bool)> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Scalar,
    /// A quantity with a direction, stored on cell faces.
    Vector,
    /// A vector that never piles up anywhere: an incompressible flow.
    Flow,
}

#[derive(Clone, Debug)]
pub struct Field {
    pub name: String,
    pub kind: FieldKind,
    pub unit: Option<Unit>,
    pub init: Option<Expr>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub unit: Option<Unit>,
    pub value: f64,
    pub lo: f64,
    pub hi: f64,
    /// One standard deviation, from `+- 0.1`.
    pub sigma: Option<f64>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Let {
    pub name: String,
    pub args: Vec<String>,
    pub e: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub field: String,
    pub order: u8,
    pub e: Expr,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Start {
    pub field: String,
    pub e: Expr,
    pub within: Option<Shape>,
    pub span: Span,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Side {
    pub dim: u8,
    pub hi: bool,
}

#[derive(Clone, Debug)]
pub enum Place {
    In(Shape),
    Sides(Vec<Side>),
}

#[derive(Clone, Debug)]
pub struct Hold {
    pub field: String,
    pub e: Expr,
    pub place: Place,
    pub span: Span,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub props: Vec<(String, Expr, Span)>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Fill {
    pub material: String,
    pub within: Option<Shape>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agg {
    Average,
    Total,
    Highest,
    Lowest,
}

#[derive(Clone, Debug)]
pub struct Watch {
    pub name: String,
    pub unit: Option<Unit>,
    pub agg: Agg,
    pub e: Expr,
    pub within: Option<Shape>,
    pub point: Option<Vec<Expr>>,
    /// Added up over time instead of read at a moment.
    pub tally: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Data {
    pub watch: String,
    pub points: Vec<(f64, f64)>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub name: String,
    pub points: Vec<(Expr, Expr)>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Scenario {
    pub name: String,
    pub sets: Vec<(String, f64, Span)>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Show {
    pub e: Expr,
    pub palette: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solver {
    Auto,
    Euler,
    Precise,
    Leapfrog,
}

#[derive(Clone, Debug)]
pub struct RunSpec {
    pub duration: f64,
    pub unit: Option<Unit>,
    pub steady: bool,
    pub solver: Solver,
    pub tolerance: f64,
    pub dt: Option<f64>,
}

#[derive(Clone, Debug)]
pub enum Goal {
    Cmp { a: Expr, ge: bool, b: Expr, span: Span, text: String },
    Fits { watch: String, span: Span },
}

#[derive(Clone, Debug)]
pub enum Objective {
    Minimize(Expr, String),
    Maximize(Expr, String),
}

#[derive(Clone, Debug)]
pub enum Sweep {
    Values(Vec<f64>),
    Range(f64, f64, usize),
}

#[derive(Clone, Debug)]
pub enum Ask {
    Why { q: Expr },
    WhyNot { goal: Goal },
    Find { params: Vec<(String, Span)>, objective: Option<Objective>, goals: Vec<Goal> },
    FindWhere { field: String, value: Expr, within: Option<Shape>, budget: f64, objective: Option<Objective>, goals: Vec<Goal>, span: Span },
    Budget { field: String, span: Span },
    When { goal: Goal },
    HowSure { q: Expr },
    CompareParam { param: String, span: Span, sweep: Sweep, then: Option<Box<Question>> },
    CompareScenarios { names: Vec<(String, Span)>, then: Option<Box<Question>> },
    Expect { goals: Vec<Goal> },
}

#[derive(Clone, Debug)]
pub struct Question {
    pub ask: Ask,
    pub span: Span,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Program {
    pub name: String,
    pub space: Space,
    pub fields: Vec<Field>,
    pub params: Vec<Param>,
    pub lets: Vec<Let>,
    pub tables: Vec<Table>,
    pub materials: Vec<Material>,
    pub fills: Vec<Fill>,
    pub rules: Vec<Rule>,
    pub starts: Vec<Start>,
    pub walls: Vec<Shape>,
    pub holds: Vec<Hold>,
    pub opens: Vec<(Side, Span)>,
    pub slips: Vec<(Side, Span)>,
    pub watches: Vec<Watch>,
    pub data: Vec<Data>,
    pub scenarios: Vec<Scenario>,
    pub shows: Vec<Show>,
    /// What the world is a model of. Only pictures use it.
    pub model: Option<(String, Span)>,
    pub run: RunSpec,
    pub questions: Vec<Question>,
    pub custom_units: Vec<String>,
    pub sources: Vec<Source>,
}

impl Program {
    pub fn text(&self, s: Span) -> &str {
        self.sources.get(s.file as usize).and_then(|f| f.text.get(s.start as usize..s.end as usize)).unwrap_or("")
    }
    pub fn line(&self, s: Span) -> usize {
        self.sources.get(s.file as usize).map_or(0, |f| crate::diag::line_col(&f.text, s.start).0)
    }
}

/// Visits an expression and everything inside it.
pub fn walk<'a>(e: &'a Expr, f: &mut dyn FnMut(&'a Expr)) {
    f(e);
    match &e.k {
        EK::Num(..) | EK::Name(..) | EK::Reading(..) => {}
        EK::Neg(a) | EK::Dot(a, _) => walk(a, f),
        EK::Bin(_, a, b) => {
            walk(a, f);
            walk(b, f);
        }
        EK::Call(_, v) | EK::Vec(v) => v.iter().for_each(|a| walk(a, f)),
        EK::Shape(s) => walk_shape(s, f),
        EK::When(a, c, b) => {
            walk(a, f);
            walk_cond(c, f);
            if let Some(b) = b {
                walk(b, f);
            }
        }
    }
}

pub fn walk_shape<'a>(s: &'a Shape, f: &mut dyn FnMut(&'a Expr)) {
    match s {
        Shape::Circle(v) | Shape::Rect(v) | Shape::Line(v) | Shape::Cuboid(v) | Shape::Sphere(v) => v.iter().for_each(|a| walk(a, f)),
        Shape::Any(a, b) | Shape::Both(a, b) => {
            walk_shape(a, f);
            walk_shape(b, f);
        }
        Shape::Outside(a) => walk_shape(a, f),
    }
}

fn walk_cond<'a>(c: &'a Cond, f: &mut dyn FnMut(&'a Expr)) {
    match c {
        Cond::Cmp { a, b, soft, .. } => {
            walk(a, f);
            walk(b, f);
            if let Some(s) = soft {
                walk(s, f);
            }
        }
        Cond::And(a, b) | Cond::Or(a, b) => {
            walk_cond(a, f);
            walk_cond(b, f);
        }
        Cond::Not(a) => walk_cond(a, f),
    }
}

/// Rebuilds an expression, replacing each node for which `f` returns something.
pub fn rewrite(e: &Expr, f: &dyn Fn(&Expr) -> Option<Expr>) -> Expr {
    if let Some(r) = f(e) {
        return r;
    }
    let go = |a: &Expr| rewrite(a, f);
    let bx = |a: &Expr| Box::new(rewrite(a, f));
    let k = match &e.k {
        EK::Num(..) | EK::Name(..) | EK::Reading(..) => e.k.clone(),
        EK::Neg(a) => EK::Neg(bx(a)),
        EK::Dot(a, c) => EK::Dot(bx(a), *c),
        EK::Bin(o, a, b) => EK::Bin(*o, bx(a), bx(b)),
        EK::Call(n, v) => EK::Call(n.clone(), v.iter().map(go).collect()),
        EK::Vec(v) => EK::Vec(v.iter().map(go).collect()),
        EK::Shape(s) => EK::Shape(Box::new(rewrite_shape(s, f))),
        EK::When(a, c, b) => EK::When(bx(a), Box::new(rewrite_cond(c, f)), b.as_ref().map(|b| bx(b))),
    };
    Expr { k, span: e.span }
}

pub fn rewrite_shape(s: &Shape, f: &dyn Fn(&Expr) -> Option<Expr>) -> Shape {
    let v = |v: &Vec<Expr>| v.iter().map(|a| rewrite(a, f)).collect();
    let b = |s: &Shape| Box::new(rewrite_shape(s, f));
    match s {
        Shape::Circle(a) => Shape::Circle(v(a)),
        Shape::Rect(a) => Shape::Rect(v(a)),
        Shape::Line(a) => Shape::Line(v(a)),
        Shape::Cuboid(a) => Shape::Cuboid(v(a)),
        Shape::Sphere(a) => Shape::Sphere(v(a)),
        Shape::Any(x, y) => Shape::Any(b(x), b(y)),
        Shape::Both(x, y) => Shape::Both(b(x), b(y)),
        Shape::Outside(x) => Shape::Outside(b(x)),
    }
}

fn rewrite_cond(c: &Cond, f: &dyn Fn(&Expr) -> Option<Expr>) -> Cond {
    let b = |c: &Cond| Box::new(rewrite_cond(c, f));
    match c {
        Cond::Cmp { gt, a, b, soft, span } => Cond::Cmp { gt: *gt, a: rewrite(a, f), b: rewrite(b, f), soft: soft.as_ref().map(|s| rewrite(s, f)), span: *span },
        Cond::And(x, y) => Cond::And(b(x), b(y)),
        Cond::Or(x, y) => Cond::Or(b(x), b(y)),
        Cond::Not(x) => Cond::Not(b(x)),
    }
}
