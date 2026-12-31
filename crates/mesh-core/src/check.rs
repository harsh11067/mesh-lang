//! Meaning: which name is what, scalars against vectors, and units.
//!
//! Units are gradual. A bare number fits anywhere, so a first program needs none of this.
//! Once fields and parameters are marked, every sum, comparison and rule is checked.

use crate::maths;
use crate::ast::*;
use crate::diag::{did_you_mean, err, Diag, Res, Span};
use crate::units::{Dim, Unit};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sym {
    Field(usize),
    Param(usize),
    Let(usize),
    Prop(usize),
    Watch(usize),
    Coord(u8),
    Time,
    Pi,
    /// A unit vector: dimension and sign.
    Dir(u8, bool),
}

/// A material property, spread over the world by the `fill` lines. Later fills win.
#[derive(Clone, Debug)]
pub struct Prop {
    pub name: String,
    pub parts: Vec<(Expr, Option<Shape>)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Ty {
    vector: bool,
    /// None: could be anything (a bare number, or something unmarked).
    unit: Option<Dim>,
    /// Declared in a unit like degC, where a bare number would silently mean the wrong thing.
    strict: Option<String>,
}

impl Ty {
    fn scalar(unit: Option<Dim>) -> Ty {
        Ty { vector: false, unit, strict: None }
    }
}

#[derive(Clone)]
pub struct Checked {
    pub prog: Program,
    pub syms: HashMap<String, Sym>,
    pub props: Vec<Prop>,
    pub dims: usize,
    /// The unit each watched quantity is shown in.
    pub watch_units: Vec<Unit>,
    pub warnings: Vec<Diag>,
}

pub const FUNCTIONS: &[(&str, usize, usize, &str)] = &[
    ("sin", 1, 1, "sin(a)"),
    ("cos", 1, 1, "cos(a)"),
    ("tan", 1, 1, "tan(a)"),
    ("exp", 1, 1, "exp(a)"),
    ("log", 1, 1, "log(a), the natural logarithm"),
    ("sqrt", 1, 1, "sqrt(a)"),
    ("abs", 1, 1, "abs(a)"),
    ("tanh", 1, 1, "tanh(a)"),
    ("floor", 1, 1, "floor(a)"),
    ("step", 1, 1, "step(a): 1 when a is above 0, else 0"),
    ("min", 2, 9, "min(a, b)"),
    ("max", 2, 9, "max(a, b)"),
    ("clamp", 3, 3, "clamp(a, lowest, highest)"),
    ("mod", 2, 2, "mod(a, b): the remainder"),
    ("noise", 1, 2, "noise(detail, seed): a natural-looking texture from 0 to 1"),
    ("lap", 1, 1, "lap(u): how u spreads out"),
    ("spread", 2, 2, "spread(u, k): spreading through something whose conductivity k varies"),
    ("carry", 2, 4, "carry(what, flow), or carry(what, speed_x, speed_y)"),
    ("grad", 1, 1, "grad(u): the direction in which u rises"),
    ("div", 1, 1, "div(v): how much v spreads apart"),
    ("curl", 1, 1, "curl(v): how much v spins"),
    ("speed", 1, 1, "speed(v): the length of a vector"),
    ("dot", 2, 2, "dot(v, w)"),
    ("pressure", 1, 1, "pressure(v): the pressure (per unit density) that keeps a flow from piling up"),
];

fn same(a: &Option<Dim>, b: &Option<Dim>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.same(b),
        _ => true,
    }
}

pub fn check(mut prog: Program) -> Result<Checked, (Diag, Vec<crate::diag::Source>)> {
    let sources = prog.sources.clone();
    let go = || -> Res<Checked> {
        inline_functions(&mut prog)?;
        // Something is always shown: what was asked for, or else the first field.
        if let (true, Some(f)) = (prog.shows.is_empty(), prog.fields.first()) {
            prog.shows.push(Show { e: Expr { k: EK::Name(f.name.clone(), 0), span: f.span }, palette: String::new(), text: f.name.clone() });
        }
        prog.shows.iter_mut().enumerate().filter(|(_, s)| s.palette.is_empty()).for_each(|(i, s)| s.palette = if i == 0 { "thermal" } else { "rose" }.into());
        let dims = match &prog.space {
            Space::Grid { n, .. } => n.len(),
            Space::Cells { .. } => 2,
        };
        if let Some((name, span)) = &prog.model {
            let need = crate::parser::MODELS.iter().find(|m| m.0 == name).map_or(&[][..], |m| m.1);
            if !need.contains(&dims) {
                let fit = crate::parser::MODELS.iter().filter(|m| m.1.contains(&dims)).map(|m| m.0).collect::<Vec<_>>().join(", ");
                return Err(Diag::new(format!("A {name} takes a world with {} dimension{}, and this one has {dims}.", need[0], if need[0] == 1 { "" } else { "s" }), *span).hint(format!("With {dims}, it can be {fit}.")));
            }
        }
        let props = collect_props(&prog)?;
        let mut syms = HashMap::new();
        let mut spans: HashMap<String, Span> = HashMap::new();
        let mut declare = |name: &str, s: Sym, span: Span| -> Res<()> {
            if ["x", "y", "z", "t", "pi"].contains(&name) {
                return Err(Diag::new(format!("\"{name}\" already means something here ({}).", if name == "pi" { "3.14159..." } else if name == "t" { "time" } else { "position" }), span).hint("Pick another name."));
            }
            if let Some(old) = spans.insert(name.to_string(), span) {
                return Err(Diag::new(format!("\"{name}\" is already used{}.", if old.file == span.file { format!(" on line {}", crate::diag::line_col(&sources[old.file as usize].text, old.start).0) } else { format!(" in {}", sources[old.file as usize].name) }), span).hint("Pick another name."));
            }
            syms.insert(name.to_string(), s);
            Ok(())
        };
        for (i, f) in prog.fields.iter().enumerate() {
            declare(&f.name, Sym::Field(i), f.span)?;
        }
        for (i, p) in prog.params.iter().enumerate() {
            declare(&p.name, Sym::Param(i), p.span)?;
        }
        for (i, l) in prog.lets.iter().enumerate() {
            declare(&l.name, Sym::Let(i), l.span)?;
        }
        for (i, w) in prog.watches.iter().enumerate() {
            declare(&w.name, Sym::Watch(i), w.span)?;
        }
        for (i, p) in props.iter().enumerate() {
            declare(&p.name, Sym::Prop(i), p.parts.last().map_or(Span::default(), |p| p.0.span))?;
        }
        let vert = if dims == 3 { 2 } else { 1 };
        let mut extra = vec![("t", Sym::Time), ("pi", Sym::Pi), ("x", Sym::Coord(0)), ("right", Sym::Dir(0, true)), ("left", Sym::Dir(0, false))];
        if dims >= 2 {
            extra.extend([("y", Sym::Coord(1)), ("up", Sym::Dir(vert, true)), ("down", Sym::Dir(vert, false))]);
        }
        if dims == 3 {
            extra.extend([("z", Sym::Coord(2)), ("back", Sym::Dir(1, true)), ("front", Sym::Dir(1, false))]);
        }
        for (n, s) in extra {
            syms.entry(n.to_string()).or_insert(s);
        }
        if prog.fields.is_empty() {
            return Err(Diag::plain("This world has nothing in it yet.").hint("Add a field, such as \"field heat = 20\"."));
        }
        let c = Checker { prog: &prog, syms: &syms, props: &props, dims, lets: RefCell::new(vec![None; prog.lets.len()]), warnings: RefCell::new(vec![]) };
        let fixes = c.run()?;
        let warnings = c.warnings.into_inner();
        let watch_units = fixes.watch_units.clone();
        fixes.apply(&mut prog);
        Ok(Checked { prog, syms, props, dims, watch_units, warnings })
    }();
    go.map_err(|e| (e, sources))
}

