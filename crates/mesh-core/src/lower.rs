//! Physics to kernels.
//!
//! Plain fields live at cell centres and vectors live on cell faces (a staggered grid), so a
//! gradient lands exactly where a velocity is needed and what leaves one cell enters the
//! next. This module turns every rule into kernels plus a short list of operations that
//! make up one time step. The step comes in two forms: one that does everything explicitly,
//! and one that solves for diffusion implicitly so it can take much longer steps.

use crate::ast::*;
use crate::check::{constant, Checked, Sym};
use crate::diag::{Diag, Res, Span};
use crate::grid::{Grid, Range};
use crate::kir::*;
use std::collections::HashMap;

/// Facts about the world that never carry influence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Geo {
    Pos(u8),
    /// 1 where there is no wall.
    Open,
    /// 1 where something can pass through the lower face of a cell in this direction.
    /// `lo` and `hi`: whether the ends of the world count as passable.
    Pass { d: u8, lo: bool, hi: bool },
    /// 1 where face c of a vector is free to change; ends are passable where the world is open.
    Free { slot: u16, d: u8 },
    /// 1 where a face lies wholly inside a wall.
    Solid(u8),
    /// 1 where the i-th `hold` applies, at centres or on faces.
    Held(u16),
    HeldFace(u16, u8),
    /// 1 in the layer of cells along a side.
    Edge { d: u8, hi: bool },
    InvArea,
    NbrW(u8),
    NbrFace(u8),
    NbrX(u8),
    NbrY(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BufKind {
    Geo(Geo),
    /// Worked out once per run from parameters: shapes, materials, noise.
    Fixed,
    State(u16),
    Next(u16),
    Temp,
}

/// How the ghost cells of a buffer are filled from its interior.
#[derive(Clone, Copy, Debug)]
pub struct Fill {
    pub buf: Buf,
    /// For a face-centred buffer, its direction.
    pub face: Option<u8>,
    /// Sign of the mirror image at each side: -1 makes the value vanish at the wall.
    pub sign: [[f64; 2]; 3],
}

#[derive(Clone, Debug)]
pub enum StepOp {
    Kernel { k: usize, range: Range },
    Fill(Fill),
    /// Solves (1/c + d + sum w) x - sum w x_neighbour = u/c + r.
    Diffuse { u: Buf, c: Buf, d: Buf, r: Buf, w: [Buf; 3], x: Buf, held: bool },
    /// Makes v free of divergence by subtracting a pressure gradient.
    Project { v: [Buf; 3], out: [Buf; 3], p: Buf, guess: Buf, free: [Buf; 3], open: bool },
    /// Reads watch w into its parameter slot.
    Signal(usize),
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub name: String,
    pub field: usize,
    /// Which part of a vector; None for a plain field.
    pub comp: Option<u8>,
    pub velocity: bool,
    pub pressure: bool,
    pub state: Buf,
    pub next: Buf,
    /// False if nothing in the program ever changes it.
    pub moves: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermKind {
    Term,
    Start,
    Hold,
}

/// A piece of the program that can be switched off: a term of a rule, a start or a hold.
#[derive(Clone, Debug)]
pub struct Term {
    pub kind: TermKind,
    pub label: String,
    pub field: String,
    pub span: Span,
    pub sw: usize,
}

#[derive(Clone, Debug)]
pub enum Limit {
    /// A rate r: the step must stay below 2 / r.
    Rate(usize),
    /// Quantities that push each other back and forth, like pressure and velocity in sound.
    /// With w^2 = sum of a * (sum of b) over the couplings, the step must stay below 2 / w.
    /// `usize::MAX` stands for a coupling of exactly 1.
    Swing(Vec<(usize, Vec<usize>)>),
}

#[derive(Clone, Debug, Default)]
pub struct Bounds {
    pub ops: Vec<StepOp>,
    pub limits: Vec<Limit>,
    /// Whether the limit depends on the state, or can be found once.
    pub varies: bool,
}

#[derive(Clone, Debug)]
pub struct WatchL {
    pub ops: Vec<StepOp>,
    pub value: Buf,
    /// How much of each cell belongs to the watched region.
    pub cover: Option<Buf>,
    pub agg: Agg,
    pub tally: bool,
    /// Its parameter slot, if a rule reads it.
    pub signal: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct ShowL {
    pub ops: Vec<StepOp>,
    pub value: Buf,
    pub palette: String,
    pub text: String,
    /// For a vector field, its buffers on faces.
    pub vector: Option<[Buf; 3]>,
}

pub struct Lowered {
    pub grid: Grid,
    pub bufs: Vec<(String, BufKind)>,
    pub kernels: Vec<Kernel>,
    pub slots: Vec<Slot>,
    pub terms: Vec<Term>,
    /// Values of every parameter slot at the start: params, switches (all 1), signals, scratch, t, dt.
    pub p0: Vec<f64>,
    pub names: Vec<String>,
    pub user: usize,
    pub t: usize,
    pub dt: usize,
    pub fixed: Vec<StepOp>,
    pub init: Vec<StepOp>,
    pub refresh: Vec<StepOp>,
    pub explicit: Vec<StepOp>,
    pub implicit: Option<Vec<StepOp>>,
    pub bounds: Bounds,
    pub bounds_implicit: Bounds,
    pub watches: Vec<WatchL>,
    pub shows: Vec<ShowL>,
    /// For each field with a first-order rule: operations that total up each of its terms.
    pub budgets: Vec<(usize, Vec<StepOp>, Vec<usize>)>,
    pub has_flow: bool,
    pub has_vector: bool,
    pub has_second: bool,
    pub leapfrog: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Pos {
    C(At),
    F(u8, [i8; 3]),
}

const O: [i8; 3] = [0; 3];
fn plus(o: [i8; 3], d: u8, k: i8) -> [i8; 3] {
    let mut o = o;
    o[d as usize] += k;
    o
}

struct Lower<'a> {
    c: &'a Checked,
    grid: Grid,
    bufs: Vec<(String, BufKind)>,
    geo: HashMap<Geo, Buf>,
    kernels: Vec<Kernel>,
    slots: Vec<Slot>,
    terms: Vec<Term>,
    p0: Vec<f64>,
    names: Vec<String>,
    t: usize,
    dt: usize,
    signals: HashMap<usize, usize>,
    b: Build,
    memo: HashMap<(usize, u8, Pos), Id>,
    /// Which buffer currently holds each slot.
    cur: Vec<Buf>,
    ops: Vec<StepOp>,
    fixed: Vec<StepOp>,
    fixed_of: HashMap<usize, Buf>,
    temp_of: HashMap<(usize, u8), Buf>,
    /// For bounds: how strongly each temporary depends on each slot.
    temp_gain: HashMap<Buf, Vec<(usize, usize)>>,
    walls: bool,
    has_sizes: bool,
}

/// Whether two fields push each other through their shapes, the way the two halves of a wave
/// function do. Such a pair swings for ever, and only taking turns keeps it from growing.
fn swinging(c: &Checked) -> bool {
    let n = c.prog.fields.len();
    let mut push = vec![vec![false; n]; n];
    fn look(c: &Checked, e: &Expr, inside: bool, hit: &mut dyn FnMut(usize)) {
        crate::ast::walk(e, &mut |x| match &x.k {
            EK::Name(f, 0) => match c.syms.get(f) {
                Some(Sym::Field(i)) if inside => hit(*i),
                Some(Sym::Let(i)) => look(c, &c.prog.lets[*i].e, inside, hit),
                _ => {}
            },
            EK::Call(f, v) if !inside && matches!(f.as_str(), "lap" | "spread" | "grad" | "div") => v.iter().for_each(|a| look(c, a, true, hit)),
            _ => {}
        });
    }
    for r in &c.prog.rules {
        if let Some(Sym::Field(i)) = c.syms.get(&r.field) {
            look(c, &r.e, false, &mut |j| push[*i][j] = true);
        }
    }
    (0..n).any(|i| (0..i).any(|j| push[i][j] && push[j][i]))
}

pub fn lower(c: &Checked) -> Res<Lowered> {
    let split: Vec<Vec<(f64, Expr)>> = c
        .prog
        .rules
        .iter()
        .map(|r| {
            let mut v = vec![];
            split_terms(&r.e, 1.0, &mut v);
            v
        })
        .collect();
    let grid = Grid::new(&c.prog.space);
    let l = Lower {
        c,
        grid,
        bufs: vec![],
        geo: HashMap::new(),
        kernels: vec![],
        slots: vec![],
        terms: vec![],
        p0: c.prog.params.iter().map(|p| p.value).collect(),
        names: c.prog.params.iter().map(|p| p.name.clone()).collect(),
        t: 0,
        dt: 0,
        signals: HashMap::new(),
        b: Build::default(),
        memo: HashMap::new(),
        cur: vec![],
        ops: vec![],
        fixed: vec![],
        fixed_of: HashMap::new(),
        temp_of: HashMap::new(),
        temp_gain: HashMap::new(),
        walls: !c.prog.walls.is_empty(),
        has_sizes: matches!(&c.prog.space, Space::Grid { size: Some(_), .. } | Space::Cells { size: Some(_), .. }),
    };
    l.run(&split)
}

/// Splits a rule into the terms it adds up, with their signs.
pub fn split_terms(e: &Expr, sign: f64, out: &mut Vec<(f64, Expr)>) {
    match &e.k {
        EK::Bin(BinOp::Add, a, b) => {
            split_terms(a, sign, out);
            split_terms(b, sign, out);
        }
        EK::Bin(BinOp::Sub, a, b) => {
            split_terms(a, sign, out);
            split_terms(b, -sign, out);
        }
        EK::Neg(a) => split_terms(a, -sign, out),
        _ => match strip_lead(e) {
            Some(p) => out.push((-sign, p)),
            None => out.push((sign, e.clone())),
        },
    }
}
/// `-k * u` reads as "minus k * u".
fn strip_lead(e: &Expr) -> Option<Expr> {
    match &e.k {
        EK::Neg(a) => Some((**a).clone()),
        EK::Bin(o @ (BinOp::Mul | BinOp::Div), a, b) => strip_lead(a).map(|a| Expr { span: Span { start: a.span.start, ..e.span }, k: EK::Bin(*o, Box::new(a), b.clone()) }),
        _ => None,
    }
}

/// A factor of a term: the expression, and whether it divides.
fn factors<'a>(e: &'a Expr, inv: bool, out: &mut Vec<(&'a Expr, bool)>) {
    match &e.k {
        EK::Bin(BinOp::Mul, a, b) => {
            factors(a, inv, out);
            factors(b, inv, out);
        }
        EK::Bin(BinOp::Div, a, b) => {
            factors(a, inv, out);
            factors(b, !inv, out);
        }
        _ => out.push((e, inv)),
    }
}

impl<'a> Lower<'a> {
    fn dims(&self) -> u8 {
        self.grid.dims as u8
    }
    fn tiled(&self) -> bool {
        self.grid.cells.is_some()
    }

    // ---- buffers and kernels ----------------------------------------------

    fn buf(&mut self, name: impl Into<String>, kind: BufKind) -> Buf {
        self.bufs.push((name.into(), kind));
        self.bufs.len() as Buf - 1
    }
    fn geo_buf(&mut self, g: Geo) -> Buf {
        if let Some(b) = self.geo.get(&g) {
            return *b;
        }
        let name = match g {
            Geo::Pos(d) => ["x", "y", "z"][d as usize].to_string(),
            g => format!("{g:?}").to_lowercase().replace(' ', ""),
        };
        let b = self.buf(name, BufKind::Geo(g));
        self.geo.insert(g, b);
        b
    }
    fn geo(&mut self, g: Geo, at: At) -> Id {
        let one = match g {
            Geo::Open => !self.walls,
            Geo::Pass { d, .. } => !self.walls && self.grid.wrap[d as usize],
            _ => false,
        };
        if one {
            return self.b.num(1.0);
        }
        if matches!(g, Geo::Solid(_)) && !self.walls {
            return self.b.num(0.0);
        }
        let b = self.geo_buf(g);
        self.b.load(b, at)
    }
    fn slot_p(&mut self, name: impl Into<String>, v: f64) -> usize {
        self.p0.push(v);
        self.names.push(name.into());
        self.p0.len() - 1
    }
    /// Starts a kernel, returning what was being built.
    fn open(&mut self) -> (Build, HashMap<(usize, u8, Pos), Id>) {
        (std::mem::take(&mut self.b), std::mem::take(&mut self.memo))
    }
    fn close(&mut self, name: impl Into<String>, saved: (Build, HashMap<(usize, u8, Pos), Id>)) -> usize {
        let b = std::mem::replace(&mut self.b, saved.0);
        self.memo = saved.1;
        self.kernels.push(b.finish(name));
        self.kernels.len() - 1
    }
    fn emit(&mut self, name: impl Into<String>, range: Range, saved: (Build, HashMap<(usize, u8, Pos), Id>)) {
        let k = self.close(name, saved);
        self.ops.push(StepOp::Kernel { k, range });
    }
    fn take_ops(&mut self) -> Vec<StepOp> {
        self.temp_of.clear();
        std::mem::take(&mut self.ops)
    }
    fn mirror(&self, buf: Buf) -> StepOp {
        StepOp::Fill(Fill { buf, face: None, sign: [[1.0; 2]; 3] })
    }

    // ---- questions about expressions ----------------------------------------

    fn sym(&self, n: &str) -> Sym {
        self.c.syms[n]
    }
    fn through_lets(&self, e: &'a Expr, f: &mut dyn FnMut(&'a Expr)) {
        let c: &'a Checked = self.c;
        let mut stack = vec![e];
        while let Some(e) = stack.pop() {
            walk(e, &mut |x| {
                f(x);
                if let EK::Name(n, 0) = &x.k {
                    match c.syms.get(n) {
                        Some(Sym::Let(i)) => stack.push(&c.prog.lets[*i].e),
                        Some(Sym::Prop(i)) => c.props[*i].parts.iter().for_each(|p| stack.push(&p.0)),
                        _ => {}
                    }
                }
            });
        }
    }
    fn uses(&self, e: &'a Expr, names: &[&str]) -> bool {
        let mut hit = false;
        self.through_lets(e, &mut |x| hit |= matches!(&x.k, EK::Call(f, _) if names.contains(&f.as_str())));
        hit
    }
    fn fields_in(&self, e: &'a Expr) -> Vec<usize> {
        let mut v = vec![];
        self.through_lets(e, &mut |x| {
            if let EK::Name(n, _) = &x.k {
                if let Some(Sym::Field(i)) = self.c.syms.get(n) {
                    if !v.contains(i) {
                        v.push(*i);
                    }
                }
            }
        });
        v
    }
    /// Which ends of the world count as passable for something made from these fields.
    fn ends(&self, fields: &[usize], d: u8, moving: bool) -> (bool, bool) {
        let mut r = (false, false);
        let mut mark = |s: &Side| {
            if s.dim == d {
                if s.hi {
                    r.1 = true
                } else {
                    r.0 = true
                }
            }
        };
        for h in &self.c.prog.holds {
            if let Place::Sides(v) = &h.place {
                if fields.iter().any(|f| self.c.prog.fields[*f].name == h.field && self.c.prog.fields[*f].kind == FieldKind::Scalar) {
                    v.iter().for_each(&mut mark);
                }
            }
        }
        if moving {
            self.c.prog.opens.iter().for_each(|o| mark(&o.0));
        }
        r
    }
    fn slot_of(&self, field: usize, comp: Option<u8>, velocity: bool) -> usize {
        self.slots.iter().position(|s| s.field == field && s.comp == comp && s.velocity == velocity && !s.pressure).expect("slot")
    }

    // ---- scenery: shapes, materials, noise -----------------------------------

    /// A buffer worked out once at the start of a run.
    fn fixed(&mut self, key: usize, name: &str, make: impl FnOnce(&mut Self) -> Res<Id>) -> Res<Buf> {
        if let Some(b) = self.fixed_of.get(&key) {
            return Ok(*b);
        }
        let saved = self.open();
        let v = make(self)?;
        let buf = self.buf(name, BufKind::Fixed);
        self.b.store(buf, HERE, Mode::Set, v);
        let k = self.close(name, saved);
        self.fixed.push(StepOp::Kernel { k, range: Range::Cells });
        if !self.tiled() {
            self.fixed.push(self.mirror(buf));
        }
        self.fixed_of.insert(key, buf);
        Ok(buf)
    }

    /// Fraction of the current cell that a shape covers.
    fn cover(&mut self, s: &'a Shape) -> Res<Id> {
        let h = self.grid.h;
        let v = |l: &mut Self, v: &'a [Expr]| -> Res<Vec<Id>> { v.iter().map(|e| l.scalar(e, Pos::C(HERE))).collect() };
        let pos = |l: &mut Self, d: u8| l.geo(Geo::Pos(d), HERE);
        // From 0 to 1. An edge that lies exactly between two cells is about to leave one and to
        // enter the other; which happens depends on the way it moves. Each counts half there, so
        // that the slope is the average of both ways instead of an accident of rounding.
        let ramp = |l: &mut Self, a: Id| {
            let (z, o, half, tiny) = (l.b.num(0.0), l.b.num(1.0), l.b.num(0.5), l.b.num(1e-9));
            let m = l.b.bin(Bi::Max, a, z);
            let m = l.b.bin(Bi::Min, m, o);
            let low = l.b.scale(a, 0.5);
            let high = l.b.add(low, half);
            let (p, q) = (l.b.un(Un::Abs, a), l.b.sub(a, o));
            let q = l.b.un(Un::Abs, q);
            let (p, q) = (l.b.bin(Bi::Gt, tiny, p), l.b.bin(Bi::Gt, tiny, q));
            let m = l.b.select(q, high, m);
            l.b.select(p, low, m)
        };
        let slab = |l: &mut Self, x: Id, a: Id, b: Id| {
            let (lo, hi) = (l.b.bin(Bi::Min, a, b), l.b.bin(Bi::Max, a, b));
            let half = l.b.num(h / 2.0);
            let start = l.b.sub(x, half);
            let mut part = [start; 2];
            for (p, e) in part.iter_mut().zip([lo, hi]) {
                let u = l.b.sub(e, start);
                let u = l.b.scale(u, 1.0 / h);
                *p = ramp(l, u);
            }
            l.b.sub(part[1], part[0])
        };
        let round = |l: &mut Self, c: &[Id], r: Id| {
            let mut q = l.b.num(0.0);
            for (d, c) in c.iter().enumerate() {
                let x = l.geo(Geo::Pos(d as u8), HERE);
                let u = l.b.sub(x, *c);
                let u = l.b.mul(u, u);
                q = l.b.add(q, u);
            }
            let q = l.b.un(Un::Sqrt, q);
            let s = l.b.sub(r, q);
            let s = l.b.scale(s, 1.0 / h);
            let half = l.b.num(0.5);
            let s = l.b.add(s, half);
            ramp(l, s)
        };
        Ok(match s {
            Shape::Rect(e) => {
                let a = v(self, e)?;
                let x = pos(self, 0);
                let p = slab(self, x, a[0], a[2]);
                if self.dims() == 1 {
                    return Ok(p);
                }
                let y = pos(self, 1);
                let q = slab(self, y, a[1], a[3]);
                self.b.mul(p, q)
            }
            Shape::Cuboid(e) => {
                let a = v(self, e)?;
                let mut m = self.b.num(1.0);
                for d in 0..3 {
                    let x = pos(self, d);
                    let s = slab(self, x, a[d as usize], a[d as usize + 3]);
                    m = self.b.mul(m, s);
                }
                m
            }
            Shape::Circle(e) => {
                let a = v(self, e)?;
                round(self, &a[..self.grid.dims.min(2)], a[2])
            }
            Shape::Sphere(e) => {
                let a = v(self, e)?;
                round(self, &a[..3], a[3])
            }
            Shape::Line(e) => {
                let a = v(self, e)?;
                let (x, y) = (pos(self, 0), pos(self, 1));
                let (ex, ey) = (self.b.sub(a[2], a[0]), self.b.sub(a[3], a[1]));
                let (px, py) = (self.b.sub(x, a[0]), self.b.sub(y, a[1]));
                let (xx, yy) = (self.b.mul(ex, ex), self.b.mul(ey, ey));
                let len = self.b.add(xx, yy);
                let tiny = self.b.num(1e-18);
                let len = self.b.bin(Bi::Max, len, tiny);
                let (u, w) = (self.b.mul(px, ex), self.b.mul(py, ey));
                let t = self.b.add(u, w);
                let t = self.b.div(t, len);
                let t = ramp(self, t);
                let (tx, ty) = (self.b.mul(t, ex), self.b.mul(t, ey));
                let (qx, qy) = (self.b.sub(px, tx), self.b.sub(py, ty));
                let (qx, qy) = (self.b.mul(qx, qx), self.b.mul(qy, qy));
                let q = self.b.add(qx, qy);
                let q = self.b.un(Un::Sqrt, q);
                let half = self.b.scale(a[4], 0.5);
                let s = self.b.sub(half, q);
                let s = self.b.scale(s, 1.0 / h);
                let half = self.b.num(0.5);
                let s = self.b.add(s, half);
                ramp(self, s)
            }
            Shape::Any(x, y) => {
                let (p, q) = (self.cover(x)?, self.cover(y)?);
                self.b.bin(Bi::Max, p, q)
            }
            Shape::Both(x, y) => {
                let (p, q) = (self.cover(x)?, self.cover(y)?);
                self.b.bin(Bi::Min, p, q)
            }
            Shape::Outside(x) => {
                let (one, p) = (self.b.num(1.0), self.cover(x)?);
                self.b.sub(one, p)
            }
        })
    }

    fn cover_buf(&mut self, s: &'a Shape, name: &str) -> Res<Buf> {
        self.fixed(s as *const Shape as usize, name, |l| {
            let v = l.cover(s)?;
            let o = l.geo(Geo::Open, HERE);
            Ok(l.b.mul(v, o))
        })
    }

    fn prop_buf(&mut self, i: usize) -> Res<Buf> {
        let p = &self.c.props[i];
        // Layers one behind the other add their resistances, so where a boundary falls inside a
        // cell of a one-dimensional world, conductivities are averaged that way. The total is
        // then exact wherever the boundary is, and smooth when it moves.
        let mut series = false;
        if self.dims() == 1 {
            let c: &'a Checked = self.c;
            for r in &c.prog.rules {
                self.through_lets(&r.e, &mut |x| {
                    if let EK::Call(f, v) = &x.k {
                        series |= f == "spread" && v.len() > 1 && matches!(&v[1].k, EK::Name(n, 0) if *n == p.name);
                    }
                });
            }
        }
        self.fixed(p as *const _ as usize, &p.name, |l| {
            let mut v = l.b.num(0.0);
            for (e, within) in &p.parts {
                let x = l.scalar(e, Pos::C(HERE))?;
                v = match within {
                    None => x,
                    Some(s) if series => {
                        let m = l.cover(s)?;
                        let (one, zero) = (l.b.num(1.0), l.b.num(0.0));
                        let rest = l.b.sub(one, m);
                        let (a, b) = (l.b.div(rest, v), l.b.div(m, x));
                        let r = l.b.add(a, b);
                        let mixed = l.b.div(one, r);
                        let both = l.b.mul(v, x);
                        let both = l.b.bin(Bi::Gt, both, zero);
                        let zero = l.b.mul(rest, v); // one of them lets nothing through
                        l.b.select(both, mixed, zero)
                    }
                    Some(s) => {
                        let m = l.cover(s)?;
                        let d = l.b.sub(x, v);
                        let d = l.b.mul(m, d);
                        l.b.add(v, d)
                    }
                };
            }
            Ok(v)
        })
    }

    // ---- plain values ---------------------------------------------------------

    fn mean(&mut self, a: Id, b: Id) -> Id {
        let s = self.b.add(a, b);
        self.b.scale(s, 0.5)
    }

    fn scalar(&mut self, e: &'a Expr, at: Pos) -> Res<Id> {
        let key = (e as *const Expr as usize, 9, at);
        if let Some(i) = self.memo.get(&key) {
            return Ok(*i);
        }
        let r = self.scalar_new(e, at)?;
        self.memo.insert(key, r);
        Ok(r)
    }

    /// Something stored at centres, read at a centre or averaged onto a face.
    fn centred(&mut self, buf: Buf, at: Pos) -> Id {
        match at {
            Pos::C(a) => self.b.load(buf, a),
            Pos::F(d, o) => {
                let (p, q) = (self.b.load(buf, At::Off(plus(o, d, -1))), self.b.load(buf, At::Off(o)));
                self.mean(p, q)
            }
        }
    }

    fn scalar_new(&mut self, e: &'a Expr, at: Pos) -> Res<Id> {
        let c: &'a Checked = self.c;
        Ok(match &e.k {
            EK::Num(v, u) => self.b.num(u.as_ref().map_or(*v, |u| u.si(*v))),
            EK::Neg(a) => {
                let a = self.scalar(a, at)?;
                self.b.un(Un::Neg, a)
            }
            EK::Bin(op, a, b) => {
                let (a, b) = (self.scalar(a, at)?, self.scalar(b, at)?);
                let o = match op {
                    BinOp::Add => Bi::Add,
                    BinOp::Sub => Bi::Sub,
                    BinOp::Mul => Bi::Mul,
                    BinOp::Div => Bi::Div,
                    BinOp::Pow => Bi::Pow,
                };
                self.b.bin(o, a, b)
            }
            EK::When(a, k, b) => {
                let k = self.cond(k, at)?;
                let x = self.scalar(a, at)?;
                let y = match b {
                    Some(b) => self.scalar(b, at)?,
                    None => self.b.num(0.0),
                };
                let d = self.b.sub(x, y);
                let d = self.b.mul(k, d);
                self.b.add(y, d)
            }
            EK::Shape(s) => {
                let b = self.cover_buf(s, c.prog.text(e.span))?;
                self.centred(b, at)
            }
            EK::Name(n, primes) => match self.sym(n) {
                Sym::Field(f) => {
                    let s = self.slot_of(f, None, *primes == 1);
                    self.centred(self.cur[s], at)
                }
                Sym::Param(i) => self.b.param(i),
                Sym::Let(i) => self.scalar(&c.prog.lets[i].e, at)?,
                Sym::Prop(i) => {
                    let b = self.prop_buf(i)?;
                    self.centred(b, at)
                }
                Sym::Watch(i) => {
                    let p = self.signals[&i];
                    self.b.param(p)
                }
                Sym::Coord(d) => match at {
                    Pos::C(a) => self.geo(Geo::Pos(d), a),
                    Pos::F(f, o) => {
                        let x = self.geo(Geo::Pos(d), At::Off(o));
                        let half = self.b.num(if f == d { self.grid.h / 2.0 } else { 0.0 });
                        self.b.sub(x, half)
                    }
                },
                Sym::Time => self.b.param(self.t),
                Sym::Pi => self.b.num(std::f64::consts::PI),
                Sym::Dir(..) => return Err(Diag::new("This is a direction, not a number.", e.span)),
            },
            EK::Dot(v, d) => match at {
                Pos::F(f, o) if f == *d => self.vector(v, *d, o)?,
                Pos::C(At::Off(o)) => {
                    let (p, q) = (self.vector(v, *d, o)?, self.vector(v, *d, plus(o, *d, 1))?);
                    self.mean(p, q)
                }
                _ => self.averaged(e, at)?,
            },
            EK::Call(f, args) => self.call(e, f, args, at)?,
            EK::Vec(_) | EK::Reading(..) => return Err(Diag::new("I expected a plain number here.", e.span)),
        })
    }

    /// Evaluates at the two centres beside a face and takes the mean.
    fn averaged(&mut self, e: &'a Expr, at: Pos) -> Res<Id> {
        let Pos::F(d, o) = at else { return Err(Diag::new("This can't be worked out on irregular cells.", e.span)) };
        let (p, q) = (self.scalar(e, Pos::C(At::Off(plus(o, d, -1))))?, self.scalar(e, Pos::C(At::Off(o)))?);
        Ok(self.mean(p, q))
    }

    /// Thresholds are steep S-curves, so influence can be traced through them.
    fn cond(&mut self, k: &'a Cond, at: Pos) -> Res<Id> {
        Ok(match k {
            Cond::And(a, b) => {
                let (a, b) = (self.cond(a, at)?, self.cond(b, at)?);
                self.b.mul(a, b)
            }
            Cond::Or(a, b) => {
                let (a, b) = (self.cond(a, at)?, self.cond(b, at)?);
                let (s, p) = (self.b.add(a, b), self.b.mul(a, b));
                self.b.sub(s, p)
            }
            Cond::Not(a) => {
                let (one, a) = (self.b.num(1.0), self.cond(a, at)?);
                self.b.sub(one, a)
            }
            Cond::Cmp { gt, a, b, soft, .. } => {
                let (x, y) = (self.scalar(a, at)?, self.scalar(b, at)?);
                let d = if *gt { self.b.sub(x, y) } else { self.b.sub(y, x) };
                if soft.is_none() && self.scenery(a) && self.scenery(b) {
                    // Nothing to trace through: position and time can switch cleanly.
                    let z = self.b.num(0.0);
                    return Ok(self.b.bin(Bi::Gt, d, z));
                }
                let width = match soft {
                    Some(s) => self.scalar(s, at)?,
                    None => {
                        let offset = |e: &Expr| if let EK::Num(_, Some(u)) = &e.k { u.offset } else { 0.0 };
                        let lit = |e: &Expr| constant(e, &self.c.syms, &self.c.prog.lets, &self.p0).map(|v| v - offset(e));
                        let v = lit(b).or_else(|| lit(a)).unwrap_or(1.0);
                        self.b.num((v.abs() * 0.05).max(1e-3) / 4.0)
                    }
                };
                let r = self.b.div(d, width);
                let r = self.b.un(Un::Neg, r);
                let (hi, lo) = (self.b.num(60.0), self.b.num(-60.0));
                let r = self.b.bin(Bi::Min, r, hi);
                let r = self.b.bin(Bi::Max, r, lo);
                let r = self.b.un(Un::Exp, r);
                let one = self.b.num(1.0);
                let r = self.b.add(one, r);
                self.b.div(one, r)
            }
        })
    }

    /// True for expressions of position, time and numbers only.
    fn scenery(&self, e: &'a Expr) -> bool {
        let mut ok = true;
        self.through_lets(e, &mut |x| match &x.k {
            EK::Name(n, _) => ok &= matches!(self.c.syms.get(n), Some(Sym::Coord(_) | Sym::Time | Sym::Pi | Sym::Let(_))),
            EK::Shape(_) | EK::Dot(..) | EK::Vec(_) => ok = false,
            _ => {}
        });
        ok
    }

    fn call(&mut self, e: &'a Expr, f: &str, args: &'a [Expr], at: Pos) -> Res<Id> {
        let c: &'a Checked = self.c;
        if let Some(t) = c.prog.tables.iter().find(|t| t.name == f) {
            let mut pts = vec![];
            for (a, b) in &t.points {
                let get = |e: &Expr| constant(e, &c.syms, &c.prog.lets, &[]).ok_or_else(|| Diag::new("The entries of a table have to be plain numbers.", e.span));
                pts.push((get(a)?, get(b)?));
            }
            if pts.windows(2).any(|w| w[1].0 <= w[0].0) {
                return Err(Diag::new(format!("The entries of the table {f} have to be in increasing order."), t.span));
            }
            let x = self.scalar(&args[0], at)?;
            let mut v = self.b.num(pts[0].1);
            for w in pts.windows(2) {
                let (a, b) = (self.b.num(w[0].0), self.b.num(w[1].0));
                let q = self.b.bin(Bi::Max, x, a);
                let q = self.b.bin(Bi::Min, q, b);
                let q = self.b.sub(q, a);
                let q = self.b.scale(q, (w[1].1 - w[0].1) / (w[1].0 - w[0].0));
                v = self.b.add(v, q);
            }
            return Ok(v);
        }
        let un = match f {
            "sin" => Some(Un::Sin),
            "cos" => Some(Un::Cos),
            "tan" => Some(Un::Tan),
            "exp" => Some(Un::Exp),
            "log" => Some(Un::Log),
            "sqrt" => Some(Un::Sqrt),
            "abs" => Some(Un::Abs),
            "tanh" => Some(Un::Tanh),
            "floor" => Some(Un::Floor),
            _ => None,
        };
        if let Some(u) = un {
            let a = self.scalar(&args[0], at)?;
            return Ok(self.b.un(u, a));
        }
        match f {
            "min" | "max" => {
                let o = if f == "min" { Bi::Min } else { Bi::Max };
                let mut v = self.scalar(&args[0], at)?;
                for a in &args[1..] {
                    let a = self.scalar(a, at)?;
                    v = self.b.bin(o, v, a);
                }
                Ok(v)
            }
            "clamp" => {
                let (a, lo, hi) = (self.scalar(&args[0], at)?, self.scalar(&args[1], at)?, self.scalar(&args[2], at)?);
                let v = self.b.bin(Bi::Max, a, lo);
                Ok(self.b.bin(Bi::Min, v, hi))
            }
            "mod" => {
                let (a, b) = (self.scalar(&args[0], at)?, self.scalar(&args[1], at)?);
                let q = self.b.div(a, b);
                let q = self.b.un(Un::Floor, q);
                let q = self.b.mul(q, b);
                Ok(self.b.sub(a, q))
            }
            "step" => {
                let (a, z) = (self.scalar(&args[0], at)?, self.b.num(0.0));
                Ok(self.b.bin(Bi::Gt, a, z))
            }
            "noise" => {
                let width = if self.has_sizes { self.grid.size[0] } else { 1.0 };
                let b = self.fixed(e as *const Expr as usize, "noise", |l| {
                    let detail = l.scalar(&args[0], Pos::C(HERE))?;
                    let seed = if args.len() > 1 { l.scalar(&args[1], Pos::C(HERE))? } else { l.b.num(0.0) };
                    let mut p = [l.b.num(0.0); 3];
                    for d in 0..l.dims() {
                        let x = l.geo(Geo::Pos(d), HERE);
                        p[d as usize] = l.b.scale(x, 1.0 / width);
                    }
                    Ok(l.b.put(Op::Noise([p[0], p[1], p[2], detail, seed])))
                })?;
                Ok(self.centred(b, at))
            }
            _ => {
                let Pos::C(a) = at else { return self.averaged(e, at) };
                match a {
                    At::Off(o) => self.stencil(e, f, args, o),
                    At::Nbr(_) => Err(Diag::new("On irregular cells, one spatial operator can't be used inside another.", e.span)),
                }
            }
        }
    }

    // ---- operators that look at neighbours ---------------------------------------

    /// The value of `e` at a centre. If working it out involves neighbours itself, it is
    /// computed into a buffer first, so that no kernel ever reaches further than two cells.
    fn operand(&mut self, e: &'a Expr, at: At) -> Res<Id> {
        if !self.uses(e, &["lap", "spread", "carry", "grad", "div", "curl", "speed", "dot"]) {
            return self.scalar(e, Pos::C(at));
        }
        let b = self.temp(e, None)?;
        Ok(self.b.load(b, at))
    }

    fn temp(&mut self, e: &'a Expr, comp: Option<u8>) -> Res<Buf> {
        let key = (e as *const Expr as usize, comp.unwrap_or(9));
        if let Some(b) = self.temp_of.get(&key) {
            return Ok(*b);
        }
        let saved = self.open();
        let v = match comp {
            None => self.scalar(e, Pos::C(HERE))?,
            Some(d) => self.vector(e, d, O)?,
        };
        let name = self.c.prog.text(e.span).to_string();
        let buf = self.buf(name.clone(), BufKind::Temp);
        self.b.store(buf, HERE, Mode::Set, v);
        self.emit(name, comp.map_or(Range::Cells, Range::Faces), saved);
        if !self.tiled() {
            self.ops.push(StepOp::Fill(Fill { buf, face: comp, sign: [[1.0; 2]; 3] }));
        }
        self.temp_of.insert(key, buf);
        Ok(buf)
    }

    fn stencil(&mut self, e: &'a Expr, f: &str, args: &'a [Expr], o: [i8; 3]) -> Res<Id> {
        let h = self.grid.h;
        if self.tiled() {
            return self.tiled_stencil(f, args);
        }
        let dims = self.dims();
        match f {
            "lap" | "spread" => {
                let fields = self.fields_in(&args[0]);
                let mut sum = self.b.num(0.0);
                let here = self.operand(&args[0], At::Off(o))?;
                for d in 0..dims {
                    let (lo, hi) = self.ends(&fields, d, false);
                    for k in [0, 1] {
                        let face = plus(o, d, k);
                        let far = plus(o, d, 2 * k - 1);
                        let pass = self.geo(Geo::Pass { d, lo, hi }, At::Off(face));
                        let there = self.operand(&args[0], At::Off(far))?;
                        let mut q = self.b.sub(there, here);
                        q = self.b.mul(pass, q);
                        if f == "spread" {
                            let w = self.harmonic(&args[1], o, far)?;
                            q = self.b.mul(q, w);
                        }
                        sum = self.b.add(sum, q);
                    }
                }
                Ok(self.b.scale(sum, 1.0 / (h * h)))
            }
            "carry" => self.carry_scalar(args, o),
            "div" => {
                let mut sum = self.b.num(0.0);
                let fields = self.fields_in(&args[0]);
                let own = matches!(&args[0].k, EK::Name(n, 0) if matches!(self.sym(n), Sym::Field(_)));
                let deep = self.uses(&args[0], &["lap", "spread", "carry", "div", "curl"]);
                for d in 0..dims {
                    let ends = self.ends(&fields, d, true);
                    for k in [0, 1] {
                        let face = plus(o, d, k);
                        let mut v = if deep {
                            let b = self.temp(&args[0], Some(d))?;
                            self.b.load(b, At::Off(face))
                        } else {
                            self.vector(&args[0], d, face)?
                        };
                        if !own {
                            // Nothing crosses a closed face, whatever the formula says.
                            let pass = self.geo(Geo::Pass { d, lo: ends.0, hi: ends.1 }, At::Off(face));
                            v = self.b.mul(v, pass);
                        }
                        sum = if k == 1 { self.b.add(sum, v) } else { self.b.sub(sum, v) };
                    }
                }
                Ok(self.b.scale(sum, 1.0 / h))
            }
            "curl" => {
                // Spin, from velocities averaged to the centres on either side.
                let part = |l: &mut Self, c: u8, d: u8| -> Res<Id> {
                    let mut at = |k: i8| -> Res<Id> {
                        let q = plus(o, d, k);
                        let (a, b) = (l.vector(&args[0], c, q)?, l.vector(&args[0], c, plus(q, c, 1))?);
                        Ok(l.mean(a, b))
                    };
                    let (a, b) = (at(1)?, at(-1)?);
                    let v = l.b.sub(a, b);
                    Ok(l.b.scale(v, 0.5 / h))
                };
                let (a, b) = (part(self, 1, 0)?, part(self, 0, 1)?);
                let z = self.b.sub(a, b);
                if dims == 2 {
                    return Ok(z);
                }
                let (a, b) = (part(self, 2, 1)?, part(self, 1, 2)?);
                let x = self.b.sub(a, b);
                let (a, b) = (part(self, 0, 2)?, part(self, 2, 0)?);
                let y = self.b.sub(a, b);
                let mut s = self.b.num(0.0);
                for q in [x, y, z] {
                    let q = self.b.mul(q, q);
                    s = self.b.add(s, q);
                }
                Ok(self.b.un(Un::Sqrt, s))
            }
            "speed" | "dot" => {
                let mut s = self.b.num(0.0);
                for d in 0..dims {
                    let at = |l: &mut Self, e: &'a Expr| -> Res<Id> {
                        let (a, b) = (l.vector(e, d, o)?, l.vector(e, d, plus(o, d, 1))?);
                        Ok(l.mean(a, b))
                    };
                    let a = at(self, &args[0])?;
                    let b = if f == "dot" { at(self, &args[1])? } else { a };
                    let q = self.b.mul(a, b);
                    s = self.b.add(s, q);
                }
                Ok(if f == "speed" { self.b.un(Un::Sqrt, s) } else { s })
            }
            "pressure" => {
                let EK::Name(n, _) = &args[0].k else { unreachable!() };
                let Sym::Field(i) = self.sym(n) else { unreachable!() };
                let s = self.slots.iter().position(|s| s.field == i && s.pressure).unwrap();
                Ok(self.b.load(self.cur[s], At::Off(o)))
            }
            _ => Err(Diag::new(format!("{f}() can't be used here."), e.span)),
        }
    }

    /// Conductivity of the face between two cells: two layers in series.
    fn harmonic(&mut self, k: &'a Expr, a: [i8; 3], b: [i8; 3]) -> Res<Id> {
        let (p, q) = (self.operand(k, At::Off(a))?, self.operand(k, At::Off(b))?);
        if p == q {
            return Ok(p);
        }
        let (m, s) = (self.b.mul(p, q), self.b.add(p, q));
        let tiny = self.b.num(1e-300);
        let s = self.b.add(s, tiny);
        let m = self.b.scale(m, 2.0);
        Ok(self.b.div(m, s))
    }

    /// Flux of something through a face, looking upstream, with a van Leer slope so sharp
    /// fronts stay sharp without ringing. `u` holds the values at -2, -1, 0, +1 from the face.
    fn upwind(&mut self, v: Id, u: [Id; 4], pass: [Id; 2]) -> Id {
        let slope = |l: &mut Self, a: Id, b: Id| {
            let (p, s) = (l.b.mul(a, b), l.b.add(a, b));
            let tiny = l.b.num(1e-30);
            let ok = l.b.bin(Bi::Gt, p, tiny);
            let one = l.b.num(1.0);
            let s = l.b.select(ok, s, one);
            let q = l.b.div(p, s);
            let z = l.b.num(0.0);
            l.b.select(ok, q, z) // half of the van Leer slope 2ab / (a + b)
        };
        let mid = self.b.sub(u[2], u[1]);
        let lo = self.b.sub(u[1], u[0]);
        let lo = self.b.mul(lo, pass[0]);
        let hi = self.b.sub(u[3], u[2]);
        let hi = self.b.mul(hi, pass[1]);
        let (sl, sh) = (slope(self, lo, mid), slope(self, hi, mid));
        let (from_lo, from_hi) = (self.b.add(u[1], sl), self.b.sub(u[2], sh));
        let z = self.b.num(0.0);
        let right = self.b.bin(Bi::Gt, v, z);
        let up = self.b.select(right, from_lo, from_hi);
        self.b.mul(v, up)
    }

    fn carry_scalar(&mut self, args: &'a [Expr], o: [i8; 3]) -> Res<Id> {
        let h = self.grid.h;
        let fields = self.fields_in(&args[0]);
        let own = matches!(&args[1].k, EK::Name(n, 0) if matches!(self.sym(n), Sym::Field(_)) ) && args.len() == 2 && self.dims() > 1;
        let vector = args.len() == 2 && self.is_vector(&args[1]);
        let here = self.operand(&args[0], At::Off(o))?;
        let one = self.b.num(1.0);
        let mut sum = self.b.num(0.0);
        for d in 0..self.dims() {
            let (lo, hi) = self.ends(&fields, d, true);
            let mut flux = [one; 2];
            let mut vel = [one; 2];
            for k in [0i8, 1] {
                let face = plus(o, d, k);
                let mut v = if vector { self.vector(&args[1], d, face)? } else { self.scalar(&args[1 + d as usize], Pos::F(d, face))? };
                if !own {
                    let pass = self.geo(Geo::Pass { d, lo, hi }, At::Off(face));
                    v = self.b.mul(v, pass);
                }
                let mut u = [one; 4];
                for (j, u) in u.iter_mut().enumerate() {
                    *u = self.operand(&args[0], At::Off(plus(face, d, j as i8 - 2)))?;
                }
                let near = [-1, 1].map(|q| self.geo(Geo::Pass { d, lo, hi }, At::Off(plus(face, d, q))));
                flux[k as usize] = self.upwind(v, u, near);
                vel[k as usize] = v;
            }
            let f = self.b.sub(flux[1], flux[0]);
            let v = self.b.sub(vel[1], vel[0]);
            let v = self.b.mul(v, here);
            let r = self.b.sub(v, f);
            sum = self.b.add(sum, r);
        }
        Ok(self.b.scale(sum, 1.0 / h))
    }

    fn tiled_stencil(&mut self, f: &str, args: &'a [Expr]) -> Res<Id> {
        let most = self.grid.cells.as_ref().unwrap().most as u8;
        let here = self.operand(&args[0], HERE)?;
        let inv = self.geo(Geo::InvArea, HERE);
        let mut sum = self.b.num(0.0);
        for k in 0..most {
            let there = self.operand(&args[0], At::Nbr(k))?;
            let d = self.b.sub(there, here);
            let q = match f {
                "lap" | "spread" => {
                    let w = self.geo(Geo::NbrW(k), HERE);
                    let mut q = self.b.mul(w, d);
                    if f == "spread" {
                        let (a, b) = (self.operand(&args[1], HERE)?, self.operand(&args[1], At::Nbr(k))?);
                        let (m, s) = (self.b.mul(a, b), self.b.add(a, b));
                        let tiny = self.b.num(1e-300);
                        let s = self.b.add(s, tiny);
                        let m = self.b.scale(m, 2.0);
                        let m = self.b.div(m, s);
                        q = self.b.mul(q, m);
                    }
                    q
                }
                _ => {
                    let (x, y) = (self.geo(Geo::NbrX(k), HERE), self.geo(Geo::NbrY(k), HERE));
                    let (vx, vy) = (self.scalar(&args[1], Pos::C(HERE))?, self.scalar(&args[2], Pos::C(HERE))?);
                    let (a, b) = (self.b.mul(vx, x), self.b.mul(vy, y));
                    let v = self.b.add(a, b);
                    let v = self.b.un(Un::Neg, v);
                    let z = self.b.num(0.0);
                    let v = self.b.bin(Bi::Max, v, z);
                    let w = self.geo(Geo::NbrFace(k), HERE);
                    let v = self.b.mul(v, w);
                    self.b.mul(v, d)
                }
            };
            sum = self.b.add(sum, q);
        }
        Ok(self.b.mul(sum, inv))
    }

    // ---- vectors, on faces -----------------------------------------------------------

    fn is_vector(&self, e: &Expr) -> bool {
        match &e.k {
            EK::Vec(_) => true,
            EK::Neg(a) | EK::When(a, _, _) => self.is_vector(a),
            EK::Bin(_, a, b) => self.is_vector(a) || self.is_vector(b),
            EK::Call(f, v) => f == "grad" || ((f == "lap" || f == "carry") && self.is_vector(&v[0])),
            EK::Name(n, _) => match self.c.syms.get(n) {
                Some(Sym::Field(i)) => self.c.prog.fields[*i].kind != FieldKind::Scalar,
                Some(Sym::Let(i)) => self.is_vector(&self.c.prog.lets[*i].e),
                Some(Sym::Dir(..)) => true,
                _ => false,
            },
            _ => false,
        }
    }

    /// Part c of a vector, on the face of direction c at offset o.
    fn vector(&mut self, e: &'a Expr, c: u8, o: [i8; 3]) -> Res<Id> {
        let key = (e as *const Expr as usize, c, Pos::F(c, o));
        if let Some(i) = self.memo.get(&key) {
            return Ok(*i);
        }
        let r = self.vector_new(e, c, o)?;
        self.memo.insert(key, r);
        Ok(r)
    }

    fn vector_new(&mut self, e: &'a Expr, c: u8, o: [i8; 3]) -> Res<Id> {
        let ck: &'a Checked = self.c;
        let face = Pos::F(c, o);
        Ok(match &e.k {
            EK::Num(v, _) if *v == 0.0 => self.b.num(0.0),
            EK::Vec(v) => self.scalar(&v[c as usize], face)?,
            EK::Neg(a) => {
                let a = self.vector(a, c, o)?;
                self.b.un(Un::Neg, a)
            }
            EK::Bin(op, a, b) => {
                let get = |l: &mut Self, e: &'a Expr| if l.is_vector(e) { l.vector(e, c, o) } else { l.scalar(e, face) };
                let (x, y) = (get(self, a)?, get(self, b)?);
                let op = match op {
                    BinOp::Add => Bi::Add,
                    BinOp::Sub => Bi::Sub,
                    BinOp::Mul => Bi::Mul,
                    BinOp::Div => Bi::Div,
                    BinOp::Pow => Bi::Pow,
                };
                self.b.bin(op, x, y)
            }
            EK::When(a, k, b) => {
                let (k, x) = (self.cond(k, face)?, self.vector(a, c, o)?);
                let y = match b {
                    Some(b) => self.vector(b, c, o)?,
                    None => self.b.num(0.0),
                };
                let d = self.b.sub(x, y);
                let d = self.b.mul(k, d);
                self.b.add(y, d)
            }
            EK::Name(n, primes) => match self.sym(n) {
                Sym::Field(f) => {
                    let s = self.slot_of(f, Some(c), *primes == 1);
                    self.b.load(self.cur[s], At::Off(o))
                }
                Sym::Let(i) => self.vector(&ck.prog.lets[i].e, c, o)?,
                Sym::Dir(d, pos) => self.b.num(if d == c { if pos { 1.0 } else { -1.0 } } else { 0.0 }),
                _ => return Err(Diag::new("I expected a vector here.", e.span)),
            },
            EK::Call(f, args) => match f.as_str() {
                "grad" => {
                    let fields = self.fields_in(&args[0]);
                    let (lo, hi) = self.ends(&fields, c, false);
                    let (a, b) = (self.operand(&args[0], At::Off(plus(o, c, -1)))?, self.operand(&args[0], At::Off(o))?);
                    let d = self.b.sub(b, a);
                    let pass = self.geo(Geo::Pass { d: c, lo, hi }, At::Off(o));
                    let d = self.b.mul(d, pass);
                    self.b.scale(d, 1.0 / self.grid.h)
                }
                "lap" => self.lap_vector(&args[0], c, o)?,
                "carry" => self.carry_vector(&args[0], &args[1], c, o)?,
                _ => return Err(Diag::new(format!("{f}() doesn't give a vector."), e.span)),
            },
            _ => return Err(Diag::new("I expected a vector here.", e.span)),
        })
    }

    /// Part c of a vector at a face, through a buffer if it involves neighbours itself.
    fn vec_operand(&mut self, e: &'a Expr, c: u8, o: [i8; 3]) -> Res<Id> {
        if self.uses(e, &["lap", "spread", "carry", "grad", "div", "curl", "speed", "dot"]) {
            let b = self.temp(e, Some(c))?;
            return Ok(self.b.load(b, At::Off(o)));
        }
        self.vector(e, c, o)
    }

    fn lap_vector(&mut self, v: &'a Expr, c: u8, o: [i8; 3]) -> Res<Id> {
        let here = self.vec_operand(v, c, o)?;
        let mut sum = self.b.num(0.0);
        for d in 0..self.dims() {
            for k in [-1, 1] {
                let far = plus(o, d, k);
                let there = self.vec_operand(v, c, far)?;
                let mut q = self.b.sub(there, here);
                if d != c && self.walls {
                    // Beside a wall the velocity falls to zero half a cell away.
                    let s = self.geo(Geo::Solid(c), At::Off(far));
                    let wall = self.b.scale(here, -2.0);
                    let e = self.b.sub(wall, q);
                    let e = self.b.mul(s, e);
                    q = self.b.add(q, e);
                }
                sum = self.b.add(sum, q);
            }
        }
        Ok(self.b.scale(sum, 1.0 / (self.grid.h * self.grid.h)))
    }

    fn carry_vector(&mut self, v: &'a Expr, w: &'a Expr, c: u8, o: [i8; 3]) -> Res<Id> {
        let here = self.vec_operand(v, c, o)?;
        let one = self.b.num(1.0);
        let mut sum = self.b.num(0.0);
        for d in 0..self.dims() {
            let mut flux = [one; 2];
            let mut vel = [one; 2];
            for k in [0i8, 1] {
                // Speed through the lower (k = 0) or upper wall of the box around this face.
                let (p, q) = if d == c { (plus(o, c, k - 1), plus(o, c, k)) } else { (plus(plus(o, d, k), c, -1), plus(o, d, k)) };
                let (a, b) = (self.vec_operand(w, d, p)?, self.vec_operand(w, d, q)?);
                let s = self.mean(a, b);
                let mut u = [one; 4];
                for (j, u) in u.iter_mut().enumerate() {
                    *u = self.vec_operand(v, c, plus(o, d, k + j as i8 - 2))?;
                }
                flux[k as usize] = self.upwind(s, u, [one, one]);
                vel[k as usize] = s;
            }
            let f = self.b.sub(flux[1], flux[0]);
            let s = self.b.sub(vel[1], vel[0]);
            let s = self.b.mul(s, here);
            let r = self.b.sub(s, f);
            sum = self.b.add(sum, r);
        }
        Ok(self.b.scale(sum, 1.0 / self.grid.h))
    }
}

/// A rule, split into switchable terms.
struct RuleL<'a> {
    field: usize,
    order: u8,
    terms: &'a [(f64, Expr)],
    sw: Vec<usize>,
    /// The term that can be solved implicitly.
    stiff: Option<usize>,
}

