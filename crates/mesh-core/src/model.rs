//! A compiled world, and running it: forwards for the story, backwards for the reasons.

use crate::maths;
use crate::ast::*;
use crate::check::Checked;
use crate::diag::{Diag, Span};
use crate::exec::*;
use crate::geometry::{moves_with_params, Geometry};
use crate::grid::{Range, Row};
use crate::kir::*;
use crate::lower::*;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

type Geo2 = Arc<Vec<Option<Vec<f64>>>>;

pub struct Model {
    pub c: Checked,
    pub l: Lowered,
    pub backend: Arc<dyn Backend>,
    code: Code,
    back: OnceLock<Result<(Vec<Kernel>, Code), String>>,
    rows: HashMap<Range, Vec<Row>>,
    nbr: Vec<Nbr>,
    /// Kept when no wall or hold moves with a parameter.
    geo: OnceLock<Geo2>,
    pub geo_moves: bool,
    /// How much memory the stored history of one run may take, in bytes.
    pub history: usize,
}

/// What a run should do besides run.
#[derive(Clone, Default)]
pub struct Opts {
    /// Give up after this many steps (0: never). For questions, which try things that may explode.
    pub most: usize,
    /// Remember enough to go backwards.
    pub tape: bool,
    /// Something set in chosen cells before the start: slot, share of each cell, value.
    pub place: Option<Arc<Placed>>,
    /// Total up the terms of these budgets.
    pub budget: bool,
    pub stop: Option<Arc<dyn Fn(f64) -> bool + Send + Sync>>,
    /// Steps this many times shorter than usual (0: as usual), to see what the steps do to an answer.
    pub fine: f64,
    /// Errors in time this many times larger than usual (0: as usual), for a first look.
    pub loose: f64,
    /// Give up once this much work is done (0: never), counted as `Run::work` does.
    pub cap: f64,
}

#[derive(Clone)]
pub struct Placed {
    pub slot: usize,
    pub share: Vec<f64>,
    pub value: Vec<f64>,
}

#[derive(Clone, Copy, Debug)]
struct Step {
    t: f64,
    dt: f64,
    /// Two half steps and a full one, combined to cancel the leading error.
    double: bool,
}

/// How the time stepping was chosen, for people who want to know.
#[derive(Clone, Debug, Default)]
pub struct Method {
    pub implicit: bool,
    pub precise: bool,
    pub limit: f64,
}

pub struct Run {
    pub m: Arc<Model>,
    mem: Mem,
    pub t: f64,
    pub end: f64,
    steps: Vec<Step>,
    /// After how many steps each sample was taken.
    pub at: Vec<usize>,
    pub times: Vec<f64>,
    /// `raw[w][k]`: watch w at sample k, before any adding up over time.
    pub raw: Vec<Vec<f64>>,
    snaps: Vec<(usize, Vec<f64>)>,
    every: usize,
    pub method: Method,
    pub done: bool,
    pub steady: bool,
    opts: Opts,
    try_dt: f64,
    /// The lowest and highest value each moving buffer has had, for judging errors against.
    seen: Vec<(f64, f64)>,
    look: usize,
    next_look: usize,
    /// For each budget: (at the start, at the end, each term's total).
    pub budgets: Vec<(f64, f64, Vec<f64>)>,
    sums: Vec<f64>,
}

/// Influence of everything on one reading.
pub struct Back {
    /// Per parameter slot: user params, then switches.
    pub params: Vec<f64>,
    /// Influence of the starting state, per slot, interior cells only.
    pub start: Vec<Vec<f64>>,
    /// Influence of the state at each sample, for showing: absolute values added over fields.
    pub trail: Vec<Vec<f32>>,
}

/// A number read from a run, as a weighted sum of samples of one watch.
#[derive(Clone, Debug)]
pub struct Pick {
    pub watch: usize,
    pub value: f64,
    pub weights: Vec<(usize, f64)>,
    pub time: f64,
}

pub const SAMPLES: usize = 200;

impl Model {
    /// What one step costs, in units of a cell with twenty operations: so that budgets mean the
    /// same for a plain rule as for one with shapes, sines and limiters.
    pub fn per_step(&self) -> f64 {
        let l = &self.l;
        let count = |ops: &[StepOp]| ops.iter().map(|o| if let StepOp::Kernel { k, .. } = o { l.kernels[*k].ops.len() } else { 0 }).sum::<usize>();
        let ops = 2 * (count(&l.refresh) + count(&l.explicit)) + l.implicit.as_ref().map_or(0, |i| count(i));
        l.grid.count() as f64 * (ops as f64 / 20.0).max(1.0) + 1500.0
    }

    pub fn new(c: Checked, backend: Arc<dyn Backend>) -> Result<Arc<Model>, Diag> {
        let l = lower(&c)?;
        if l.p0.len() > u16::MAX as usize || l.bufs.len() * 2 > u16::MAX as usize {
            return Err(Diag::plain("This program is too large for this version."));
        }
        let code = backend.compile(&l.kernels, &l.grid).map_err(Diag::plain)?;
        let mut rows = HashMap::new();
        let dims = l.grid.dims as u8;
        rows.insert(Range::Cells, l.grid.rows(Range::Cells));
        for d in 0..dims {
            rows.insert(Range::Faces(d), l.grid.rows(Range::Faces(d)));
            for hi in [false, true] {
                for face in std::iter::once(None).chain((0..dims).map(Some)) {
                    let r = Range::Side { dim: d, hi, face };
                    rows.insert(r, l.grid.rows(r));
                }
            }
        }
        let nbr = l.grid.cells.as_ref().map_or(vec![], |c| c.nbr.iter().map(|n| Nbr(n.as_ptr())).collect());
        let geo_moves = moves_with_params(&c);
        let m = Model { c, l, backend, code, back: OnceLock::new(), rows, nbr, geo: OnceLock::new(), geo_moves, history: if cfg!(target_arch = "wasm32") { 160 << 20 } else { 700 << 20 } };
        m.geometry(&m.l.p0)?;
        Ok(Arc::new(m))
    }