/// User functions are written out where they are used, so the rest of the compiler never sees them.
fn inline_functions(prog: &mut Program) -> Res<()> {
    let (funs, plain): (Vec<Let>, Vec<Let>) = prog.lets.drain(..).partition(|l| !l.args.is_empty());
    prog.lets = plain;
    let tables: Vec<String> = prog.tables.iter().map(|t| t.name.clone()).collect();
    for (i, f) in funs.iter().enumerate() {
        if FUNCTIONS.iter().any(|b| b.0 == f.name) || funs[..i].iter().any(|g| g.name == f.name) || tables.contains(&f.name) {
            return Err(Diag::new(format!("There is already a function called \"{}\".", f.name), f.span).hint("Pick another name."));
        }
    }
    let error: RefCell<Option<Diag>> = RefCell::new(None);
    fn expand(e: &Expr, funs: &[Let], depth: usize, error: &RefCell<Option<Diag>>) -> Expr {
        rewrite(e, &|x| {
            let EK::Call(name, args) = &x.k else { return None };
            let f = funs.iter().find(|f| &f.name == name)?;
            if depth > 24 {
                error.borrow_mut().get_or_insert(Diag::new(format!("\"{name}\" ends up using itself."), f.span).hint("A function in MESH can't be recursive, which is what guarantees that every program finishes."));
                return Some(Expr { k: EK::Num(0.0, None), span: x.span });
            }
            if args.len() != f.args.len() {
                error.borrow_mut().get_or_insert(Diag::new(format!("{name} takes {} value{}, but got {}.", f.args.len(), if f.args.len() == 1 { "" } else { "s" }, args.len()), x.span));
                return Some(x.clone());
            }
            let args: Vec<Expr> = args.iter().map(|a| expand(a, funs, depth, error)).collect();
            let body = expand(&f.e, funs, depth + 1, error);
            let mut e = rewrite(&body, &|y| match &y.k {
                EK::Name(n, 0) => f.args.iter().position(|a| a == n).map(|i| args[i].clone()),
                _ => None,
            });
            // What a reader wrote is the call, so that is what answers point at.
            e.span = x.span;
            Some(e)
        })
    }
    let ex = |e: &mut Expr| *e = expand(e, &funs, 0, &error);
    let sh = |s: &mut Shape| *s = rewrite_shape(s, &|e| Some(expand(e, &funs, 0, &error)));
    prog.lets.iter_mut().for_each(|l| ex(&mut l.e));
    prog.rules.iter_mut().for_each(|r| ex(&mut r.e));
    prog.fields.iter_mut().filter_map(|f| f.init.as_mut()).for_each(ex);
    prog.shows.iter_mut().for_each(|s| ex(&mut s.e));
    prog.walls.iter_mut().for_each(sh);
    for s in &mut prog.starts {
        ex(&mut s.e);
        s.within.iter_mut().for_each(sh);
    }
    for h in &mut prog.holds {
        ex(&mut h.e);
        if let Place::In(s) = &mut h.place {
            sh(s);
        }
    }
    prog.materials.iter_mut().flat_map(|m| m.props.iter_mut()).for_each(|p| ex(&mut p.1));
    prog.fills.iter_mut().filter_map(|f| f.within.as_mut()).for_each(sh);
    for w in &mut prog.watches {
        ex(&mut w.e);
        w.within.iter_mut().for_each(sh);
        w.point.iter_mut().flatten().for_each(ex);
    }
    error.into_inner().map_or(Ok(()), Err)
}

fn collect_props(prog: &Program) -> Res<Vec<Prop>> {
    let mut used: Vec<(&Material, &Fill)> = vec![];
    for f in &prog.fills {
        let Some(m) = prog.materials.iter().rev().find(|m| m.name == f.material) else {
            return Err(Diag::new(format!("There is no material called \"{}\".", f.material), f.span).maybe_hint(did_you_mean(&f.material, prog.materials.iter().map(|m| m.name.as_str())).or(Some("Define it with \"material brick: k = 0.7 W/m/K, ...\", or start with \"use materials\".".into()))));
        };
        used.push((m, f));
    }
    if let Some((_, f)) = used.first() {
        if f.within.is_some() {
            return Err(Diag::new("The first fill has to cover the whole world.", f.span).hint("Start with a background, such as \"fill air\", and then add \"fill brick in rect(...)\"."));
        }
    }
    let mut names: Vec<&str> = vec![];
    for (m, _) in &used {
        for p in &m.props {
            if !names.contains(&p.0.as_str()) {
                names.push(&p.0);
            }
        }
    }
    let mut out = vec![];
    for n in names {
        let mut parts = vec![];
        for (m, f) in &used {
            let Some(p) = m.props.iter().find(|p| p.0 == n) else {
                return Err(Diag::new(format!("The material \"{}\" has no value for \"{n}\", which another material here does.", m.name), f.span));
            };
            parts.push((p.1.clone(), f.within.clone()));
        }
        out.push(Prop { name: n.to_string(), parts });
    }
    Ok(out)
}

/// Unit conversions to insert once checking is done.
#[derive(Default)]
struct Fixes {
    init: Vec<(usize, Unit)>,
    start: Vec<(usize, Unit)>,
    hold: Vec<(usize, Unit)>,
    goals: Vec<(Span, Unit)>,
    place: Vec<(Span, Unit)>,
    watch_units: Vec<Unit>,
}