impl<'a> Lower<'a> {
    fn run(mut self, split: &'a [Vec<(f64, Expr)>]) -> Res<Lowered> {
        let c: &'a Checked = self.c;
        let user = self.p0.len();
        let dims = self.dims();
        // Slots
        for (i, f) in c.prog.fields.iter().enumerate() {
            let rule = c.prog.rules.iter().find(|r| r.field == f.name);
            let held = c.prog.holds.iter().any(|h| h.field == f.name);
            let second = rule.is_some_and(|r| r.order == 2);
            let comps: Vec<Option<u8>> = if f.kind == FieldKind::Scalar { vec![None] } else { (0..dims).map(Some).collect() };
            let moves = rule.is_some() || held || f.kind == FieldKind::Flow;
            for v in [false, true] {
                if v && !second {
                    continue;
                }
                for comp in &comps {
                    let name = format!("{}{}{}", f.name, comp.map_or(String::new(), |d| format!(".{}", ["x", "y", "z"][d as usize])), if v { "'" } else { "" });
                    self.add_slot(name, i, *comp, v, false, moves);
                }
            }
            if f.kind == FieldKind::Flow {
                self.add_slot(format!("pressure({})", f.name), i, None, false, true, true);
            }
        }
        // Switches
        let mut rules = vec![];
        for (r, terms) in c.prog.rules.iter().zip(split) {
            let field = c.prog.fields.iter().position(|f| f.name == r.field).unwrap();
            let mut sw = vec![];
            for (sign, e) in terms {
                let text = crate::tidy(c.prog.text(e.span));
                sw.push(self.switch(TermKind::Term, format!("{} {text}", if *sign < 0.0 { "-" } else { "+" }), format!("{}{}", r.field, "'".repeat(r.order as usize)), e.span));
            }
            let stiff = if r.order == 1 && c.prog.fields[field].kind == FieldKind::Scalar && !self.tiled() { terms.iter().position(|(s, e)| *s > 0.0 && self.stiff(field, e).is_some()) } else { None };
            rules.push(RuleL { field, order: r.order, terms, sw, stiff });
        }
        let start_sw: Vec<usize> = c.prog.starts.iter().map(|s| self.switch(TermKind::Start, s.text.clone(), s.field.clone(), s.span)).collect();
        let hold_sw: Vec<usize> = c.prog.holds.iter().map(|s| self.switch(TermKind::Hold, s.text.clone(), s.field.clone(), s.span)).collect();
        // Watched values that rules read back
        for r in &c.prog.rules {
            self.through_lets(&r.e, &mut |_| {});
            let mut found = vec![];
            self.through_lets(&r.e, &mut |x| {
                if let EK::Name(n, 0) = &x.k {
                    if let Some(Sym::Watch(i)) = c.syms.get(n) {
                        found.push(*i);
                    }
                }
            });
            for i in found {
                if !self.signals.contains_key(&i) {
                    let p = self.slot_p(c.prog.watches[i].name.clone(), 0.0);
                    self.signals.insert(i, p);
                }
            }
        }
        self.t = self.slot_p("t", 0.0);
        self.dt = self.slot_p("dt", 0.0);
        let states: Vec<Buf> = self.slots.iter().map(|s| s.state).collect();
        let nexts: Vec<Buf> = self.slots.iter().map(|s| if s.moves { s.next } else { s.state }).collect();

        // The opening scene
        self.cur = states.clone();
        for (i, f) in c.prog.fields.iter().enumerate() {
            let comps: Vec<Option<u8>> = if f.kind == FieldKind::Scalar { vec![None] } else { (0..dims).map(Some).collect() };
            for comp in comps {
                let s = self.slot_of(i, comp, false);
                let saved = self.open();
                let get = |l: &mut Self, e: &'a Expr| match comp {
                    None => l.scalar(e, Pos::C(HERE)),
                    Some(d) => l.vector(e, d, O),
                };
                let mut v = match &f.init {
                    Some(e) => get(&mut self, e)?,
                    None => self.b.num(0.0),
                };
                for (k, st) in c.prog.starts.iter().enumerate().filter(|(_, s)| s.field == f.name) {
                    let x = get(&mut self, &st.e)?;
                    let on = self.b.param(start_sw[k]);
                    let m = match &st.within {
                        Some(w) => {
                            let b = self.cover_buf(w, "start region")?;
                            self.centred(b, comp.map_or(Pos::C(HERE), |d| Pos::F(d, O)))
                        }
                        None => self.b.num(1.0),
                    };
                    let m = self.b.mul(on, m);
                    let d = self.b.sub(x, v);
                    let d = self.b.mul(m, d);
                    v = self.b.add(v, d);
                }
                v = self.held(v, &f.name, comp, &hold_sw)?;
                if let Some(d) = comp {
                    let free = self.geo(Geo::Free { slot: i as u16, d }, HERE);
                    let any = self.held_any(&f.name, d);
                    let m = self.b.add(free, any);
                    v = self.b.mul(v, m);
                }
                self.b.store(states[s], HERE, Mode::Set, v);
                self.emit(format!("start_{}", self.slots[s].name), comp.map_or(Range::Cells, Range::Faces), saved);
            }
            if f.kind == FieldKind::Flow && (f.init.is_some() || c.prog.starts.iter().any(|s| s.field == f.name)) {
                self.sides(i, false, &states, &hold_sw)?;
                self.project(i, &states, &states);
            }
        }
        let refresh_from = self.ops.len();
        for i in 0..c.prog.fields.len() {
            self.sides(i, false, &states, &hold_sw)?;
            if self.slots.iter().any(|s| s.field == i && s.velocity) {
                self.sides(i, true, &states, &hold_sw)?;
            }
        }
        let init = self.take_ops();
        let refresh = init[refresh_from..].to_vec();