    /// The same world on cells `by` times smaller (or larger, below 1). None if that doesn't
    /// come out in whole cells.
    pub fn refined(&self, by: f64) -> Option<Result<Arc<Model>, Diag>> {
        let mut c = self.c.clone();
        match &mut c.prog.space {
            Space::Grid { n, .. } => {
                for v in n.iter_mut() {
                    let new = *v as f64 * by;
                    if new < 4.0 || (new - new.round()).abs() > 1e-9 {
                        return None;
                    }
                    *v = new.round() as usize;
                }
            }
            Space::Cells { n, .. } => *n = ((*n as f64 * by * by).round() as usize).max(16),
        }
        Some(Model::new(c, self.backend.clone()))
    }

    pub fn params(&self) -> Vec<f64> {
        self.l.p0.clone()
    }

    fn geometry(&self, p: &[f64]) -> Result<Geo2, Diag> {
        if let Some(g) = self.geo.get() {
            return Ok(g.clone());
        }
        let g = Geometry::new(&self.c, &self.l.grid, &p[..self.l.user])?;
        let all: Vec<Option<Vec<f64>>> = self
            .l
            .bufs
            .iter()
            .map(|(_, k)| match k {
                BufKind::Geo(q) => Some(g.build(*q)),
                _ => None,
            })
            .collect();
        for (i, h) in self.c.prog.holds.iter().enumerate() {
            let mut any = matches!(h.place, Place::Sides(_));
            for ((_, k), v) in self.l.bufs.iter().zip(&all) {
                if matches!(k, BufKind::Geo(Geo::Held(j) | Geo::HeldFace(j, _)) if *j as usize == i) {
                    any |= v.as_ref().unwrap().iter().any(|v| *v > 0.0);
                }
            }
            if !any {
                return Err(Diag::new("This holds nothing: no cell lies inside it.", h.span).hint(format!("It may be inside a wall, outside the world, or smaller than a cell ({:.3} wide).", self.l.grid.h)));
            }
        }
        let g = Arc::new(all);
        if !self.geo_moves {
            let _ = self.geo.set(g.clone());
        }
        Ok(g)
    }

    /// Cells inside walls, for drawing.
    pub fn walls(&self, p: &[f64]) -> Vec<bool> {
        Geometry::new(&self.c, &self.l.grid, &p[..self.l.user]).map(|g| g.walls().to_vec()).unwrap_or_default()
    }

    /// Where influence on a buffer is kept, if anything upstream cares about it.
    fn adj(&self, b: Buf) -> Option<Buf> {
        (!matches!(self.l.bufs[b as usize].1, BufKind::Geo(_))).then(|| b + self.l.bufs.len() as Buf)
    }

    /// The reverse kernels, one for each forward kernel.
    pub fn reverse_kernels(&self) -> Vec<Kernel> {
        let l = &self.l;
        let last = l.t;
        let slot = |p: u16| ((p as usize) < last).then_some(p as usize);
        let adj = |b: Buf| self.adj(b);
        l.kernels.iter().map(|k| if k.accums.is_empty() { reverse(k, &Wiring { adj: &adj, slot: &slot }).unwrap_or_default() } else { Kernel::default() }).collect()
    }

    fn back(&self) -> Result<(&Code, &[Kernel]), Diag> {
        let r = self.back.get_or_init(|| {
            let ks = self.reverse_kernels();
            let code = self.backend.compile(&ks, &self.l.grid)?;
            Ok((ks, code))
        });
        r.as_ref().map(|(k, c)| (c, k.as_slice())).map_err(|e| Diag::plain(e.clone()))
    }

    fn tools<'a>(&'a self, back: Option<(&'a Code, &'a [Kernel])>) -> Tools<'a> {
        Tools { l: &self.l, fwd: &self.code, back, rows: &self.rows, nbr: &self.nbr }
    }

    pub fn run(self: &Arc<Model>, p: &[f64], opts: Opts) -> Result<Run, Diag> {
        let mut r = Run::new(self, p, opts)?;
        while r.advance()? {}
        r.finish()?;
        Ok(r)
    }

    /// Params that change walls or held regions act in jumps of a cell, so slopes miss that.
    pub fn is_rough(&self, param: usize) -> bool {
        let name = &self.c.prog.params[param].name;
        let mut hit = false;
        let c = &self.c;
        fn look(c: &Checked, s: &Shape, name: &str, hit: &mut bool) {
            let mut stack: Vec<&Expr> = vec![];
            walk_shape(s, &mut |e| stack.push(e));
            while let Some(e) = stack.pop() {
                if let EK::Name(n, _) = &e.k {
                    *hit |= n == name;
                    if let Some(crate::check::Sym::Let(i)) = c.syms.get(n) {
                        walk(&c.prog.lets[*i].e, &mut |e| stack.push(e));
                    }
                }
            }
        }
        c.prog.walls.iter().for_each(|s| look(c, s, name, &mut hit));
        for h in &c.prog.holds {
            if let Place::In(s) = &h.place {
                look(c, s, name, &mut hit);
            }
        }
        hit
    }
}