fn convert(e: &mut Expr, u: &Unit) {
    let num = |v| Box::new(Expr { k: EK::Num(v, None), span: e.span });
    let scaled = Expr { k: EK::Bin(BinOp::Mul, Box::new(e.clone()), num(u.factor)), span: e.span };
    let k = EK::Bin(BinOp::Add, Box::new(scaled), num(u.offset));
    e.k = k;
}

impl Fixes {
    fn apply(self, prog: &mut Program) {
        for (i, u) in self.init {
            convert(prog.fields[i].init.as_mut().unwrap(), &u);
        }
        for (i, u) in self.start {
            convert(&mut prog.starts[i].e, &u);
        }
        for (i, u) in self.hold {
            convert(&mut prog.holds[i].e, &u);
        }
        fix_questions(&mut prog.questions, &self.goals, &self.place);
    }
}

fn fix_questions(qs: &mut [Question], goals: &[(Span, Unit)], place: &[(Span, Unit)]) {
    let fix = |gs: &mut Vec<Goal>| {
        for g in gs {
            if let Goal::Cmp { b, .. } = g {
                if let Some((_, u)) = goals.iter().find(|(s, _)| *s == b.span) {
                    convert(b, u);
                }
            }
        }
    };
    for q in qs {
        match &mut q.ask {
            Ask::Find { goals, .. } | Ask::Expect { goals } => fix(goals),
            Ask::FindWhere { goals, value, .. } => {
                fix(goals);
                if let Some((_, u)) = place.iter().find(|(s, _)| *s == value.span) {
                    convert(value, u);
                }
            }
            Ask::WhyNot { goal } | Ask::When { goal } => {
                let mut v = vec![goal.clone()];
                fix(&mut v);
                *goal = v.pop().unwrap();
            }
            Ask::CompareParam { then: Some(t), .. } | Ask::CompareScenarios { then: Some(t), .. } => fix_questions(std::slice::from_mut(t), goals, place),
            _ => {}
        }
    }
}

struct Checker<'a> {
    prog: &'a Program,
    syms: &'a HashMap<String, Sym>,
    props: &'a [Prop],
    dims: usize,
    lets: RefCell<Vec<Option<Result<Ty, ()>>>>,
    warnings: RefCell<Vec<Diag>>,
}

#[derive(Clone, Copy, PartialEq)]
enum Ctx {
    Rule,
    Init,
    Watch,
    Ask,
}