        // Watches
        let mut watches = vec![];
        for (i, w) in c.prog.watches.iter().enumerate() {
            let saved = self.open();
            let v = self.scalar(&w.e, Pos::C(HERE))?;
            let value = self.buf(format!("watch {}", w.name), BufKind::Temp);
            self.b.store(value, HERE, Mode::Set, v);
            self.emit(format!("watch_{}", w.name), Range::Cells, saved);
            let ops = self.take_ops();
            let cover = if let Some(p) = &w.point {
                Some(self.fixed(w as *const _ as usize, &format!("where {} is", w.name), |l| {
                    let mut m = l.geo(Geo::Open, HERE);
                    for (d, e) in p.iter().enumerate() {
                        let (x, a) = (l.geo(Geo::Pos(d as u8), HERE), l.scalar(e, Pos::C(HERE))?);
                        // Points in the outer half cell read the outermost value.
                        let (lo, hi) = (l.b.num(l.grid.h * 0.5), l.b.num(l.grid.size[d] - l.grid.h * 0.5));
                        let a = l.b.bin(Bi::Max, a, lo);
                        let a = l.b.bin(Bi::Min, a, hi);
                        let q = l.b.sub(x, a);
                        let q = l.b.un(Un::Abs, q);
                        let q = l.b.scale(q, 1.0 / l.grid.h);
                        let (one, z) = (l.b.num(1.0), l.b.num(0.0));
                        let q = l.b.sub(one, q);
                        let q = l.b.bin(Bi::Max, q, z);
                        m = l.b.mul(m, q);
                    }
                    Ok(m)
                })?)
            } else if let Some(s) = &w.within {
                Some(self.cover_buf(s, &format!("where {} is", w.name))?)
            } else if self.walls {
                Some(self.geo_buf(Geo::Open))
            } else {
                None
            };
            watches.push(WatchL { ops, value, cover, agg: w.agg, tally: w.tally, signal: self.signals.get(&i).copied() });
        }
        let mut shows = vec![];
        for s in &c.prog.shows {
            shows.push(self.show(&s.e, s.palette.clone(), s.text.clone())?);
        }