/// Numbers too small to matter become zero. Processors are up to a hundred times slower
/// with values near the bottom of their range, and the edge of anything that spreads is
/// full of them. Doing it here keeps results the same on every machine.
fn flush(v: &mut [f64]) {
    for x in v {
        *x = if x.abs() < 1e-90 { 0.0 } else { *x };
    }
}

fn blew_up(t: f64) -> Diag {
    Diag::plain(format!("The numbers blew up at t = {}.", crate::report::num(t))).hint("Something grows without limit: check the signs in your rules. If the physics is right, \"solver auto step 0.01\" sets a smaller time step.")
}

impl Run {
    pub fn new(m: &Arc<Model>, p: &[f64], opts: Opts) -> Result<Run, Diag> {
        let l = &m.l;
        let geo = m.geometry(p)?;
        let mut mem = Mem::new(l, geo, p.to_vec());
        let len = l.grid.len;
        let mut want = vec![];
        for ops in [&l.fixed, &l.init, &l.refresh, &l.bounds.ops, &l.bounds_implicit.ops] {
            touched(l, ops, &mut |b| want.push(b));
        }
        for w in &l.watches {
            touched(l, &w.ops, &mut |b| want.push(b));
            want.push(w.value);
            want.extend(w.cover);
        }
        l.slots.iter().for_each(|s| want.extend([s.state, s.next]));
        want.into_iter().for_each(|b| mem.need(b as usize, len));
        let spec = &m.c.prog.run;
        let n = l.watches.len();
        let mut r = Run {
            m: m.clone(),
            mem,
            t: 0.0,
            end: spec.duration,
            steps: vec![],
            at: vec![],
            times: vec![],
            raw: vec![vec![]; n],
            snaps: vec![],
            every: 1,
            method: Method::default(),
            done: false,
            steady: false,
            opts,
            try_dt: 0.0,
            seen: vec![],
            look: 4,
            next_look: 1,
            budgets: vec![],
            sums: vec![0.0; p.len()],
        };
        let tools = m.tools(None);
        let mut none = vec![0.0; p.len()];
        r.mem.p[l.t] = 0.0;
        r.mem.p[l.dt] = 0.0;
        tools.run(&mut r.mem, &l.fixed, &mut none).map_err(|e| r.explain(e, None))?;
        tools.run(&mut r.mem, &l.init, &mut none).map_err(|e| r.explain(e, None))?;
        if let Some(pl) = r.opts.place.clone() {
            let s = r.mem.slice(l.slots[pl.slot].state as usize, len);
            for k in 0..l.grid.count() {
                let i = l.grid.interior(k);
                s[i] += pl.share[k] * (pl.value[k] - s[i]);
            }
            tools.run(&mut r.mem, &l.refresh, &mut none).map_err(|e| r.explain(e, None))?;
        }
        r.choose()?;
        if r.opts.budget {
            r.budgets = l.budgets.iter().map(|b| (0.0, 0.0, vec![0.0; b.2.len()])).collect();
            let v = r.amounts();
            r.budgets.iter_mut().zip(v).for_each(|(b, v)| b.0 = v);
        }
        r.snapshot(0);
        r.sample()?;
        Ok(r)
    }

    fn explain(&self, e: String, w: Option<usize>) -> Diag {
        let prog = &self.m.c.prog;
        if let Some(w) = w {
            let w = &prog.watches[w];
            return Diag::new(format!("The place where \"{}\" is measured {e}.", w.name), w.span).hint(format!("It may be inside a wall, outside the world, or smaller than a cell ({:.3} wide).", self.m.l.grid.h));
        }
        match e.as_str() {
            "negative" => {
                let s = prog.rules.iter().find(|r| self.m.l.implicit.is_some() && prog.fields.iter().any(|f| f.name == r.field && f.kind == FieldKind::Scalar)).map_or(Span::default(), |r| r.span);
                Diag::new("Something here spreads with a negative strength, which would make every wrinkle grow without limit.", s).hint("Check the sign or the range of the number in front of lap() or spread().")
            }
            "piles up" => {
                let h = prog.holds.iter().find(|h| prog.fields.iter().any(|f| f.name == h.field && f.kind == FieldKind::Flow));
                Diag { msg: "More flows into this world than can get out, and a flow can't be squeezed.".into(), span: h.map(|h| h.span), hint: Some("Give it a way out, such as \"open right\", or hold an equal outflow on another side.".into()) }
            }
            _ => Diag::plain(format!("At t = {}: {e}.", crate::report::num(self.t))),
        }
    }

    // ---- how to step --------------------------------------------------------------------

    fn fine(&self) -> f64 {
        if self.opts.fine > 0.0 { self.opts.fine } else { 1.0 }
    }

    fn limit(&mut self, implicit: bool) -> Result<f64, Diag> {
        let m = self.m.clone();
        let l = &m.l;
        let b = if implicit { &l.bounds_implicit } else { &l.bounds };
        self.mem.p[l.t] = self.t;
        let mut none = vec![0.0; self.mem.p.len()];
        m.tools(None).run(&mut self.mem, &b.ops, &mut none).map_err(|e| self.explain(e, None))?;
        let p = &self.mem.p;
        let mut dt = f64::INFINITY;
        for q in &b.limits {
            let lim = match q {
                Limit::Rate(a) => 2.0 / p[*a],
                Limit::Swing(v) => {
                    let g = |i: &usize| if *i == usize::MAX { 1.0 } else { p[*i] };
                    2.0 / v.iter().map(|(a, b)| g(a) * b.iter().map(g).sum::<f64>()).sum::<f64>().sqrt()
                }
            };
            if lim.is_nan() {
                return Err(blew_up(self.t));
            }
            dt = dt.min(lim);
        }
        Ok(dt * if b.varies { 0.8 } else { 0.9 } / self.fine())
    }