impl Checker<'_> {
    fn run(&self) -> Res<Fixes> {
        let mut fix = Fixes::default();
        let p = self.prog;
        for (i, _) in p.lets.iter().enumerate() {
            self.let_ty(i, p.lets[i].span)?;
        }
        let home = |e: &Expr, unit: &Option<Unit>, vector: bool, what: &str, ctx: Ctx| -> Res<Option<Unit>> {
            let ty = self.ty(e, ctx)?;
            if ty.vector != vector && !(vector && matches!(e.k, EK::Num(v, _) if v == 0.0)) {
                return if vector { Err(Diag::new(format!("{what} is a vector, so it needs a direction."), e.span).hint(format!("Write it as {}, or as a number times up, down, left or right.", if self.dims == 3 { "(1, 0, 0)" } else { "(1, 0)" }))) } else { err(format!("{what} is a plain quantity, but this is a vector."), e.span) };
            }
            let Some(u) = unit else { return Ok(None) };
            match ty.unit {
                Some(d) if !d.is_one() || u.dim.is_one() => {
                    if !d.same(&u.dim) {
                        return err(format!("{what} is in {}, but this is in {d}.", u.label), e.span);
                    }
                    Ok(None)
                }
                _ => Ok(if u.coherent() { None } else { Some(u.clone()) }),
            }
        };
        for (i, f) in p.fields.iter().enumerate() {
            if self.dims == 1 && f.kind == FieldKind::Flow {
                return Err(Diag::new("A flow needs at least two dimensions: in one dimension, nothing could get out of its way.", f.span).hint("Use \"vector\" here, or a 2D space."));
            }
            if matches!(p.space, Space::Cells { .. }) && f.kind != FieldKind::Scalar {
                return Err(Diag::new("Vectors and flows need a grid; irregular cells can only hold plain fields.", f.span).hint("Use \"space grid 64 x 64\"."));
            }
            if let Some(e) = &f.init {
                if let Some(u) = home(e, &f.unit, f.kind != FieldKind::Scalar, &f.name, Ctx::Init)? {
                    fix.init.push((i, u));
                }
            }
        }
        for (i, s) in p.starts.iter().enumerate() {
            let f = self.field(&s.field, s.span)?;
            if let Some(u) = home(&s.e, &p.fields[f].unit, p.fields[f].kind != FieldKind::Scalar, &s.field, Ctx::Init)? {
                fix.start.push((i, u));
            }
            self.shape_opt(&s.within)?;
        }
        for (i, h) in p.holds.iter().enumerate() {
            let f = self.field(&h.field, h.span)?;
            if let Some(u) = home(&h.e, &p.fields[f].unit, p.fields[f].kind != FieldKind::Scalar, &h.field, Ctx::Init)? {
                fix.hold.push((i, u));
            }
            match &h.place {
                Place::In(s) => self.shape(s)?,
                Place::Sides(v) => v.iter().try_for_each(|s| self.side(*s, h.span))?,
            }
        }
        for (s, span) in p.opens.iter().chain(&p.slips) {
            self.side(*s, *span)?;
        }
        p.walls.iter().try_for_each(|w| self.shape(w))?;
        p.fills.iter().try_for_each(|w| self.shape_opt(&w.within))?;
        for pr in self.props {
            let mut unit: Option<Dim> = None;
            for (e, _) in &pr.parts {
                let t = self.ty(e, Ctx::Init)?;
                if !same(&unit, &t.unit) {
                    return err(format!("Materials disagree about \"{}\": one gives it in {} and this one in {}.", pr.name, unit.unwrap(), t.unit.unwrap()), e.span);
                }
                unit = unit.or(t.unit);
            }
        }
        let mut done: HashMap<&str, Span> = HashMap::new();
        for r in &p.rules {
            let f = &p.fields[self.field(&r.field, r.span)?];
            if let Some(old) = done.insert(&r.field, r.span) {
                return Err(Diag::new(format!("\"{}\" already has a rule on line {}.", r.field, p.line(old)), r.span).hint("Join them into one rule with +."));
            }
            if r.order == 2 && f.kind == FieldKind::Flow {
                return err("A flow is already a velocity, so its rule sets its acceleration: use one prime.", r.span);
            }
            let ty = self.ty(&r.e, Ctx::Rule)?;
            let vector = f.kind != FieldKind::Scalar;
            if ty.vector != vector {
                return Err(if vector { Diag::new(format!("{} has a direction, but this rule gives a plain number.", r.field), r.e.span).hint("Multiply by a direction (up, down, left, right), or use grad().") } else { Diag::new(format!("{} is a plain quantity, but this rule gives a vector.", r.field), r.e.span).hint("Use div(), speed(), dot() or .x to turn a vector into a number.") });
            }
            if let (Some(u), Some(got)) = (&f.unit, &ty.unit) {
                let want = u.dim.mul(&Dim::base("s").pow(r.order as f64), -1.0);
                if !want.same(got) && !(got.is_one() && matches!(r.e.k, EK::Num(..))) {
                    return Err(Diag::new(format!("{}{} should be in {want}, but this rule gives {got}.", r.field, "'".repeat(r.order as usize)), r.e.span).hint(format!("{} is in {}, so its rate of change is that per second{}.", r.field, u.label, if r.order == 2 { ", per second" } else { "" })));
                }
            }
        }
        for w in &p.watches {
            let t = self.ty(&w.e, Ctx::Watch)?;
            if t.vector {
                return Err(Diag::new("I can only watch plain numbers, and this is a vector.", w.e.span).hint("Use speed(), or take one part with .x or .y."));
            }
            self.shape_opt(&w.within)?;
            if let Some(pt) = &w.point {
                if pt.len() != self.dims {
                    return err(format!("A position here needs {} number{}.", self.dims, if self.dims == 1 { "" } else { "s" }), w.span);
                }
                pt.iter().try_for_each(|e| self.ty(e, Ctx::Init).map(|_| ()))?;
            }
            let inherit = match &w.e.k {
                EK::Name(n, 0) => match self.syms.get(n) {
                    Some(Sym::Field(i)) => p.fields[*i].unit.clone(),
                    Some(Sym::Param(i)) => p.params[*i].unit.clone(),
                    _ => None,
                },
                _ => None,
            };
            let extra = |d: Dim| {
                let d = if w.agg == Agg::Total && w.point.is_none() { d.mul(&Dim::base("m").pow(self.dims as f64), 1.0) } else { d };
                if w.tally {
                    d.mul(&Dim::base("s"), 1.0)
                } else {
                    d
                }
            };
            let plain = !w.tally && w.agg != Agg::Total;
            fix.watch_units.push(match (&w.unit, inherit, t.unit) {
                (Some(u), _, d) => {
                    if let Some(d) = d.map(extra) {
                        if !d.same(&u.dim) && !(w.agg == Agg::Total && self.dims == 2 && d.mul(&Dim::base("m"), 1.0).same(&u.dim)) {
                            return Err(Diag::new(format!("{} would be in {d}, not {}.", w.name, u.label), w.span).hint(if w.agg == Agg::Total { "A total is added up over area (2D) or volume (3D). A 2D world is read as a slice 1 m deep." } else { "" }));
                        }
                    }
                    u.clone()
                }
                (None, Some(u), _) if plain => u,
                (None, _, Some(d)) => {
                    let d = extra(d);
                    Unit { label: if d.is_one() { String::new() } else { d.to_string() }, factor: 1.0, offset: 0.0, dim: d }
                }
                (None, i, None) => i.filter(|_| plain).unwrap_or_else(Unit::none),
            });
        }
        for s in &p.shows {
            self.ty(&s.e, Ctx::Watch)?;
        }
        for d in &p.data {
            self.watched(&d.watch, d.span)?;
        }
        for s in &p.scenarios {
            for (n, _, span) in &s.sets {
                self.param(n, *span)?;
            }
        }
        self.questions(&p.questions, &mut fix)?;
        for q in &p.fields {
            let ruled = p.rules.iter().any(|r| r.field == q.name);
            if !ruled && q.kind == FieldKind::Flow {
                self.warnings.borrow_mut().push(Diag::new(format!("Nothing drives \"{}\": it has no rule, so it only coasts.", q.name), q.span));
            }
        }
        Ok(fix)
    }

    pub fn questions(&self, qs: &[Question], fix: &mut Fixes) -> Res<()> {
        for q in qs {
            match &q.ask {
                Ask::Why { q } | Ask::HowSure { q } => {
                    self.ty(q, Ctx::Ask)?;
                }
                Ask::WhyNot { goal } | Ask::When { goal } => self.goals(std::slice::from_ref(goal), fix)?,
                Ask::Expect { goals } => self.goals(goals, fix)?,
                Ask::Find { params, objective, goals } => {
                    params.iter().try_for_each(|(n, s)| self.param(n, *s).map(|_| ()))?;
                    self.objective(objective)?;
                    self.goals(goals, fix)?;
                }
                Ask::FindWhere { field, value, within, objective, goals, span, budget } => {
                    let f = self.field(field, *span)?;
                    if self.prog.fields[f].kind != FieldKind::Scalar {
                        return err("find where can only place plain fields, not vectors.", *span);
                    }
                    if !(0.0..=1.0).contains(budget) {
                        return err("The share of the world has to be between 0% and 100%.", q.span);
                    }
                    let t = self.ty(value, Ctx::Init)?;
                    if let Some(u) = &self.prog.fields[f].unit {
                        if t.unit.is_none() && !u.coherent() {
                            fix.place.push((value.span, u.clone()));
                        }
                    }
                    self.shape_opt(within)?;
                    self.objective(objective)?;
                    self.goals(goals, fix)?;
                }
                Ask::Budget { field, span } => {
                    let f = self.field(field, *span)?;
                    if self.prog.fields[f].kind != FieldKind::Scalar || !self.prog.rules.iter().any(|r| &r.field == field && r.order == 1) {
                        return err("A budget needs a plain field with a rule of the form u' = ...", *span);
                    }
                }
                Ask::CompareParam { param, span, then, .. } => {
                    self.param(param, *span)?;
                    if let Some(t) = then {
                        self.questions(std::slice::from_ref(t), fix)?;
                    }
                }
                Ask::CompareScenarios { names, then } => {
                    for (n, s) in names {
                        if n != "now" && !self.prog.scenarios.iter().any(|q| &q.name == n) {
                            return Err(Diag::new(format!("There is no scenario called \"{n}\"."), *s).maybe_hint(did_you_mean(n, self.prog.scenarios.iter().map(|q| q.name.as_str())).or(Some("Define it with \"scenario winter: outside = -5\". To try values of a parameter, write \"compare heater = 1, 2, 3\".".into()))));
                        }
                    }
                    if let Some(t) = then {
                        self.questions(std::slice::from_ref(t), fix)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn objective(&self, o: &Option<Objective>) -> Res<()> {
        if let Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) = o {
            self.ty(e, Ctx::Ask)?;
        }
        Ok(())
    }

    fn goals(&self, gs: &[Goal], fix: &mut Fixes) -> Res<()> {
        for g in gs {
            match g {
                Goal::Fits { watch, span } => {
                    self.watched(watch, *span)?;
                    if !self.prog.data.iter().any(|d| &d.watch == watch) {
                        return Err(Diag::new(format!("There is no data for \"{watch}\" to fit."), *span).hint(format!("Add a line such as \"data {watch} = 0: 90, 5: 71\".")));
                    }
                }
                Goal::Cmp { a, b, span, .. } => {
                    let (ta, tb) = (self.ty(a, Ctx::Ask)?, self.ty(b, Ctx::Ask)?);
                    if !same(&ta.unit, &tb.unit) {
                        return err(format!("This compares {} with {}.", ta.unit.unwrap(), tb.unit.unwrap()), *span);
                    }
                    if tb.unit.is_none() && ta.strict.is_some() {
                        if let Some(u) = self.shown_unit(a) {
                            fix.goals.push((b.span, u));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn shown_unit(&self, e: &Expr) -> Option<Unit> {
        let (EK::Name(n, 0) | EK::Reading(n, _)) = &e.k else { return None };
        match self.syms.get(n)? {
            Sym::Param(i) => self.prog.params[*i].unit.clone(),
            Sym::Watch(i) => {
                let w = &self.prog.watches[*i];
                w.unit.clone().or_else(|| self.shown_unit(&w.e))
            }
            Sym::Field(i) => self.prog.fields[*i].unit.clone(),
            _ => None,
        }
    }

    fn field(&self, n: &str, span: Span) -> Res<usize> {
        if let Some(Sym::Field(i)) = self.syms.get(n) {
            return Ok(*i);
        }
        Err(Diag::new(format!("There is no field called \"{n}\"."), span).hint(did_you_mean(n, self.prog.fields.iter().map(|f| f.name.as_str())).unwrap_or(format!("Add \"field {n} = 0\" first."))))
    }
    fn param(&self, n: &str, span: Span) -> Res<usize> {
        if let Some(Sym::Param(i)) = self.syms.get(n) {
            return Ok(*i);
        }
        Err(Diag::new(format!("There is no param called \"{n}\"."), span).hint(did_you_mean(n, self.prog.params.iter().map(|f| f.name.as_str())).unwrap_or(format!("Add \"param {n} = 1 from 0 to 5\"."))))
    }
    fn watched(&self, n: &str, span: Span) -> Res<usize> {
        if let Some(Sym::Watch(i)) = self.syms.get(n) {
            return Ok(*i);
        }
        Err(Diag::new(format!("I'm not watching anything called \"{n}\"."), span).hint(did_you_mean(n, self.prog.watches.iter().map(|f| f.name.as_str())).unwrap_or(format!("Add a line such as \"watch {n} = average {}\".", self.prog.fields[0].name))))
    }
    fn side(&self, s: Side, span: Span) -> Res<()> {
        if s.dim as usize >= self.dims {
            return err("This world has no such side.", span);
        }
        match &self.prog.space {
            Space::Cells { .. } => err("Sides can only be set on a grid.", span),
            Space::Grid { wrap, .. } if wrap[s.dim as usize] => Err(Diag::new("This side is joined to the opposite one, so nothing can be set there.", span).hint("Remove \"wrap\" in this direction.")),
            _ => Ok(()),
        }
    }

    fn shape_opt(&self, s: &Option<Shape>) -> Res<()> {
        s.as_ref().map_or(Ok(()), |s| self.shape(s))
    }
    fn shape(&self, s: &Shape) -> Res<()> {
        match s {
            Shape::Any(a, b) | Shape::Both(a, b) => self.shape(a).and_then(|_| self.shape(b)),
            Shape::Outside(a) => self.shape(a),
            Shape::Cuboid(v) | Shape::Sphere(v) if self.dims != 3 => Err(Diag::new("Boxes and spheres need a 3D space.", v[0].span.to(v[v.len() - 1].span)).hint("Use rect() and circle() in 2D, or make the space 3D: space grid 40 x 30 x 24.")),
            Shape::Circle(v) | Shape::Rect(v) | Shape::Line(v) | Shape::Cuboid(v) | Shape::Sphere(v) => {
                for e in v {
                    let t = self.ty(e, Ctx::Init)?;
                    let mut bad = None;
                    walk(e, &mut |x| {
                        if let EK::Name(n, _) = &x.k {
                            if matches!(self.syms.get(n), Some(Sym::Coord(_) | Sym::Time | Sym::Prop(_))) {
                                bad = Some(x.span);
                            }
                        }
                    });
                    if let Some(s) = bad {
                        return Err(Diag::new("A shape has to stay the same everywhere and at all times.", s).hint("Use numbers and params for its corners."));
                    }
                    if t.vector || t.unit.as_ref().is_some_and(|u| !u.is_one() && !u.same(&Dim::base("m"))) {
                        return err("A shape needs plain lengths.", e.span);
                    }
                }
                Ok(())
            }
        }
    }

    fn let_ty(&self, i: usize, at: Span) -> Res<Ty> {
        let seen = self.lets.borrow()[i].clone();
        match seen {
            Some(Ok(t)) => return Ok(t),
            Some(Err(())) => return err(format!("\"{}\" is defined in terms of itself.", self.prog.lets[i].name), at),
            None => {}
        }
        self.lets.borrow_mut()[i] = Some(Err(()));
        let t = self.ty(&self.prog.lets[i].e, Ctx::Rule)?;
        self.lets.borrow_mut()[i] = Some(Ok(t.clone()));
        Ok(t)
    }

    fn ty(&self, e: &Expr, ctx: Ctx) -> Res<Ty> {
        let one = || Some(Dim::one());
        Ok(match &e.k {
            EK::Num(_, None) => Ty::scalar(None),
            EK::Num(_, Some(u)) => Ty::scalar(Some(u.dim.clone())),
            EK::Neg(a) => self.ty(a, ctx)?,
            EK::Shape(s) => {
                self.shape(s)?;
                Ty::scalar(one())
            }
            EK::Reading(n, _) => {
                let i = self.watched(n, e.span)?;
                self.watch_ty(i)?
            }
            EK::Name(n, primes) => return self.name_ty(e, n, *primes, ctx),
            EK::Vec(v) => {
                if v.len() != self.dims {
                    return err(format!("A vector here has {} parts, one per direction, but this has {}.", self.dims, v.len()), e.span);
                }
                let mut unit = None;
                for a in v {
                    let t = self.ty(a, ctx)?;
                    if t.vector {
                        return err("The parts of a vector are plain numbers.", a.span);
                    }
                    if !same(&unit, &t.unit) {
                        return err("The parts of a vector have to measure the same thing.", e.span);
                    }
                    unit = unit.or(t.unit);
                }
                Ty { vector: true, unit, strict: None }
            }
            EK::Dot(a, d) => {
                let t = self.ty(a, ctx)?;
                if !t.vector {
                    return err("Only a vector has parts such as .x.", e.span);
                }
                if *d as usize >= self.dims {
                    return err("This world has no such direction.", e.span);
                }
                Ty::scalar(t.unit)
            }
            EK::Bin(op, a, b) => {
                let (ta, tb) = (self.ty(a, ctx)?, self.ty(b, ctx)?);
                let lit = |e: &Expr| matches!(&e.k, EK::Num(_, None));
                match op {
                    BinOp::Add | BinOp::Sub => {
                        if ta.vector != tb.vector {
                            return Err(Diag::new("This mixes a vector with a plain number.", e.span).hint("Give the number a direction, such as 2 * up."));
                        }
                        if !same(&ta.unit, &tb.unit) {
                            return Err(Diag::new(format!("This {} two different kinds of thing: {} and {}.", if *op == BinOp::Add { "adds" } else { "subtracts" }, ta.unit.unwrap(), tb.unit.unwrap()), e.span).hint("Both sides must measure the same thing. A factor is probably missing or upside down."));
                        }
                        for (t, o) in [(&ta, b), (&tb, a)] {
                            if let (Some(u), true) = (&t.strict, lit(o)) {
                                return Err(Diag::new(format!("Is this in {u}, or in the base unit?"), o.span).hint(format!("Write the unit, as in {} {u}.", self.prog.text(o.span))));
                            }
                        }
                        // The difference of two temperatures in degC is a plain number of kelvins.
                        let strict = if *op == BinOp::Sub { None } else { ta.strict.or(tb.strict) };
                        Ty { vector: ta.vector, unit: ta.unit.or(tb.unit), strict }
                    }
                    BinOp::Mul | BinOp::Div => {
                        if ta.vector && tb.vector {
                            return Err(Diag::new(if *op == BinOp::Mul { "Two vectors can't be multiplied like numbers." } else { "A vector can't be divided by a vector." }, e.span).hint("Use dot(a, b) for the product along each other."));
                        }
                        if *op == BinOp::Div && tb.vector {
                            return err("I can't divide by a vector.", b.span);
                        }
                        if *op == BinOp::Div && matches!(b.k, EK::Num(v, _) if v == 0.0) {
                            return err("This divides by zero.", b.span);
                        }
                        let ua = if lit(a) { one() } else { ta.unit };
                        let ub = if lit(b) { one() } else { tb.unit };
                        let unit = match (ua, ub) {
                            (Some(a), Some(b)) => Some(a.mul(&b, if *op == BinOp::Mul { 1.0 } else { -1.0 })),
                            _ => None,
                        };
                        Ty { vector: ta.vector || tb.vector, unit, strict: None }
                    }
                    BinOp::Pow => {
                        if ta.vector || tb.vector {
                            return err("Powers are for plain numbers. For the square of a speed, write dot(v, v).", e.span);
                        }
                        if tb.unit.as_ref().is_some_and(|u| !u.is_one()) {
                            return err("A power has to be a plain number.", b.span);
                        }
                        let p = match &b.k {
                            EK::Num(v, None) => Some(*v),
                            _ => None,
                        };
                        Ty::scalar(match (ta.unit, p) {
                            (Some(u), Some(p)) => Some(u.pow(p)),
                            (Some(u), None) if !u.is_one() => return err("Something with a unit can only be raised to a fixed power.", e.span),
                            (u, _) => u,
                        })
                    }
                }
            }
            EK::When(a, c, b) => {
                self.cond(c, ctx)?;
                let ta = self.ty(a, ctx)?;
                match b {
                    None => ta,
                    Some(b) => {
                        let tb = self.ty(b, ctx)?;
                        if ta.vector != tb.vector || !same(&ta.unit, &tb.unit) {
                            return err("The two outcomes measure different kinds of thing.", e.span);
                        }
                        Ty { vector: ta.vector, unit: ta.unit.or(tb.unit), strict: ta.strict.or(tb.strict) }
                    }
                }
            }
            EK::Call(f, args) => return self.call_ty(e, f, args, ctx),
        })
    }

    fn cond(&self, c: &Cond, ctx: Ctx) -> Res<()> {
        match c {
            Cond::And(a, b) | Cond::Or(a, b) => self.cond(a, ctx).and_then(|_| self.cond(b, ctx)),
            Cond::Not(a) => self.cond(a, ctx),
            Cond::Cmp { a, b, soft, span, .. } => {
                let (ta, tb) = (self.ty(a, ctx)?, self.ty(b, ctx)?);
                if ta.vector || tb.vector {
                    return Err(Diag::new("A vector can't be compared.", *span).hint("Compare its speed(), or one part such as .x."));
                }
                if !same(&ta.unit, &tb.unit) {
                    return err(format!("This compares {} with {}.", ta.unit.unwrap(), tb.unit.unwrap()), *span);
                }
                for (t, o) in [(&ta, b), (&tb, a)] {
                    if let (Some(u), EK::Num(_, None)) = (&t.strict, &o.k) {
                        return Err(Diag::new(format!("Is this in {u}, or in the base unit?"), o.span).hint(format!("Write the unit, as in {} {u}.", self.prog.text(o.span))));
                    }
                }
                if let Some(s) = soft {
                    self.ty(s, ctx)?;
                }
                Ok(())
            }
        }
    }

    fn watch_ty(&self, i: usize) -> Res<Ty> {
        let w = &self.prog.watches[i];
        let t = self.ty(&w.e, Ctx::Watch)?;
        let mut unit = t.unit;
        if w.agg == Agg::Total && w.point.is_none() {
            unit = unit.map(|u| u.mul(&Dim::base("m").pow(self.dims as f64), 1.0));
        }
        if w.tally {
            unit = unit.map(|u| u.mul(&Dim::base("s"), 1.0));
        }
        if let Some(u) = &w.unit {
            unit = Some(u.dim.clone());
        }
        let strict = w.unit.as_ref().filter(|u| !u.coherent()).map(|u| u.label.clone()).or(t.strict);
        Ok(Ty { vector: false, unit, strict })
    }

    fn name_ty(&self, e: &Expr, n: &str, primes: u8, ctx: Ctx) -> Res<Ty> {
        let strict = |u: &Option<Unit>| u.as_ref().filter(|u| !u.coherent()).map(|u| u.label.clone());
        let Some(s) = self.syms.get(n) else {
            let mut names: Vec<&str> = self.syms.keys().map(|s| s.as_str()).collect();
            names.sort();
            let shape = ["circle", "rect", "line", "box", "sphere"].contains(&n);
            return Err(Diag::new(format!("I don't know what \"{n}\" is."), e.span).hint(did_you_mean(n, names).unwrap_or(if shape { format!("Shapes need brackets: {n}(...).") } else { "Define it with \"field\", \"param\" or \"let\".".into() })));
        };
        if primes > 0 {
            let Sym::Field(i) = s else { return err(format!("Only a field changes over time, so {n}' has no meaning."), e.span) };
            let second = self.prog.rules.iter().any(|r| r.field == n && r.order == 2);
            if primes > 1 || !second || ctx == Ctx::Init {
                return Err(Diag::new(format!("\"{n}{}\" isn't available here.", "'".repeat(primes as usize)), e.span).hint(format!("You can read {n}' only when the rule sets {n}''.")));
            }
            let f = &self.prog.fields[*i];
            return Ok(Ty { vector: f.kind != FieldKind::Scalar, unit: f.unit.as_ref().map(|u| u.dim.mul(&Dim::base("s"), -1.0)), strict: None });
        }
        Ok(match s {
            Sym::Field(i) => {
                if ctx == Ctx::Init {
                    return Err(Diag::new(format!("This is fixed before the world starts, so it can't use the field \"{n}\"."), e.span).hint("Use x, y, params, numbers and noise()."));
                }
                if ctx == Ctx::Ask {
                    return Err(Diag::new(format!("\"{n}\" has a different value everywhere. Which one do you mean?"), e.span).hint(format!("Watch part of it first: \"watch spot = average {n} in circle(0.5, 0.5, 0.1)\", then ask about spot.")));
                }
                let f = &self.prog.fields[*i];
                Ty { vector: f.kind != FieldKind::Scalar, unit: f.unit.as_ref().map(|u| u.dim.clone()), strict: strict(&f.unit) }
            }
            Sym::Param(i) => {
                let u = &self.prog.params[*i].unit;
                Ty { vector: false, unit: u.as_ref().map(|u| u.dim.clone()), strict: strict(u).filter(|_| u.as_ref().is_some_and(|u| u.offset != 0.0)) }
            }
            Sym::Let(i) => {
                let t = self.let_ty(*i, e.span)?;
                if ctx == Ctx::Init || ctx == Ctx::Ask {
                    self.ty(&self.prog.lets[*i].e, ctx)?; // may it be used here?
                }
                t
            }
            Sym::Prop(i) => self.ty(&self.props[*i].parts[0].0, Ctx::Init)?,
            Sym::Watch(i) => {
                if ctx == Ctx::Ask || ctx == Ctx::Rule {
                    if ctx == Ctx::Rule && self.prog.watches[*i].tally {
                        return err("A tally is only known once the run is over, so a rule can't use it.", e.span);
                    }
                    self.watch_ty(*i)?
                } else {
                    return err(format!("\"{n}\" is something you watch, which can't be used here."), e.span);
                }
            }
            Sym::Coord(_) => Ty::scalar(match &self.prog.space {
                Space::Grid { size: Some(s), .. } if s.iter().any(|s| s.1) => Some(Dim::base("m")),
                Space::Cells { size: Some((_, true)), .. } => Some(Dim::base("m")),
                _ => None,
            }),
            Sym::Time => Ty::scalar(Some(Dim::base("s"))),
            Sym::Pi => Ty::scalar(Some(Dim::one())),
            Sym::Dir(..) => Ty { vector: true, unit: Some(Dim::one()), strict: None },
        })
    }

    fn call_ty(&self, e: &Expr, f: &str, args: &[Expr], ctx: Ctx) -> Res<Ty> {
        if let Some(t) = self.prog.tables.iter().find(|t| t.name == f) {
            if args.len() != 1 {
                return err(format!("The table {f} takes one value."), e.span);
            }
            let (key, val) = (self.ty(&t.points[0].0, Ctx::Init)?, self.ty(&t.points[0].1, Ctx::Init)?);
            let a = self.ty(&args[0], ctx)?;
            if a.vector || !same(&a.unit, &key.unit) {
                return err(format!("The table {f} is looked up by {}.", key.unit.map_or("a number".into(), |u| u.to_string())), args[0].span);
            }
            return Ok(Ty::scalar(val.unit));
        }
        let Some((_, lo, hi, form)) = FUNCTIONS.iter().find(|x| x.0 == f) else {
            let known = FUNCTIONS.iter().map(|x| x.0).chain(self.prog.tables.iter().map(|t| t.name.as_str()));
            return Err(Diag::new(format!("I don't know the function \"{f}\"."), Span { end: e.span.start + f.len() as u32, ..e.span }).hint(did_you_mean(f, known.clone()).unwrap_or(if self.syms.contains_key(f) { format!("\"{f}\" is a value. To multiply, write {f} * (...).") } else { format!("Functions are {}.", known.collect::<Vec<_>>().join(", ")) })));
        };
        if args.len() < *lo || args.len() > *hi {
            return Err(Diag::new(format!("{f} takes {} value{}, but got {}.", if lo == hi { lo.to_string() } else { format!("{lo} to {hi}") }, if *hi == 1 { "" } else { "s" }, args.len()), e.span).hint(format!("Write {form}.")));
        }
        let t: Vec<Ty> = args.iter().map(|a| self.ty(a, ctx)).collect::<Res<_>>()?;
        let spatial = ["lap", "spread", "carry", "grad", "div", "curl", "pressure"].contains(&f);
        if spatial && ctx == Ctx::Init {
            return err(format!("{f}() belongs in a rule, not in something fixed before the world starts."), e.span);
        }
        let metre = Dim::base("m");
        let per = |u: &Option<Dim>, p: f64| u.as_ref().map(|u| u.mul(&metre.pow(p), -1.0));
        let needs = |i: usize, vector: bool| -> Res<()> {
            if t[i].vector == vector {
                return Ok(());
            }
            Err(Diag::new(if vector { format!("{f}() needs a vector here, but this is a plain number.") } else { format!("{f}() needs a plain number here, but this is a vector.") }, args[i].span).hint(format!("Write {form}.")))
        };
        if matches!(self.prog.space, Space::Cells { .. }) && ["grad", "div", "curl"].contains(&f) {
            return err(format!("{f}() needs a grid. Irregular cells have lap(), spread() and carry()."), e.span);
        }
        Ok(match f {
            "lap" => Ty { vector: t[0].vector, unit: per(&t[0].unit, 2.0), strict: None },
            "spread" => {
                needs(0, false)?;
                needs(1, false)?;
                Ty::scalar(match (&t[0].unit, &t[1].unit) {
                    (Some(a), Some(b)) => Some(a.mul(b, 1.0).mul(&metre.pow(2.0), -1.0)),
                    _ => None,
                })
            }
            "carry" => {
                let speed = Some(metre.mul(&Dim::base("s"), -1.0));
                if args.len() == 2 && self.dims > 1 {
                    needs(1, true)?;
                } else {
                    if args.len() != self.dims + 1 && !(self.dims == 1 && args.len() == 2) {
                        return Err(Diag::new(format!("carry() needs {} speeds here, one per direction.", self.dims), e.span).hint(format!("Write {form}.")));
                    }
                    if self.dims > 1 || !t[1].vector {
                        (1..args.len()).try_for_each(|i| needs(i, false))?;
                    }
                }
                for i in 1..args.len() {
                    if !same(&t[i].unit, &speed) && !matches!(args[i].k, EK::Num(..)) {
                        return err(format!("carry() needs a speed in m/s here, but this is {}.", t[i].unit.as_ref().unwrap()), args[i].span);
                    }
                }
                Ty { vector: t[0].vector, unit: t[0].unit.as_ref().map(|u| u.mul(&Dim::base("s"), -1.0)), strict: None }
            }
            "grad" => {
                needs(0, false)?;
                Ty { vector: true, unit: per(&t[0].unit, 1.0), strict: None }
            }
            "div" => {
                needs(0, true)?;
                Ty::scalar(per(&t[0].unit, 1.0))
            }
            "curl" => {
                needs(0, true)?;
                if self.dims == 1 {
                    return err("Nothing can spin in one dimension.", e.span);
                }
                Ty::scalar(per(&t[0].unit, 1.0))
            }
            "speed" => {
                needs(0, true)?;
                Ty::scalar(t[0].unit.clone())
            }
            "dot" => {
                needs(0, true)?;
                needs(1, true)?;
                Ty::scalar(match (&t[0].unit, &t[1].unit) {
                    (Some(a), Some(b)) => Some(a.mul(b, 1.0)),
                    _ => None,
                })
            }
            "pressure" => {
                let ok = matches!(&args[0].k, EK::Name(n, 0) if matches!(self.syms.get(n), Some(Sym::Field(i)) if self.prog.fields[*i].kind == FieldKind::Flow));
                if !ok {
                    return err("pressure() is only known for a flow.", args[0].span);
                }
                Ty::scalar(t[0].unit.as_ref().map(|u| u.pow(2.0)))
            }
            _ => {
                for i in 0..args.len() {
                    needs(i, false)?;
                }
                match f {
                    "abs" | "floor" => Ty::scalar(t[0].unit.clone()),
                    "step" => Ty::scalar(Some(Dim::one())),
                    "min" | "max" | "clamp" | "mod" => {
                        let mut unit = None;
                        for (a, t) in args.iter().zip(&t) {
                            if !same(&unit, &t.unit) {
                                return err(format!("{f}() compares {} with {}.", unit.unwrap(), t.unit.as_ref().unwrap()), a.span);
                            }
                            unit = unit.or(t.unit.clone());
                        }
                        Ty::scalar(unit)
                    }
                    "sqrt" => Ty::scalar(t[0].unit.as_ref().map(|u| u.pow(0.5))),
                    "noise" => Ty::scalar(Some(Dim::one())),
                    _ => {
                        if t[0].unit.as_ref().is_some_and(|u| !u.is_one()) {
                            return Err(Diag::new(format!("{f}() needs a plain number, but this is in {}.", t[0].unit.as_ref().unwrap()), args[0].span).hint("Divide it by something that measures the same thing first."));
                        }
                        Ty::scalar(Some(Dim::one()))
                    }
                }
            }
        })
    }
}

/// Checks questions typed after the program was compiled.
pub fn check_questions(c: &Checked, qs: &mut [Question]) -> Res<()> {
    let k = Checker { prog: &c.prog, syms: &c.syms, props: &c.props, dims: c.dims, lets: RefCell::new(vec![None; c.prog.lets.len()]), warnings: RefCell::new(vec![]) };
    let mut fix = Fixes::default();
    k.questions(qs, &mut fix)?;
    fix_questions(qs, &fix.goals, &fix.place);
    Ok(())
}

/// What kind of thing an expression is, in words.
pub fn describe(c: &Checked, e: &Expr) -> Option<String> {
    let k = Checker { prog: &c.prog, syms: &c.syms, props: &c.props, dims: c.dims, lets: RefCell::new(vec![None; c.prog.lets.len()]), warnings: RefCell::new(vec![]) };
    let t = k.ty(e, Ctx::Rule).ok()?;
    let what = if matches!(e.k, EK::Shape(_)) { return Some("A shape: 1 inside, 0 outside.".into()) } else if t.vector { "A vector" } else { "A value" };
    Some(t.unit.map_or(format!("{what}."), |u| format!("{what} in {u}.").replace("in a plain number", "without a unit")))
}

/// The value of an expression made only of numbers and params.
pub fn constant(e: &Expr, syms: &HashMap<String, Sym>, lets: &[Let], p: &[f64]) -> Option<f64> {
    let go = |e: &Expr| constant(e, syms, lets, p);
    Some(match &e.k {
        EK::Num(v, u) => u.as_ref().map_or(*v, |u| u.si(*v)),
        EK::Neg(a) => -go(a)?,
        EK::Name(n, 0) => match syms.get(n)? {
            Sym::Param(i) => *p.get(*i)?,
            Sym::Let(i) => go(&lets[*i].e)?,
            Sym::Pi => std::f64::consts::PI,
            _ => return None,
        },
        EK::Bin(op, a, b) => {
            let (a, b) = (go(a)?, go(b)?);
            match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                BinOp::Div => a / b,
                BinOp::Pow => maths::pow(a, b),
            }
        }
        EK::Call(f, v) => {
            let v: Vec<f64> = v.iter().map(go).collect::<Option<_>>()?;
            match (f.as_str(), v.as_slice()) {
                ("sqrt", [a]) => a.sqrt(),
                ("exp", [a]) => maths::exp(*a),
                ("log", [a]) => maths::log(*a),
                ("sin", [a]) => maths::sin(*a),
                ("cos", [a]) => maths::cos(*a),
                ("abs", [a]) => a.abs(),
                ("min", [a, b]) => a.min(*b),
                ("max", [a, b]) => a.max(*b),
                _ => return None,
            }
        }
        _ => return None,
    })
}