        let has = |k: FieldKind| c.prog.fields.iter().any(|f| f.kind == k);
        let has_flow = has(FieldKind::Flow);
        let has_vector = has_flow || has(FieldKind::Vector);
        let has_second = c.prog.rules.iter().any(|r| r.order == 2);
        let leapfrog = match c.prog.run.solver {
            Solver::Leapfrog => true,
            Solver::Precise => false,
            _ => has_vector || has_second || swinging(c),
        };

        let explicit = self.step(&rules, &states, &nexts, &hold_sw, false, leapfrog)?;
        let bounds = self.bounds(&rules, &states, false)?;
        let any_stiff = rules.iter().any(|r| r.stiff.is_some());
        let (implicit, bounds_implicit) = if any_stiff { (Some(self.step(&rules, &states, &nexts, &hold_sw, true, leapfrog)?), self.bounds(&rules, &states, true)?) } else { (None, Bounds::default()) };

        // Budgets
        let mut budgets = vec![];
        for r in &rules {
            if r.order != 1 || c.prog.fields[r.field].kind != FieldKind::Scalar {
                continue;
            }
            self.cur = states.clone();
            let saved = self.open();
            let open = self.geo(Geo::Open, HERE);
            let vol = self.cell_volume();
            let m = self.b.mul(open, vol);
            for (k, _) in r.terms.iter().enumerate() {
                let v = self.term(r, k, None)?;
                let v = self.b.mul(v, m);
                self.b.accum(r.sw[k], false, v);
            }
            self.emit(format!("budget_{}", c.prog.fields[r.field].name), Range::Cells, saved);
            let ops = self.take_ops();
            budgets.push((r.field, ops, r.sw.clone()));
        }
        Ok(Lowered { grid: self.grid, bufs: self.bufs, kernels: self.kernels, slots: self.slots, terms: self.terms, p0: self.p0, names: self.names, user, t: self.t, dt: self.dt, fixed: self.fixed, init, refresh, explicit, implicit, bounds, bounds_implicit, watches, shows, budgets, has_flow, has_vector, has_second, leapfrog })
    }

    fn cell_volume(&mut self) -> Id {
        if self.tiled() {
            let inv = self.geo(Geo::InvArea, HERE);
            let one = self.b.num(1.0);
            return self.b.div(one, inv);
        }
        self.b.num(self.grid.volume())
    }

    fn show(&mut self, e: &'a Expr, palette: String, text: String) -> Res<ShowL> {
        let mut vector = None;
        if self.is_vector(e) {
            if let EK::Name(n, 0) = &e.k {
                if let Sym::Field(i) = self.sym(n) {
                    let mut v = [0; 3];
                    for d in 0..self.dims() {
                        v[d as usize] = self.cur[self.slot_of(i, Some(d), false)];
                    }
                    vector = Some(v);
                }
            }
        }
        let saved = self.open();
        let v = if self.is_vector(e) {
            let mut s = self.b.num(0.0);
            for d in 0..self.dims() {
                let (a, b) = (self.vector(e, d, O)?, self.vector(e, d, plus(O, d, 1))?);
                let m = self.mean(a, b);
                let m = self.b.mul(m, m);
                s = self.b.add(s, m);
            }
            self.b.un(Un::Sqrt, s)
        } else {
            self.scalar(e, Pos::C(HERE))?
        };
        let value = self.buf(format!("show {text}"), BufKind::Temp);
        self.b.store(value, HERE, Mode::Set, v);
        self.emit("show", Range::Cells, saved);
        Ok(ShowL { ops: self.take_ops(), value, palette, text, vector })
    }

    fn add_slot(&mut self, name: String, field: usize, comp: Option<u8>, velocity: bool, pressure: bool, moves: bool) {
        let k = self.slots.len() as u16;
        let state = self.buf(name.clone(), BufKind::State(k));
        let next = self.buf(format!("{name} next"), BufKind::Next(k));
        self.slots.push(Slot { name, field, comp, velocity, pressure, state, next, moves });
    }
    fn switch(&mut self, kind: TermKind, label: String, field: String, span: Span) -> usize {
        let sw = self.slot_p(format!("on[{label}]"), 1.0);
        self.terms.push(Term { kind, label, field, span, sw });
        sw
    }

    /// If a term is `coefficient * lap(u)` or `coefficient * spread(u, k)` with u the field
    /// itself, returns the operator call.
    fn stiff(&self, field: usize, e: &'a Expr) -> Option<&'a Expr> {
        let mut v = vec![];
        factors(e, false, &mut v);
        let own = |a: &Expr| matches!(&a.k, EK::Name(n, 0) if matches!(self.c.syms.get(n), Some(Sym::Field(i)) if *i == field));
        let hit: Vec<_> = v.iter().filter(|(f, inv)| !inv && matches!(&f.k, EK::Call(n, a) if (n == "lap" || n == "spread") && own(&a[0]))).collect();
        let clean = v.iter().filter(|(f, _)| !hit.iter().any(|h| std::ptr::eq(h.0, *f))).all(|(f, _)| !self.uses(f, &["lap", "spread", "carry", "grad", "div", "curl"]));
        if hit.len() == 1 && clean {
            Some(hit[0].0)
        } else {
            None
        }
    }

    /// Term k of a rule, times its switch.
    fn term(&mut self, r: &RuleL<'a>, k: usize, comp: Option<u8>) -> Res<Id> {
        let (sign, e) = &r.terms[k];
        let v = match comp {
            None => self.scalar(e, Pos::C(HERE))?,
            Some(d) => self.vector(e, d, O)?,
        };
        let on = self.b.param(r.sw[k]);
        let v = self.b.mul(on, v);
        Ok(if *sign < 0.0 { self.b.un(Un::Neg, v) } else { v })
    }
    fn rate(&mut self, r: &RuleL<'a>, comp: Option<u8>, skip: Option<usize>) -> Res<Id> {
        let mut sum = self.b.num(0.0);
        for k in 0..r.terms.len() {
            if Some(k) != skip {
                let v = self.term(r, k, comp)?;
                sum = self.b.add(sum, v);
            }
        }
        Ok(sum)
    }

    /// Applies `hold ... in region` lines.
    fn held(&mut self, mut v: Id, field: &str, comp: Option<u8>, sw: &[usize]) -> Res<Id> {
        let c: &'a Checked = self.c;
        for (i, h) in c.prog.holds.iter().enumerate().filter(|(_, h)| h.field == field && matches!(h.place, Place::In(_))) {
            let (g, x) = match comp {
                None => (Geo::Held(i as u16), self.scalar(&h.e, Pos::C(HERE))?),
                Some(d) => (Geo::HeldFace(i as u16, d), self.vector(&h.e, d, O)?),
            };
            let (m, on) = (self.geo(g, HERE), self.b.param(sw[i]));
            let m = self.b.mul(m, on);
            let d = self.b.sub(x, v);
            let d = self.b.mul(m, d);
            v = self.b.add(v, d);
        }
        Ok(v)
    }
    fn held_any(&mut self, field: &str, d: u8) -> Id {
        let mut m = self.b.num(0.0);
        for i in 0..self.c.prog.holds.len() {
            let h = &self.c.prog.holds[i];
            if h.field == field && matches!(h.place, Place::In(_)) {
                let g = self.geo(Geo::HeldFace(i as u16, d), HERE);
                m = self.b.bin(Bi::Max, m, g);
            }
        }
        m
    }

    /// Fills the ghost cells of a field, honouring what is held or open at each side.
    fn sides(&mut self, field: usize, velocity: bool, into: &[Buf], sw: &[usize]) -> Res<()> {
        if self.tiled() {
            return Ok(());
        }
        let c: &'a Checked = self.c;
        let f = &c.prog.fields[field];
        let slots: Vec<usize> = (0..self.slots.len()).filter(|s| self.slots[*s].field == field && self.slots[*s].velocity == velocity && !self.slots[*s].pressure).collect();
        for s in slots {
            let comp = self.slots[s].comp;
            let mut sign = [[1.0; 2]; 3];
            if comp.is_some() {
                sign = [[-1.0; 2]; 3]; // closed sides: nothing slides along a wall
                for (s, _) in &c.prog.opens {
                    sign[s.dim as usize][s.hi as usize] = 1.0;
                }
                // Along a frictionless side a flow slides freely, but still can't go through.
                for (s, _) in c.prog.slips.iter().filter(|(s, _)| comp != Some(s.dim)) {
                    sign[s.dim as usize][s.hi as usize] = 1.0;
                }
            }
            self.ops.push(StepOp::Fill(Fill { buf: into[s], face: comp, sign }));
            if velocity {
                continue;
            }
            for (i, h) in c.prog.holds.iter().enumerate().filter(|(_, h)| h.field == f.name) {
                let Place::Sides(at) = &h.place else { continue };
                for side in at {
                    let d = side.dim;
                    let dir: i8 = if side.hi { 1 } else { -1 };
                    let saved = self.open();
                    let on = self.b.param(sw[i]);
                    let buf = into[s];
                    if comp == Some(d) {
                        // The face on the edge itself takes the value.
                        let edge = if side.hi { plus(O, d, 1) } else { O };
                        let v = self.vector(&h.e, d, edge)?;
                        let v = self.b.mul(on, v);
                        for k in 0..3 {
                            self.b.store(buf, At::Off(plus(edge, d, k * dir)), Mode::Set, v);
                        }
                    } else {
                        // Ghosts are set so that the value holds halfway to them, at the edge.
                        let v = match comp {
                            None => self.scalar(&h.e, Pos::C(HERE))?,
                            Some(q) => self.vector(&h.e, q, O)?,
                        };
                        for k in 1..=2i8 {
                            let u = self.b.load(buf, At::Off(plus(O, d, (1 - k) * dir)));
                            let g = match comp {
                                None => {
                                    let e = self.b.sub(v, u);
                                    let e = self.b.mul(on, e);
                                    let e = self.b.scale(e, 2.0);
                                    self.b.add(u, e)
                                }
                                Some(_) => {
                                    let e = self.b.mul(on, v);
                                    let e = self.b.scale(e, 2.0);
                                    self.b.sub(e, u)
                                }
                            };
                            self.b.store(buf, At::Off(plus(O, d, k * dir)), Mode::Set, g);
                        }
                    }
                    self.emit(format!("hold_{}", self.slots[s].name), Range::Side { dim: d, hi: side.hi, face: comp }, saved);
                }
            }
        }
        Ok(())
    }

    fn project(&mut self, field: usize, from: &[Buf], to: &[Buf]) {
        let mut v = [0; 3];
        let mut out = [0; 3];
        let mut free = [0; 3];
        for d in 0..self.dims() {
            let s = self.slot_of(field, Some(d), false);
            v[d as usize] = from[s];
            out[d as usize] = to[s];
            free[d as usize] = self.geo_buf(Geo::Free { slot: field as u16, d });
        }
        let p = self.slots.iter().position(|s| s.field == field && s.pressure).unwrap();
        self.ops.push(StepOp::Project { v, out, p: to[p], guess: self.slots[p].state, free, open: !self.c.prog.opens.is_empty() });
    }

    /// One time step.
    fn step(&mut self, rules: &[RuleL<'a>], states: &[Buf], nexts: &[Buf], sw: &[usize], implicit: bool, leapfrog: bool) -> Res<Vec<StepOp>> {
        let c: &'a Checked = self.c;
        self.cur = states.to_vec();
        let mut sig: Vec<usize> = self.signals.keys().copied().collect();
        sig.sort();
        sig.into_iter().for_each(|w| self.ops.push(StepOp::Signal(w)));
        // Vectors first, then plain fields, which are carried by the new velocities.
        let mut order: Vec<usize> = (0..c.prog.fields.len()).collect();
        order.sort_by_key(|i| c.prog.fields[*i].kind == FieldKind::Scalar);
        for i in order {
            let f = &c.prog.fields[i];
            let rule = rules.iter().find(|r| r.field == i);
            let mine: Vec<usize> = (0..self.slots.len()).filter(|s| self.slots[*s].field == i).collect();
            if !self.slots[mine[0]].moves {
                continue;
            }
            let comps: Vec<Option<u8>> = if f.kind == FieldKind::Scalar { vec![None] } else { (0..self.dims()).map(Some).collect() };
            let flow = f.kind == FieldKind::Flow;
            let mut raw = nexts.to_vec();
            let stiff = rule.filter(|_| implicit).and_then(|r| r.stiff);
            for comp in comps {
                let s = self.slot_of(i, comp, false);
                let saved = self.open();
                let here = self.b.load(states[s], HERE);
                let dt = self.b.param(self.dt);
                let mut v = here;
                let mask = match comp {
                    None => self.geo(Geo::Open, HERE),
                    Some(d) => self.geo(Geo::Free { slot: i as u16, d }, HERE),
                };
                if let Some(r) = rule {
                    let a = self.rate(r, comp, stiff)?;
                    let a = self.b.mul(a, dt);
                    let a = self.b.mul(a, mask);
                    v = if r.order == 1 {
                        self.b.add(here, a)
                    } else {
                        let sv = self.slot_of(i, comp, true);
                        let old = self.b.load(states[sv], HERE);
                        let new = self.b.add(old, a);
                        self.b.store(nexts[sv], HERE, Mode::Set, new);
                        // Position moves with the new velocity, which keeps waves from gaining energy.
                        let step = self.b.mul(new, dt);
                        self.b.add(here, step)
                    };
                }
                if comp.is_some() {
                    v = self.b.mul(v, mask);
                }
                v = self.held(v, &f.name, comp, sw)?;
                let range = comp.map_or(Range::Cells, Range::Faces);
                if flow || stiff.is_some() {
                    let t = self.buf(format!("{} unsettled", self.slots[s].name), BufKind::Temp);
                    raw[s] = t;
                }
                self.b.store(raw[s], HERE, Mode::Set, v);
                self.emit(format!("advance_{}", self.slots[s].name), range, saved);
                if let (Some(k), Some(r)) = (stiff, rule) {
                    self.diffuse(i, r, k, raw[s], nexts[s], sw)?;
                }
            }
            if flow {
                self.sides(i, false, &raw, sw)?;
                self.project(i, &raw, nexts);
            }
            self.sides(i, false, nexts, sw)?;
            if rule.is_some_and(|r| r.order == 2) {
                self.sides(i, true, nexts, sw)?;
            }
            if f.kind != FieldKind::Scalar || leapfrog {
                for s in mine {
                    self.cur[s] = nexts[s];
                }
                self.temp_of.clear();
            }
        }
        self.cur = states.to_vec();
        Ok(self.take_ops())
    }

    /// Sets up the implicit solve for term k.
    fn diffuse(&mut self, field: usize, r: &RuleL<'a>, k: usize, u: Buf, x: Buf, sw: &[usize]) -> Res<()> {
        let c: &'a Checked = self.c;
        let e = &r.terms[k].1;
        let op = self.stiff(field, e).unwrap();
        let EK::Call(name, args) = &op.k else { unreachable!() };
        let mut fs = vec![];
        factors(e, false, &mut fs);
        let saved = self.open();
        // c = dt * switch * coefficient, zero in walls and where the field is held.
        let mut co = self.b.param(self.dt);
        let on = self.b.param(r.sw[k]);
        co = self.b.mul(co, on);
        for (f, inv) in fs {
            if std::ptr::eq(f, op) {
                continue;
            }
            let v = self.scalar(f, Pos::C(HERE))?;
            co = if inv { self.b.div(co, v) } else { self.b.mul(co, v) };
        }
        let open = self.geo(Geo::Open, HERE);
        co = self.b.mul(co, open);
        let mut any_held = false;
        for (i, h) in c.prog.holds.iter().enumerate() {
            if h.field == c.prog.fields[field].name && matches!(h.place, Place::In(_)) {
                let (m, on) = (self.geo(Geo::Held(i as u16), HERE), self.b.param(sw[i]));
                let m = self.b.mul(m, on);
                let one = self.b.num(1.0);
                let m = self.b.sub(one, m);
                co = self.b.mul(co, m);
                any_held = true;
            }
        }
        let inv_h2 = 1.0 / (self.grid.h * self.grid.h);
        let mut w = [0; 3];
        for d in 0..self.dims() {
            let pass = self.geo(Geo::Pass { d, lo: false, hi: false }, HERE);
            let v = if name == "spread" { self.harmonic(&args[1], O, plus(O, d, -1))? } else { self.b.num(1.0) };
            let v = self.b.mul(v, pass);
            let v = self.b.scale(v, inv_h2);
            let buf = self.buf(format!("conductance {}", ["x", "y", "z"][d as usize]), BufKind::Temp);
            self.b.store(buf, HERE, Mode::Set, v);
            w[d as usize] = buf;
        }
        let (mut dd, mut rr) = (self.b.num(0.0), self.b.num(0.0));
        for (i, h) in c.prog.holds.iter().enumerate().filter(|(_, h)| h.field == c.prog.fields[field].name) {
            let Place::Sides(at) = &h.place else { continue };
            for s in at {
                let edge = self.geo(Geo::Edge { d: s.dim, hi: s.hi }, HERE);
                let on = self.b.param(sw[i]);
                let mut g = self.b.mul(edge, on);
                if name == "spread" {
                    let k = self.operand(&args[1], HERE)?;
                    g = self.b.mul(g, k);
                }
                g = self.b.scale(g, 2.0 * inv_h2);
                dd = self.b.add(dd, g);
                let v = self.scalar(&h.e, Pos::C(HERE))?;
                let v = self.b.mul(g, v);
                rr = self.b.add(rr, v);
            }
        }
        let (cb, db, rb) = (self.buf("coefficient", BufKind::Temp), self.buf("edge loss", BufKind::Temp), self.buf("edge gain", BufKind::Temp));
        self.b.store(cb, HERE, Mode::Set, co);
        self.b.store(db, HERE, Mode::Set, dd);
        self.b.store(rb, HERE, Mode::Set, rr);
        self.emit(format!("diffusion_{}", c.prog.fields[field].name), Range::Cells, saved);
        self.ops.push(StepOp::Diffuse { u, c: cb, d: db, r: rb, w, x, held: any_held });
        Ok(())
    }

    // ---- how long a step may be ---------------------------------------------------------

    /// Bounds how fast each cell can change, using the compiler's own derivatives: by
    /// Gershgorin's circle theorem the fastest rate is at most the summed size of a row of
    /// the Jacobian. Nobody has to choose a time step.
    fn bounds(&mut self, rules: &[RuleL<'a>], states: &[Buf], implicit: bool) -> Res<Bounds> {
        self.cur = states.to_vec();
        self.temp_gain.clear();
        let mut limits = vec![];
        let mut gain: HashMap<(usize, usize), usize> = HashMap::new();
        for r in rules {
            let kind = self.c.prog.fields[r.field].kind;
            let comps: Vec<Option<u8>> = if kind == FieldKind::Scalar { vec![None] } else { (0..self.dims()).map(Some).collect() };
            for comp in comps {
                let s = self.slot_of(r.field, comp, false);
                let target = if r.order == 2 { self.slot_of(r.field, comp, true) } else { s };
                let saved = self.open();
                let from = self.ops.len();
                let v = self.rate(r, comp, r.stiff.filter(|_| implicit))?;
                self.gains_of_temps(from, states);
                let mask = match comp {
                    None => self.geo(Geo::Open, HERE),
                    Some(d) => self.geo(Geo::Free { slot: r.field as u16, d }, HERE),
                };
                let v = self.b.mul(v, mask);
                for (j, g) in self.row_sums(v, states) {
                    let p = self.slot_p(format!("gain {} <- {}", self.slots[target].name, self.slots[j].name), 0.0);
                    self.b.accum(p, true, g);
                    gain.insert((target, j), p);
                }
                self.emit(format!("bound_{}", self.slots[s].name), comp.map_or(Range::Cells, Range::Faces), saved);
            }
        }
        for (i, a) in self.slots.iter().enumerate() {
            // A position follows its own velocity exactly.
            if let Some(v) = self.slots.iter().position(|b| !a.velocity && b.velocity && a.field == b.field && a.comp == b.comp) {
                gain.insert((i, v), usize::MAX);
            }
        }
        let mut pairs: Vec<(usize, usize)> = gain.keys().copied().collect();
        pairs.sort();
        let mutual = |a: usize| -> Vec<usize> { pairs.iter().filter(|(x, y)| *x == a && *y != a && gain.contains_key(&(*y, *x))).map(|(_, y)| *y).collect() };
        for a in 0..self.slots.len() {
            if let Some(p) = gain.get(&(a, a)) {
                limits.push(Limit::Rate(*p));
            }
            let around: Vec<(usize, Vec<usize>)> = mutual(a).into_iter().map(|b| (gain[&(a, b)], mutual(b).into_iter().map(|c| gain[&(b, c)]).collect())).collect();
            if !around.is_empty() {
                limits.push(Limit::Swing(around));
            }
        }
        let ops = self.take_ops();
        let varies = ops.iter().any(|o| match o {
            StepOp::Kernel { k, .. } => {
                let k = &self.kernels[*k];
                k.ops.iter().any(|o| match o {
                    Op::Load(b, _) => !matches!(self.bufs[*b as usize].1, BufKind::Geo(_) | BufKind::Fixed) && self.slots.iter().all(|s| s.moves || s.state != *b),
                    Op::Param(p) => *p as usize == self.t || self.signals.values().any(|s| s == &(*p as usize)),
                    _ => false,
                })
            }
            _ => false,
        });
        Ok(Bounds { ops, limits, varies })
    }

    /// Sum of |d value / d slot| over every cell the value looks at, per slot.
    fn row_sums(&mut self, v: Id, states: &[Buf]) -> Vec<(usize, Id)> {
        let one = self.b.num(1.0);
        let leaves = gradient(&mut self.b, &[(v, one)]);
        let mut sums: Vec<(usize, Id)> = vec![];
        let mut put = |l: &mut Self, j: usize, g: Id| match sums.iter_mut().find(|s| s.0 == j) {
            Some(s) => s.1 = l.b.add(s.1, g),
            None => sums.push((j, g)),
        };
        for (leaf, g) in leaves {
            let Op::Load(buf, _) = self.b.ops[leaf as usize] else { continue };
            let size = self.b.un(Un::Abs, g);
            if let Some(j) = states.iter().position(|s| *s == buf) {
                if self.slots[j].moves {
                    put(self, j, size);
                }
            } else if let Some(gs) = self.temp_gain.get(&buf).cloned() {
                for (j, p) in gs {
                    let p = self.b.param(p);
                    let q = self.b.mul(size, p);
                    put(self, j, q);
                }
            }
        }
        sums
    }

    /// Adds, to each kernel that fills a temporary, how strongly the temporary follows each slot.
    fn gains_of_temps(&mut self, from: usize, states: &[Buf]) {
        for q in from..self.ops.len() {
            let StepOp::Kernel { k, .. } = self.ops[q] else { continue };
            let kern = self.kernels[k].clone();
            let Some(st) = kern.stores.first() else { continue };
            if self.temp_gain.contains_key(&st.buf) || !kern.accums.is_empty() {
                continue;
            }
            let saved = self.open();
            kern.ops.iter().for_each(|o| {
                self.b.put(*o);
            });
            self.b.store(st.buf, st.at, st.mode, st.node);
            let mut g = vec![];
            for (j, s) in self.row_sums(st.node, states) {
                let p = self.slot_p(format!("gain {} <- {}", kern.name, self.slots[j].name), 0.0);
                self.b.accum(p, true, s);
                g.push((j, p));
            }
            self.temp_gain.insert(st.buf, g);
            let b = std::mem::replace(&mut self.b, saved.0);
            self.memo = saved.1;
            self.kernels[k] = b.finish(kern.name);
        }
    }
}