    fn choose(&mut self) -> Result<(), Diag> {
        let m = self.m.clone();
        let l = &m.l;
        let spec = &m.c.prog.run;
        let explicit = self.limit(false)?;
        let ease = self.opts.loose.max(1.0).sqrt();
        let coarse = self.end / 400.0 / self.fine() * ease;
        // Reactions that speed themselves up need their error watched; plain spreading does not.
        // Where few steps would do, watching the error costs next to nothing, and plain steps
        // would leave a bias of their own size in every answer.
        let few = self.end / explicit.min(coarse) < 2000.0 * self.fine();
        // Waves that need many steps keep their energy better without corrections; a swing that
        // needs few would be visibly off in its timing.
        let swings = l.has_second && !l.has_vector && few;
        let lively = spec.solver == Solver::Auto && (l.bounds.varies || few) && (!l.leapfrog || swings) && !spec.steady && spec.dt.is_none();
        let mut me = Method { limit: explicit, precise: spec.solver == Solver::Precise || lively, implicit: false };
        if l.implicit.is_some() && spec.solver != Solver::Euler {
            let other = self.limit(true)?;
            let (a, b) = (self.end / explicit.min(coarse), self.end / other.min(coarse));
            // An implicit step costs about as much as this many explicit ones.
            let cost = if l.grid.dims == 1 { 25.0 } else { 40.0 } * if l.leapfrog { 1.0 } else { 3.0 };
            if a > cost * b.max(200.0 / ease) || spec.steady && a > 10.0 * b {
                me.implicit = true;
                me.limit = other;
                me.precise |= !l.leapfrog && !spec.steady;
            }
        }
        self.method = me;
        let mut want = vec![];
        touched(l, self.ops(), &mut |b| want.push(b));
        if self.opts.budget {
            l.budgets.iter().for_each(|b| touched(l, &b.1, &mut |b| want.push(b)));
        }
        want.into_iter().for_each(|b| self.mem.need(b as usize, l.grid.len));
        if self.opts.most > 0 {
            // A run that needs many steps from the outset isn't running away; one whose steps
            // keep shrinking is.
            let expected = self.end / self.method.limit.min(spec.dt.unwrap_or(f64::INFINITY)).min(coarse);
            self.opts.most = self.opts.most.max((expected * 20.0).min(1e9) as usize);
        }
        self.try_dt = coarse.min(self.method.limit) * if self.method.precise { 0.1 } else { 1.0 };
        Ok(())
    }

    fn ops<'a>(&self) -> &'a [StepOp] {
        // The model outlives the run that borrows from it.
        let l: &'a Lowered = unsafe { &*(&self.m.l as *const Lowered) };
        if self.method.implicit {
            l.implicit.as_ref().unwrap()
        } else {
            &l.explicit
        }
    }

    fn moving(&self) -> Vec<(Buf, Buf)> {
        self.m.l.slots.iter().filter(|s| s.moves).map(|s| (s.state, s.next)).collect()
    }

    /// One plain step from the state into itself.
    fn plain(&mut self, t: f64, dt: f64) -> Result<(), Diag> {
        let m = self.m.clone();
        self.mem.p[m.l.t] = t;
        self.mem.p[m.l.dt] = dt;
        let mut sums = std::mem::take(&mut self.sums);
        let ops = self.ops();
        let r = m.tools(None).run(&mut self.mem, ops, &mut sums);
        self.sums = sums;
        r.map_err(|e| self.explain(e, None))?;
        for (s, n) in self.moving() {
            self.mem.swap(s, n);
            flush(self.mem.slice(s as usize, m.l.grid.len));
        }
        Ok(())
    }

    fn save(&self) -> Vec<f64> {
        let len = self.m.l.grid.len;
        let mv = self.moving();
        let mut v = Vec::with_capacity(mv.len() * len);
        mv.iter().for_each(|(s, _)| v.extend_from_slice(self.mem.get(*s, len)));
        v
    }
    fn load(&mut self, v: &[f64]) {
        let len = self.m.l.grid.len;
        for (k, (s, _)) in self.moving().into_iter().enumerate() {
            self.mem.slice(s as usize, len).copy_from_slice(&v[k * len..(k + 1) * len]);
        }
    }

    /// Takes a recorded step again, exactly.
    fn redo(&mut self, s: Step) -> Result<f64, Diag> {
        if !s.double {
            self.plain(s.t, s.dt)?;
            return Ok(0.0);
        }
        let old = self.save();
        self.plain(s.t, s.dt)?;
        let big = self.save();
        self.load(&old);
        self.plain(s.t, s.dt / 2.0)?;
        self.plain(s.t + s.dt / 2.0, s.dt / 2.0)?;
        let len = self.m.l.grid.len;
        // The error of a step goes with its square.
        let loose = if self.opts.loose > 0.0 { self.opts.loose } else { 1.0 };
        let tol = self.m.c.prog.run.tolerance * loose / self.fine().powi(2);
        let mut worst: f64 = 0.0;
        let moving = self.moving();
        self.seen.resize(moving.len(), (f64::INFINITY, f64::NEG_INFINITY));
        for (k, (s, _)) in moving.into_iter().enumerate() {
            let v = self.mem.slice(s as usize, len);
            let a = &big[k * len..(k + 1) * len];
            let was = &old[k * len..(k + 1) * len];
            // A field that is the same everywhere still has a range over time.
            let (mut lo, mut hi) = was.iter().fold(self.seen[k], |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            self.seen[k] = (lo, hi);
            let mut e = 0.0f64;
            for (v, a) in v.iter_mut().zip(a) {
                lo = lo.min(*v);
                hi = hi.max(*v);
                e = e.max((*v - a).abs());
                *v = 2.0 * *v - a;
            }
            worst = worst.max(e / (tol * (hi - lo).max(hi.abs().max(lo.abs()) * 1e-3).max(1e-30)));
        }
        Ok(worst)
    }

    fn step_to(&mut self, goal: f64) -> Result<(), Diag> {
        let fixed = self.m.c.prog.run.dt;
        let varies = if self.method.implicit { self.m.l.bounds_implicit.varies } else { self.m.l.bounds.varies };
        while self.t < goal - 1e-9 * goal.abs().max(1e-300) {
            // Finding the longest safe step costs about as much as a step, so it is done often
            // while things change quickly and seldom while they don't.
            if varies && self.steps.len() >= self.next_look {
                let new = self.limit(self.method.implicit)?;
                let moved = maths::log(new / self.method.limit).abs();
                self.look = if moved > 0.05 { (self.look / 2).max(4) } else if moved < 0.015 { (self.look * 2).min(64) } else { self.look };
                self.next_look = self.steps.len() + self.look;
                self.method.limit = new;
            }
            let left = goal - self.t;
            let mut cap = self.method.limit;
            if let Some(f) = fixed {
                cap = cap.min(f / self.fine());
            }
            if !(cap > 0.0) || self.end / cap > 2e8 {
                return Err(blew_up(self.t));
            }
            let mut want = cap;
            if self.method.precise {
                want = want.min(self.try_dt);
            }
            let k = (left / want - 1e-9).ceil().max(1.0);
            let mut s = Step { t: self.t, dt: left / k, double: self.method.precise };
            if self.opts.budget {
                self.budget(s.dt)?;
            }
            if s.double {
                let old = self.save();
                loop {
                    let e = self.redo(s)?;
                    if !e.is_finite() {
                        return Err(blew_up(self.t));
                    }
                    self.try_dt = s.dt * (0.8 / e.max(1e-6).sqrt()).clamp(0.2, 2.5);
                    if e <= 1.5 || s.dt < 1e-9 * self.end {
                        break;
                    }
                    self.load(&old);
                    s.dt = left / (left / self.try_dt).ceil();
                }
            } else {
                self.redo(s)?;
            }
            self.steps.push(s);
            self.t = if (s.t + s.dt - goal).abs() < 1e-9 * goal.abs() { goal } else { s.t + s.dt };
            self.snapshot(self.steps.len());
            if self.opts.most > 0 && self.steps.len() > self.opts.most {
                return Err(Diag::plain(format!("Things change too fast to follow after t = {}.", crate::report::num(self.t))));
            }
            if self.opts.cap > 0.0 && self.steps.len() % 64 == 0 && self.work() > self.opts.cap {
                return Err(Diag::plain("This would cost more than it may."));
            }
            if self.steps.len() > 20_000_000 {
                return Err(Diag::plain("This needs more than 20 million time steps.").hint("Use a coarser grid or a shorter run, or \"solver precise\"."));
            }
        }
        Ok(())
    }

    fn snapshot(&mut self, k: usize) {
        if !self.opts.tape || k % self.every != 0 {
            return;
        }
        let v = self.save();
        // Half the memory is kept free for replaying.
        let most = (self.m.history / 2 / (v.len() * 8).max(1)).max(4);
        if self.snaps.len() >= most {
            self.every *= 2;
            let e = self.every;
            self.snaps.retain(|s| s.0 % e == 0);
            if k % e != 0 {
                return;
            }
        }
        self.snaps.push((k, v));
    }

    fn sample(&mut self) -> Result<(), Diag> {
        let m = self.m.clone();
        self.mem.p[m.l.t] = self.t;
        for w in 0..m.l.watches.len() {
            let v = m.tools(None).watch(&mut self.mem, w).map_err(|e| self.explain(e, Some(w)))?;
            if !v.is_finite() {
                return Err(blew_up(self.t));
            }
            self.raw[w].push(v);
        }
        self.at.push(self.steps.len());
        self.times.push(self.t);
        Ok(())
    }

    /// Runs on to the next sample. False once the run is over.
    pub fn advance(&mut self) -> Result<bool, Diag> {
        if self.done {
            return Ok(false);
        }
        let k = self.times.len();
        if self.m.c.prog.run.steady {
            let before = self.save();
            let first = (self.method.limit * 20.0).min(self.end / 50.0);
            let goal = (self.t * 1.15).max(self.t + first).min(self.end);
            self.step_to(goal)?;
            self.sample()?;
            let after = self.save();
            let len = self.m.l.grid.len;
            let mut worst: f64 = 0.0;
            for (a, b) in after.chunks(len).zip(before.chunks(len)) {
                let (mut lo, mut hi, mut d) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
                for (a, b) in a.iter().zip(b) {
                    lo = lo.min(*a);
                    hi = hi.max(*a);
                    d = d.max((a - b).abs());
                }
                worst = worst.max(d / (hi - lo).max(hi.abs() * 1e-6).max(1e-12));
            }
            self.steady = worst < 2e-6 && k > 8;
            self.done = self.steady || self.t >= self.end;
        } else {
            let n = ((SAMPLES as f64 / self.opts.loose.max(1.0).sqrt()) as usize).max(40);
            let goal = if k >= n { self.end } else { self.end * k as f64 / n as f64 };
            self.step_to(goal)?;
            self.sample()?;
            self.done = k >= n;
        }
        if self.sum_check() {
            return Err(blew_up(self.t));
        }
        if let Some(stop) = &self.opts.stop {
            if stop(self.t / self.end) {
                return Err(Diag::plain("Stopped."));
            }
        }
        Ok(!self.done)
    }

    fn sum_check(&self) -> bool {
        let g = &self.m.l.grid;
        self.moving().iter().any(|(s, _)| !self.mem.get(*s, g.len).iter().step_by(7).sum::<f64>().is_finite())
    }

    fn finish(&mut self) -> Result<(), Diag> {
        if self.opts.budget {
            let v = self.amounts();
            self.budgets.iter_mut().zip(v).for_each(|(b, v)| b.1 = v);
        }
        Ok(())
    }

    fn amounts(&self) -> Vec<f64> {
        let l = &self.m.l;
        let walls = self.m.walls(&self.mem.p);
        l.budgets
            .iter()
            .map(|b| {
                let s = l.slots.iter().find(|s| s.field == b.0 && !s.velocity).unwrap();
                let v = self.mem.get(s.state, l.grid.len);
                (0..l.grid.count()).filter(|k| !walls[*k]).map(|k| v[l.grid.interior(k)] * l.grid.cells.as_ref().map_or(l.grid.volume(), |c| c.area[k])).sum()
            })
            .collect()
    }

    fn budget(&mut self, dt: f64) -> Result<(), Diag> {
        let m = self.m.clone();
        self.mem.p[m.l.t] = self.t;
        for (k, b) in m.l.budgets.iter().enumerate() {
            let mut s = vec![0.0; self.mem.p.len()];
            m.tools(None).run(&mut self.mem, &b.1, &mut s).map_err(|e| self.explain(e, None))?;
            for (q, sw) in b.2.iter().enumerate() {
                self.budgets[k].2[q] += dt * s[*sw];
            }
        }
        Ok(())
    }

    pub fn steps(&self) -> usize {
        self.steps.len()
    }
    /// What the run has cost, counted in cells updated, so that it is the same on every machine.
    pub fn work(&self) -> f64 {
        // One iteration of a solver goes over all cells some fifteen times.
        let n = self.m.l.grid.count() as f64;
        self.steps.len() as f64 * self.m.per_step() + self.mem.iterations() as f64 * (15.0 * n + 1500.0)
    }
    pub fn p(&self) -> &[f64] {
        &self.mem.p
    }

    // ---- reading ------------------------------------------------------------------------------

    /// What a watch showed over time; a tally adds up as it goes.
    pub fn series(&self, w: usize) -> Vec<f64> {
        if !self.m.l.watches[w].tally {
            return self.raw[w].clone();
        }
        let mut s = 0.0;
        let mut out = vec![0.0];
        for k in 1..self.times.len() {
            s += (self.times[k] - self.times[k - 1]) * (self.raw[w][k] + self.raw[w][k - 1]) / 2.0;
            out.push(s);
        }
        out
    }

    fn spread(&self, w: usize, k: usize, weight: f64, out: &mut Vec<(usize, f64)>) {
        if self.m.l.watches[w].tally {
            for j in 1..=k {
                let d = (self.times[j] - self.times[j - 1]) / 2.0 * weight;
                out.push((j - 1, d));
                out.push((j, d));
            }
        } else {
            out.push((k, weight));
        }
    }

    pub fn pick(&self, w: usize, how: &How) -> Pick {
        let s = self.series(w);
        let last = s.len() - 1;
        let mut weights = vec![];
        let best = |up: bool| (0..=last).fold(0, |b, k| if if up { s[k] > s[b] } else { s[k] < s[b] } { k } else { b });
        let (value, time) = match how {
            How::End => {
                self.spread(w, last, 1.0, &mut weights);
                (s[last], self.times[last])
            }
            How::Highest | How::Lowest => {
                let k = best(*how == How::Highest);
                self.spread(w, k, 1.0, &mut weights);
                (s[k], self.times[k])
            }
            How::Mean => {
                let span = self.times[last].max(1e-300);
                let mut v = 0.0;
                for k in 1..=last {
                    let d = (self.times[k] - self.times[k - 1]) / 2.0 / span;
                    v += d * (s[k] + s[k - 1]);
                    self.spread(w, k - 1, d, &mut weights);
                    self.spread(w, k, d, &mut weights);
                }
                (v, self.times[last])
            }
            How::At(t) => {
                let k = self.times.partition_point(|x| x < t).clamp(1, last.max(1)).min(last);
                if k == 0 {
                    self.spread(w, 0, 1.0, &mut weights);
                    (s[0], 0.0)
                } else {
                    let f = ((t - self.times[k - 1]) / (self.times[k] - self.times[k - 1])).clamp(0.0, 1.0);
                    self.spread(w, k - 1, 1.0 - f, &mut weights);
                    self.spread(w, k, f, &mut weights);
                    (s[k - 1] * (1.0 - f) + s[k] * f, *t)
                }
            }
        };
        weights.sort_by_key(|w| w.0);
        let mut merged: Vec<(usize, f64)> = vec![];
        for (k, v) in weights {
            match merged.last_mut() {
                Some(l) if l.0 == k => l.1 += v,
                _ => merged.push((k, v)),
            }
        }
        Pick { watch: w, value, weights: merged, time }
    }

    /// A field or formula that is shown, over the interior cells.
    pub fn frame(&mut self, show: usize) -> Result<Vec<f32>, Diag> {
        let m = self.m.clone();
        let s = &m.l.shows[show];
        let mut want = vec![];
        touched(&m.l, &s.ops, &mut |b| want.push(b));
        want.into_iter().for_each(|b| self.mem.need(b as usize, m.l.grid.len));
        self.mem.p[m.l.t] = self.t;
        let mut none = vec![0.0; self.mem.p.len()];
        m.tools(None).run(&mut self.mem, &s.ops, &mut none).map_err(|e| self.explain(e, None))?;
        Ok(m.l.grid.compact(self.mem.get(s.value, m.l.grid.len)).into_iter().map(|v| v as f32).collect())
    }

    /// The current value of a slot over the interior cells.
    pub fn slot(&self, s: usize) -> Vec<f64> {
        let l = &self.m.l;
        l.grid.compact(self.mem.get(l.slots[s].state, l.grid.len))
    }

    /// What a slot held at the very start, for a run that kept its history or hasn't begun.
    pub fn slot_start(&self, s: usize) -> Vec<f64> {
        let l = &self.m.l;
        let len = l.grid.len;
        match self.moving().iter().position(|(b, _)| *b == l.slots[s].state).filter(|_| !self.snaps.is_empty()) {
            Some(k) => l.grid.compact(&self.snaps[0].1[k * len..(k + 1) * len]),
            None => self.slot(s),
        }
    }

    /// Velocities at cell centres, one list per direction.
    pub fn vector(&self, field: usize) -> Vec<Vec<f32>> {
        let l = &self.m.l;
        let g = &l.grid;
        (0..g.dims)
            .map(|d| {
                let s = l.slots.iter().find(|s| s.field == field && s.comp == Some(d as u8) && !s.velocity).unwrap();
                let v = self.mem.get(s.state, g.len);
                (0..g.count()).map(|k| g.interior(k)).map(|i| ((v[i] + v[i + g.stride[d]]) / 2.0) as f32).collect()
            })
            .collect()
    }

    // ---- backwards ---------------------------------------------------------------------------------

    /// Follows influence back from a weighted set of samples to everything that shaped them.
    /// `seeds` are (watch, sample, weight).
    pub fn back(&mut self, seeds: &[(usize, usize, f64)], trail: bool) -> Result<Back, Diag> {
        assert!(self.opts.tape && self.done, "this run kept no history");
        let m = self.m.clone();
        let l = &m.l;
        let tools = m.tools(Some(m.back()?));
        let (len, nb) = (l.grid.len, l.bufs.len());
        for b in 0..nb {
            if !matches!(l.bufs[b].1, BufKind::Geo(_)) && !self.mem.ptr[b].is_null() {
                self.mem.need(nb + b, len);
                self.mem.slice(nb + b, len).fill(0.0);
            }
        }
        self.mem.pbar.fill(0.0);
        self.mem.forget();
        let undo = reversed(self.ops(), tools.back.unwrap().1, 0);
        // Temporaries a step fills, whose influence starts from nothing each time.
        let mut temps = vec![];
        touched(l, self.ops(), &mut |b| {
            if matches!(l.bufs[b as usize].1, BufKind::Temp) && !temps.contains(&b) {
                temps.push(b);
            }
        });
        let mut b = Backward { tools, undo, temps, seeds, trail: vec![], want_trail: trail };
        let last = seeds.iter().filter(|s| s.2 != 0.0).map(|s| self.at[s.1]).max().unwrap_or(0);
        let snaps = std::mem::take(&mut self.snaps);
        let steps = std::mem::take(&mut self.steps);
        let res = (|| {
            let mut hi = last;
            let mut top = true;
            for (k, v) in snaps.iter().rev() {
                if *k > hi {
                    continue;
                }
                self.stretch(&mut b, &steps, *k, hi, v, top)?;
                top = false;
                hi = *k;
            }
            // The state at the very start, and its own readings.
            self.load(&snaps[0].1);
            Ok(())
        })();
        self.steps = steps;
        self.snaps = snaps;
        res?;
        self.mem.p[l.t] = 0.0;
        self.mem.p[l.dt] = 0.0;
        let und = |ops: &[StepOp]| reversed(ops, b.tools.back.unwrap().1, 0);
        b.tools.undo(&mut self.mem, &und(&l.refresh)).map_err(Diag::plain)?;
        let start: Vec<Vec<f64>> = l.slots.iter().map(|s| l.grid.compact(self.mem.get(s.state + nb as Buf, len))).collect();
        if let Some(pl) = self.opts.place.clone() {
            let s = self.mem.slice(nb + l.slots[pl.slot].state as usize, len);
            for k in 0..l.grid.count() {
                s[l.grid.interior(k)] *= 1.0 - pl.share[k];
            }
        }
        b.tools.undo(&mut self.mem, &und(&l.init)).map_err(Diag::plain)?;
        b.tools.undo(&mut self.mem, &und(&l.fixed)).map_err(Diag::plain)?;
        let mut trail = b.trail;
        trail.reverse();
        Ok(Back { params: self.mem.pbar[..l.t].to_vec(), start, trail })
    }

    fn seed_at(&mut self, b: &mut Backward, step: usize, t: f64) {
        self.mem.p[self.m.l.t] = t;
        for k in (0..self.at.len()).filter(|k| self.at[*k] == step).collect::<Vec<_>>() {
            for (w, _, v) in b.seeds.iter().filter(|s| s.1 == k) {
                b.tools.seed(&mut self.mem, *w, *v);
            }
            if b.want_trail {
                let l = &self.m.l;
                let nb = l.bufs.len() as Buf;
                let mut sum = vec![0f32; l.grid.count()];
                for s in l.slots.iter().filter(|s| s.moves && !s.pressure && !s.velocity) {
                    let v = l.grid.compact(self.mem.get(s.state + nb, l.grid.len));
                    sum.iter_mut().zip(v).for_each(|(a, v)| *a += v.abs() as f32);
                }
                b.trail.push(sum);
            }
        }
    }

    /// Goes back from step `hi` to step `lo`, whose state is known. Long stretches are split
    /// in half, so memory grows only with the logarithm of the number of steps.
    fn stretch(&mut self, b: &mut Backward, steps: &[Step], lo: usize, hi: usize, from: &[f64], top: bool) -> Result<(), Diag> {
        let room = (self.m.history / 2 / (from.len() * 8).max(1)).max(4);
        if hi - lo > room {
            let mid = (lo + hi) / 2;
            self.load(from);
            for s in &steps[lo..mid] {
                self.redo(*s)?;
            }
            let state = self.save();
            self.stretch(b, steps, mid, hi, &state, top)?;
            return self.stretch(b, steps, lo, mid, from, false);
        }
        self.load(from);
        let mut states = vec![];
        for (k, s) in steps[lo..hi].iter().enumerate() {
            states.push(self.save());
            // The state after the last step is only needed to start from.
            if top || lo + k + 1 < hi {
                self.redo(*s)?;
            }
        }
        if top {
            let t = if hi == 0 { 0.0 } else { steps[hi - 1].t + steps[hi - 1].dt };
            self.seed_at(b, hi, t);
        }
        for k in (lo..hi).rev() {
            let s = steps[k];
            let old = states.pop().unwrap();
            if s.double {
                self.undo_double(b, s, &old)?;
            } else {
                self.load(&old);
                self.undo_plain(b, s.t, s.dt)?;
            }
            self.load(&old);
            self.seed_at(b, k, s.t);
        }
        Ok(())
    }

    /// With the state before a step loaded and the influence after it in place, moves the
    /// influence to before it.
    fn undo_plain(&mut self, b: &mut Backward, t: f64, dt: f64) -> Result<(), Diag> {
        let m = self.m.clone();
        let (len, nb) = (m.l.grid.len, m.l.bufs.len() as Buf);
        for (s, n) in self.moving() {
            self.mem.swap(s + nb, n + nb);
            self.mem.slice((s + nb) as usize, len).fill(0.0);
        }
        self.mem.p[m.l.t] = t;
        self.mem.p[m.l.dt] = dt;
        // Fill the temporaries with what they held during this step.
        let mut none = vec![0.0; self.mem.p.len()];
        let ops = self.ops();
        b.tools.run(&mut self.mem, ops, &mut none).map_err(|e| self.explain(e, None))?;
        for q in &b.temps {
            self.mem.slice((q + nb) as usize, len).fill(0.0);
        }
        b.tools.undo(&mut self.mem, &b.undo).map_err(|e| self.explain(e, None))?;
        for (s, _) in self.moving() {
            flush(self.mem.slice((s + nb) as usize, len));
        }
        Ok(())
    }

    /// The step was N = 2C - A, with A one full step and C two half steps.
    fn undo_double(&mut self, b: &mut Backward, s: Step, old: &[f64]) -> Result<(), Diag> {
        let len = self.m.l.grid.len;
        let nb = self.m.l.bufs.len() as Buf;
        let mv = self.moving();
        let take = |r: &mut Run| -> Vec<f64> { mv.iter().flat_map(|(s, _)| r.mem.get(s + nb, len).to_vec()).collect() };
        let put = |r: &mut Run, v: &[f64], k: f64| {
            for (i, (s, _)) in mv.iter().enumerate() {
                r.mem.slice((s + nb) as usize, len).iter_mut().zip(&v[i * len..]).for_each(|(a, v)| *a = v * k);
            }
        };
        let bar = take(self);
        let h = s.dt / 2.0;
        self.load(old);
        self.plain(s.t, h)?;
        put(self, &bar, 2.0);
        self.undo_plain(b, s.t + h, h)?;
        self.load(old);
        self.undo_plain(b, s.t, h)?;
        let half = take(self);
        put(self, &bar, -1.0);
        self.load(old);
        self.undo_plain(b, s.t, s.dt)?;
        for (i, (s, _)) in mv.iter().enumerate() {
            self.mem.slice((s + nb) as usize, len).iter_mut().zip(&half[i * len..]).for_each(|(a, v)| *a += v);
        }
        Ok(())
    }
}

struct Backward<'a> {
    tools: Tools<'a>,
    undo: Vec<Undo>,
    temps: Vec<Buf>,
    seeds: &'a [(usize, usize, f64)],
    trail: Vec<Vec<f32>>,
    want_trail: bool,
}
