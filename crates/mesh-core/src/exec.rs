//! Runs lists of step operations over memory, forwards and in reverse.

use crate::grid::{Grid, Range, Row, GHOST};
use crate::kir::*;
use crate::lower::{Fill, Lowered, StepOp, WatchL};
use crate::ast::Agg;
use crate::solve::Solver;
use std::any::Any;
use std::collections::HashMap;
use std::sync::Arc;

/// A compiled kernel. It handles `n` cells that follow each other in memory from `start`.
/// `acc` holds running totals, indexed like the parameters `p`.
pub type KernelFn = unsafe extern "C" fn(bufs: *const *mut f64, nbr: *const *const i32, p: *const f64, acc: *mut f64, start: usize, n: usize);

/// Kernels in runnable form.
pub enum Code {
    Machine { fns: Vec<KernelFn>, keep: Arc<dyn Any + Send + Sync> },
    Interpreted(Vec<Kernel>, [i64; 3]),
}

/// Turns kernels into something that runs.
pub trait Backend: Send + Sync {
    fn name(&self) -> &str;
    fn compile(&self, kernels: &[Kernel], grid: &Grid) -> Result<Code, String>;
}

/// Walks the kernels directly. It needs no compiler, and it is what the others are tested against.
pub struct Interpreter;
impl Backend for Interpreter {
    fn name(&self) -> &str {
        "interpreter"
    }
    fn compile(&self, kernels: &[Kernel], grid: &Grid) -> Result<Code, String> {
        Ok(Code::Interpreted(kernels.to_vec(), grid.stride.map(|s| s as i64)))
    }
}

const BLOCK: usize = 32;

/// Runs one row, a block of cells at a time.
unsafe fn interpret(k: &Kernel, stride: &[i64; 3], bufs: *const *mut f64, nbr: *const *const i32, p: *const f64, acc: *mut f64, start: usize, n: usize) {
    let mut reg = vec![[0.0f64; BLOCK]; k.ops.len()];
    let shift = |o: &[i8; 3]| (0..3).map(|d| o[d] as i64 * stride[d]).sum::<i64>();
    let mut s = start;
    while s < start + n {
        let m = BLOCK.min(start + n - s);
        for i in 0..k.ops.len() {
            let mut r = [0.0; BLOCK];
            match &k.ops[i] {
                Op::Const(v) => r = [*v; BLOCK],
                Op::Param(q) => r = [*p.add(*q as usize); BLOCK],
                Op::Load(b, At::Off(o)) => {
                    let base = (*bufs.add(*b as usize)).offset((s as i64 + shift(o)) as isize);
                    for (q, r) in r[..m].iter_mut().enumerate() {
                        *r = *base.add(q);
                    }
                }
                Op::Load(b, At::Nbr(j)) => {
                    let (base, at) = (*bufs.add(*b as usize), (*nbr.add(*j as usize)).add(s));
                    for (q, r) in r[..m].iter_mut().enumerate() {
                        *r = *base.add(*at.add(q) as usize);
                    }
                }
                Op::Un(o, a) => {
                    for q in 0..m {
                        r[q] = eval_un(*o, reg[*a as usize][q]);
                    }
                }
                Op::Bin(o, a, b) => {
                    for q in 0..m {
                        r[q] = eval_bin(*o, reg[*a as usize][q], reg[*b as usize][q]);
                    }
                }
                Op::Select(c, a, b) => {
                    for q in 0..m {
                        r[q] = if reg[*c as usize][q] != 0.0 { reg[*a as usize][q] } else { reg[*b as usize][q] };
                    }
                }
                Op::Noise(v) => {
                    for q in 0..m {
                        let g = |i: usize| reg[v[i] as usize][q];
                        r[q] = noise(g(0), g(1), g(2), g(3), g(4));
                    }
                }
            }
            reg[i] = r;
        }
        for t in &k.stores {
            let base = *bufs.add(t.buf as usize);
            for q in 0..m {
                let at = match t.at {
                    At::Off(o) => base.offset(((s + q) as i64 + shift(&o)) as isize),
                    At::Nbr(j) => base.add(*(*nbr.add(j as usize)).add(s + q) as usize),
                };
                let v = reg[t.node as usize][q];
                *at = if t.mode == Mode::Set { v } else { *at + v };
            }
        }
        for a in &k.accums {
            let at = acc.add(a.slot as usize);
            for v in &reg[a.node as usize][..m] {
                *at = if a.max { eval_bin(Bi::Max, *v, *at) } else { *at + v };
            }
        }
        s += m;
    }
}

impl Code {
    #[allow(clippy::too_many_arguments)]
    unsafe fn row(&self, k: usize, bufs: *const *mut f64, nbr: *const *const i32, p: *const f64, acc: *mut f64, r: Row) {
        match self {
            Code::Machine { fns, .. } => fns[k](bufs, nbr, p, acc, r.start, r.n),
            Code::Interpreted(ks, stride) => interpret(&ks[k], stride, bufs, nbr, p, acc, r.start, r.n),
        }
    }
}

/// The reverse of an operation. Kernels are indices into the reverse code.
#[derive(Clone, Debug)]
pub enum Undo {
    Kernel { k: usize, range: Range },
    Op(StepOp),
}

#[derive(Clone, Copy)]
struct Shared(*const *mut f64, *const *const i32, *const f64);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}
impl Shared {
    fn get(&self) -> (*const *mut f64, *const *const i32, *const f64) {
        (self.0, self.1, self.2)
    }
}

/// The memory of one run.
pub struct Mem {
    keep: Vec<Option<Box<[f64]>>>,
    pub ptr: Vec<*mut f64>,
    pub p: Vec<f64>,
    /// Influence on each parameter.
    pub pbar: Vec<f64>,
    solvers: HashMap<(bool, Buf), Solver>,
    scratch: [Vec<f64>; 4],
    _geo: Arc<Vec<Option<Vec<f64>>>>,
}
unsafe impl Send for Mem {}
unsafe impl Sync for Mem {}

/// Everything about a model that running needs.
pub struct Tools<'a> {
    pub l: &'a Lowered,
    pub fwd: &'a Code,
    pub back: Option<(&'a Code, &'a [Kernel])>,
    pub rows: &'a HashMap<Range, Vec<Row>>,
    pub nbr: &'a [Nbr],
}

#[derive(Clone, Copy)]
pub struct Nbr(pub *const i32);
unsafe impl Send for Nbr {}
unsafe impl Sync for Nbr {}

/// Watches weigh cells: how much, and what to divide by.
struct Weights {
    total: f64,
}

impl Mem {
    pub fn new(l: &Lowered, geo: Arc<Vec<Option<Vec<f64>>>>, p: Vec<f64>) -> Mem {
        let n = l.bufs.len();
        let mut ptr = vec![std::ptr::null_mut(); 2 * n];
        for (i, g) in geo.iter().enumerate() {
            if let Some(g) = g {
                // Kernels never store to geometry: nothing is wired to do so.
                ptr[i] = g.as_ptr() as *mut f64;
            }
        }
        Mem { keep: (0..2 * n).map(|_| None).collect(), ptr, pbar: vec![0.0; p.len()], p, solvers: HashMap::new(), scratch: Default::default(), _geo: geo }
    }
    pub fn need(&mut self, b: usize, len: usize) {
        if self.ptr[b].is_null() {
            let mut v = vec![0.0; len].into_boxed_slice();
            self.ptr[b] = v.as_mut_ptr();
            self.keep[b] = Some(v);
        }
    }
    pub fn get(&self, b: Buf, len: usize) -> &[f64] {
        assert!(!self.ptr[b as usize].is_null());
        unsafe { std::slice::from_raw_parts(self.ptr[b as usize], len) }
    }
    /// The memory of a buffer, with a lifetime the caller vouches for: buffers are never
    /// freed or moved while a run exists, and each operation touches distinct ones.
    fn raw<'x>(&self, b: usize, len: usize) -> &'x mut [f64] {
        assert!(!self.ptr[b].is_null());
        unsafe { std::slice::from_raw_parts_mut(self.ptr[b], len) }
    }
    fn view<'x>(&self, b: Buf, len: usize) -> &'x [f64] {
        self.raw(b as usize, len)
    }
    pub fn slice(&mut self, b: usize, len: usize) -> &mut [f64] {
        self.raw(b, len)
    }
    /// Drops guesses left over from an earlier pass, so answers never depend on history.
    pub fn forget(&mut self) {
        self.solvers.values_mut().for_each(|s| s.last.fill(0.0));
    }
    /// Iterations of all the solvers since the start.
    pub fn iterations(&self) -> usize {
        self.solvers.values().map(|s| s.total).sum()
    }
    pub fn swap(&mut self, a: Buf, b: Buf) {
        self.ptr.swap(a as usize, b as usize);
    }
}

/// Buffers an operation list touches.
pub fn touched(l: &Lowered, ops: &[StepOp], f: &mut dyn FnMut(Buf)) {
    for o in ops {
        match o {
            StepOp::Kernel { k, .. } => {
                let k = &l.kernels[*k];
                k.ops.iter().for_each(|o| {
                    if let Op::Load(b, _) = o {
                        f(*b)
                    }
                });
                k.stores.iter().for_each(|s| f(s.buf));
            }
            StepOp::Fill(x) => f(x.buf),
            StepOp::Diffuse { u, c, d, r, w, x, .. } => {
                [u, c, d, r, x].into_iter().for_each(|b| f(*b));
                w[..l.grid.dims].iter().for_each(|b| f(*b));
            }
            StepOp::Project { v, out, p, guess, free, .. } => {
                for q in 0..l.grid.dims {
                    f(v[q]);
                    f(out[q]);
                    f(free[q]);
                }
                f(*p);
                f(*guess);
            }
            StepOp::Signal(w) => {
                let w = &l.watches[*w];
                touched(l, &w.ops, f);
                f(w.value);
                if let Some(c) = w.cover {
                    f(c);
                }
            }
        }
    }
}

/// Visits every interior cell with its position and coordinates.
fn cells(g: &Grid, mut f: impl FnMut(usize, [usize; 3])) {
    for z in 0..g.n[2] {
        for y in 0..g.n[1] {
            let s = g.index([0, y as i64, z as i64]);
            for x in 0..g.n[0] {
                f(s + x, [x, y, z]);
            }
        }
    }
}
/// The cell next to i in direction d, if there is one.
fn beside(g: &Grid, i: usize, c: [usize; 3], d: usize, hi: bool) -> Option<usize> {
    let (n, s) = (g.n[d], g.stride[d]);
    if hi {
        if c[d] + 1 < n {
            Some(i + s)
        } else if g.wrap[d] {
            Some(i + s - n * s)
        } else {
            None
        }
    } else if c[d] > 0 {
        Some(i - s)
    } else if g.wrap[d] {
        Some(i + (n - 1) * s)
    } else {
        None
    }
}

impl Tools<'_> {
    /// Into how many pieces to cut a loop. It depends only on the amount of work, never on
    /// the machine, so that sums come out the same everywhere. Waking threads costs more
    /// than small loops do.
    fn pieces(&self, cells: usize, ops: usize) -> usize {
        if cfg!(feature = "parallel") {
            (cells * ops / 1_000_000).clamp(1, 24)
        } else {
            1
        }
    }

    /// Runs a kernel over a range. Totals are added to `sums`, and maxima go into the parameters.
    fn kernel(&self, m: &mut Mem, code: &Code, kern: &Kernel, k: usize, range: Range, sums: Option<&mut [f64]>) {
        let rows = &self.rows[&range];
        let ptrs: Vec<*const i32> = self.nbr.iter().map(|n| n.0).collect();
        let sh = Shared(m.ptr.as_ptr(), ptrs.as_ptr(), m.p.as_ptr());
        let len = m.p.len();
        let any = !kern.accums.is_empty();
        let run = |rs: &[Row]| -> Vec<f64> {
            let mut acc = vec![0.0; if any { len } else { 0 }];
            let (b, n, p) = sh.get();
            for r in rs {
                unsafe { code.row(k, b, n, p, acc.as_mut_ptr(), *r) };
            }
            acc
        };
        let count: usize = rows.iter().map(|r| r.n).sum();
        let scatter = kern.stores.iter().any(|s| s.at != HERE);
        let tiled = self.l.grid.cells.is_some();
        let mut parts: Vec<Vec<f64>> = vec![];
        let pieces = self.pieces(count, kern.ops.len());
        if pieces > 2 && !matches!(range, Range::Side { .. }) && !(scatter && tiled) {
            #[cfg(feature = "parallel")]
            {
                use rayon::prelude::*;
                // Slabs along the last direction, thick enough that what one adds to its
                // neighbours never reaches the slab after next.
                let plane = if self.l.grid.dims == 3 { rows.len() / self.l.grid.n[2].max(1) } else { 1 };
                let layers = rows.len() / plane.max(1);
                let thick = layers.div_ceil(pieces).max(4) * plane.max(1);
                let slabs: Vec<&[Row]> = rows.chunks(thick).collect();
                if scatter {
                    for colour in 0..2 {
                        let some: Vec<&[Row]> = slabs.iter().skip(colour).step_by(2).copied().collect();
                        parts.extend(some.into_par_iter().map(run).collect::<Vec<_>>());
                    }
                } else {
                    parts = slabs.into_par_iter().map(run).collect();
                }
            }
        } else {
            parts.push(run(rows));
        }
        for a in &kern.accums {
            let s = a.slot as usize;
            if a.max {
                m.p[s] = parts.iter().map(|q| q[s]).fold(0.0, f64::max);
            }
        }
        if let Some(sums) = sums {
            for a in kern.accums.iter().filter(|a| !a.max) {
                let s = a.slot as usize;
                sums[s] += parts.iter().map(|q| q[s]).sum::<f64>();
            }
        }
    }

    pub fn run(&self, m: &mut Mem, ops: &[StepOp], sums: &mut [f64]) -> Result<(), String> {
        for o in ops {
            match o {
                StepOp::Kernel { k, range } => self.kernel(m, self.fwd, &self.l.kernels[*k], *k, *range, Some(sums)),
                StepOp::Fill(f) => self.fill(m, f, false),
                StepOp::Diffuse { .. } => self.diffuse(m, o)?,
                StepOp::Project { .. } => self.project(m, o)?,
                StepOp::Signal(w) => {
                    let v = self.watch(m, *w)?;
                    m.p[self.l.watches[*w].signal.unwrap()] = v;
                }
            }
        }
        Ok(())
    }

    /// Carries influence backwards through a list of operations.
    pub fn undo(&self, m: &mut Mem, ops: &[Undo]) -> Result<(), String> {
        let (code, kerns) = self.back.expect("reverse code");
        for o in ops {
            match o {
                Undo::Kernel { k, range } => {
                    let mut pbar = std::mem::take(&mut m.pbar);
                    self.kernel(m, code, &kerns[*k], *k, *range, Some(&mut pbar));
                    m.pbar = pbar;
                }
                Undo::Op(StepOp::Fill(f)) => self.fill(m, f, true),
                Undo::Op(o @ StepOp::Diffuse { .. }) => self.diffuse_back(m, o)?,
                Undo::Op(o @ StepOp::Project { .. }) => self.project_back(m, o)?,
                Undo::Op(StepOp::Signal(w)) => {
                    let s = self.l.watches[*w].signal.unwrap();
                    let g = std::mem::take(&mut m.pbar[s]);
                    self.seed(m, *w, g);
                }
                Undo::Op(StepOp::Kernel { .. }) => unreachable!(),
            }
        }
        Ok(())
    }

    // ---- ghost cells ---------------------------------------------------------

    fn fill(&self, m: &mut Mem, f: &Fill, back: bool) {
        let g = &self.l.grid;
        let nb = self.l.bufs.len();
        if back && m.ptr[nb + f.buf as usize].is_null() {
            return;
        }
        let v = m.raw(f.buf as usize + if back { nb } else { 0 }, g.len);
        let dims: Vec<usize> = if back { (0..g.dims).rev().collect() } else { (0..g.dims).collect() };
        for d in dims {
            let (n, s) = (g.n[d] as i64, g.stride[d] as i64);
            let face = f.face == Some(d as u8);
            // (ghost, source, sign) along this direction
            let mut pairs: Vec<(i64, i64, f64)> = vec![];
            for k in 1..=GHOST as i64 {
                if g.wrap[d] {
                    pairs.push((-k, (n - k).rem_euclid(n), 1.0));
                    pairs.push((n - 1 + k, (k - 1).rem_euclid(n), 1.0));
                } else if face {
                    pairs.push((-k, k, f.sign[d][0]));
                    if k < GHOST as i64 {
                        pairs.push((n + k, n - k, f.sign[d][1]));
                    }
                } else {
                    pairs.push((-k, k - 1, f.sign[d][0]));
                    pairs.push((n - 1 + k, n - k, f.sign[d][1]));
                }
            }
            let (a, b) = ((d + 1) % 3, (d + 2) % 3);
            // Directions already done are covered in full, so the corners come out right.
            let full = |q: usize| g.n[q] + 2 * g.g[q];
            for u in 0..full(a) {
                for w in 0..full(b) {
                    let base = (u * g.stride[a] + w * g.stride[b]) as i64 + g.g[d] as i64 * s;
                    for (to, from, sign) in &pairs {
                        let (t, q) = ((base + to * s) as usize, (base + from * s) as usize);
                        if back {
                            v[q] += sign * v[t];
                            v[t] = 0.0;
                        } else {
                            v[t] = sign * v[q];
                        }
                    }
                }
            }
        }
    }

    // ---- watched values ----------------------------------------------------------

    fn weigh(&self, m: &Mem, w: &WatchL) -> Weights {
        let g = &self.l.grid;
        let mut total = 0.0;
        for r in &self.rows[&Range::Cells] {
            for i in r.start..r.start + r.n {
                let c = w.cover.map_or(1.0, |c| unsafe { *m.ptr[c as usize].add(i) });
                total += c * g.cells.as_ref().map_or(1.0, |c| c.area[i]);
            }
        }
        Weights { total }
    }

    /// Reads a watch from the current state.
    pub fn watch(&self, m: &mut Mem, w: usize) -> Result<f64, String> {
        let w = &self.l.watches[w];
        let mut none = vec![];
        self.run(m, &w.ops, &mut none)?;
        let g = &self.l.grid;
        let (v, cover) = (m.view(w.value, g.len), w.cover.map(|c| m.view(c, g.len)));
        let area = g.cells.as_ref().map(|c| &c.area);
        let (mut sum, mut hi, mut lo) = (0.0, f64::NEG_INFINITY, f64::INFINITY);
        for r in &self.rows[&Range::Cells] {
            let mut line = 0.0;
            for i in r.start..r.start + r.n {
                let c = cover.map_or(1.0, |c| c[i]);
                line += c * area.map_or(1.0, |a| a[i]) * v[i];
                if c > 0.5 {
                    hi = hi.max(v[i]);
                    lo = lo.min(v[i]);
                }
            }
            sum += line;
        }
        Ok(match w.agg {
            Agg::Total => sum * if area.is_some() { 1.0 } else { g.volume() },
            Agg::Average => {
                let t = self.weigh(m, w).total;
                if t <= 1e-12 {
                    return Err("covers no open cells".into());
                }
                sum / t
            }
            Agg::Highest | Agg::Lowest if hi < lo => return Err("covers no whole open cell".into()),
            Agg::Highest => hi,
            Agg::Lowest => lo,
        })
    }

    /// Adds `s` times the influence of a watch on the current state and parameters.
    pub fn seed(&self, m: &mut Mem, wi: usize, s: f64) {
        if s == 0.0 {
            return;
        }
        let w = &self.l.watches[wi];
        let g = &self.l.grid;
        let nb = self.l.bufs.len();
        // The values have to be those of this moment.
        let _ = self.run(m, &w.ops, &mut []);
        for (b, _) in self.l.bufs.iter().enumerate().filter(|(b, _)| self.temps_of(wi).contains(&(*b as Buf))) {
            m.raw(nb + b, g.len).fill(0.0);
        }
        let total = self.weigh(m, w).total;
        let v = m.view(w.value, g.len);
        let bar = m.raw(nb + w.value as usize, g.len);
        let cover = w.cover.map(|c| m.view(c, g.len));
        let cbar = w.cover.filter(|c| !m.ptr[nb + *c as usize].is_null()).map(|c| m.raw(nb + c as usize, g.len));
        let area = |i: usize| g.cells.as_ref().map_or(1.0, |c| c.area[i]);
        match w.agg {
            Agg::Total | Agg::Average => {
                let (k, mean) = match w.agg {
                    Agg::Total => (if g.cells.is_some() { 1.0 } else { g.volume() }, 0.0),
                    _ => {
                        let mut sum = 0.0;
                        for r in &self.rows[&Range::Cells] {
                            (r.start..r.start + r.n).for_each(|i| sum += cover.map_or(1.0, |c| c[i]) * area(i) * v[i]);
                        }
                        (1.0 / total, sum / total)
                    }
                };
                let mut cbar = cbar;
                for r in &self.rows[&Range::Cells] {
                    for i in r.start..r.start + r.n {
                        bar[i] += s * k * area(i) * cover.map_or(1.0, |c| c[i]);
                        if let Some(c) = &mut cbar {
                            c[i] += s * k * area(i) * (v[i] - mean);
                        }
                    }
                }
            }
            Agg::Highest | Agg::Lowest => {
                let up = w.agg == Agg::Highest;
                let mut best: Option<usize> = None;
                for r in &self.rows[&Range::Cells] {
                    for i in r.start..r.start + r.n {
                        if cover.map_or(1.0, |c| c[i]) > 0.5 && best.is_none_or(|b| if up { v[i] > v[b] } else { v[i] < v[b] }) {
                            best = Some(i);
                        }
                    }
                }
                if let Some(b) = best {
                    bar[b] += s;
                }
            }
        }
        let ops = self.undo_watch(wi);
        let _ = self.undo(m, &ops);
    }

    fn temps_of(&self, w: usize) -> Vec<Buf> {
        let mut v = vec![self.l.watches[w].value];
        for o in &self.l.watches[w].ops {
            if let StepOp::Kernel { k, .. } = o {
                self.l.kernels[*k].stores.iter().for_each(|s| v.push(s.buf));
            }
        }
        v
    }
    fn undo_watch(&self, w: usize) -> Vec<Undo> {
        reversed(&self.l.watches[w].ops, self.back.unwrap().1, self.l.kernels.len())
    }

    // ---- implicit diffusion ---------------------------------------------------------

    fn solver<'s>(&self, m: &'s mut Mem, project: bool, key: Buf) -> (&'s mut Solver, bool) {
        let fresh = !m.solvers.contains_key(&(project, key));
        (m.solvers.entry((project, key)).or_insert_with(|| Solver::new(&self.l.grid)), fresh)
    }

    fn diffuse(&self, m: &mut Mem, op: &StepOp) -> Result<(), String> {
        let StepOp::Diffuse { u, c, d, r, w, x, .. } = op else { unreachable!() };
        let g = &self.l.grid;
        let len = g.len;
        let mut sc = std::mem::take(&mut m.scratch);
        sc.iter_mut().for_each(|s| s.resize(len, 0.0));
        let [aa, bb, ..] = &mut sc;
        let (uv, cv, dv, rv) = (m.view(*u, len), m.view(*c, len), m.view(*d, len), m.view(*r, len));
        let mut bad = false;
        cells(g, |i, q| {
            aa[i] = 0.0;
            bb[i] = 0.0;
            bad |= cv[i] < 0.0 || !cv[i].is_finite();
            if cv[i] > 0.0 {
                aa[i] = 1.0 / cv[i] + dv[i];
                bb[i] = uv[i] / cv[i] + rv[i];
                for dim in 0..g.dims {
                    for hi in [false, true] {
                        if let Some(j) = beside(g, i, q, dim, hi) {
                            if cv[j] <= 0.0 {
                                let k = m.view(w[dim], len)[if hi { j } else { i }];
                                aa[i] += k;
                                bb[i] += k * uv[j];
                            }
                        }
                    }
                }
            }
        });
        if bad {
            m.scratch = sc;
            return Err("negative".into());
        }
        let xv = m.raw(*x as usize, len);
        cells(g, |i, _| xv[i] = uv[i]);
        self.load_diffusion(m, op, &sc[0]);
        let xs = m.raw(*x as usize, len);
        let (s, _) = self.solver(m, false, *c);
        let bb = &sc[1];
        let res = s.solve(&|i| bb[i], xs, 1e-9);
        // Solving leaves cells that are held or inside walls alone.
        let (uv, cv) = (m.view(*u, len), m.view(*c, len));
        let xv = m.raw(*x as usize, len);
        cells(g, |i, _| {
            if cv[i] <= 0.0 {
                xv[i] = uv[i];
            }
        });
        m.scratch = sc;
        res
    }

    fn load_diffusion(&self, m: &mut Mem, op: &StepOp, aa: &[f64]) {
        let StepOp::Diffuse { c, w, .. } = op else { unreachable!() };
        let g = &self.l.grid;
        let len = g.len;
        let mut face = [vec![], vec![], vec![]];
        {
            let cv = m.view(*c, len);
            for dim in 0..g.dims {
                face[dim] = vec![0.0; len];
                let wv = m.view(w[dim], len);
                cells(g, |i, q| {
                    if let Some(j) = beside(g, i, q, dim, false) {
                        if cv[i] > 0.0 && cv[j] > 0.0 {
                            face[dim][i] = wv[i];
                        }
                    }
                });
            }
        }
        let (s, _) = self.solver(m, false, *c);
        s.matrix(g, |i| aa[i], |d, i| face[d][i]);
    }

    /// The matrix is its own mirror image, so influence flows back through the same solve.
    fn diffuse_back(&self, m: &mut Mem, op: &StepOp) -> Result<(), String> {
        let StepOp::Diffuse { u, c, d, r, w, x, .. } = op else { unreachable!() };
        let g = &self.l.grid;
        let (len, nb) = (g.len, self.l.bufs.len());
        let mut sc = std::mem::take(&mut m.scratch);
        sc.iter_mut().for_each(|s| s.resize(len, 0.0));
        let (uv, cv, dv, rv, xv) = (m.view(*u, len), m.view(*c, len), m.view(*d, len), m.view(*r, len), m.view(*x, len));
        let xbar = m.raw(nb + *x as usize, len);
        {
            let [aa, lam, ..] = &mut sc;
            cells(g, |i, q| {
                aa[i] = 0.0;
                lam[i] = 0.0;
                if cv[i] > 0.0 {
                    aa[i] = 1.0 / cv[i] + dv[i];
                    for dim in 0..g.dims {
                        for hi in [false, true] {
                            if let Some(j) = beside(g, i, q, dim, hi) {
                                if cv[j] <= 0.0 {
                                    aa[i] += m.view(w[dim], len)[if hi { j } else { i }];
                                }
                            }
                        }
                    }
                }
            });
        }
        let _ = (uv, rv, dv);
        self.load_diffusion(m, op, &sc[0]);
        let xb: Vec<f64> = xbar.to_vec();
        let cv = m.view(*c, len).to_vec();
        let (s, _) = self.solver(m, false, *c);
        let lam = &mut sc[1];
        let res = s.solve(&|i| if cv[i] > 0.0 { xb[i] } else { 0.0 }, lam, 1e-9);
        let (dv, rv) = (m.view(*d, len), m.view(*r, len));
        let bar = |b: Buf| -> Option<&mut [f64]> { (!m.ptr[nb + b as usize].is_null()).then(|| m.raw(nb + b as usize, len)) };
        let (mut ub, mut cb, mut db, mut rb) = (bar(*u), bar(*c), bar(*d), bar(*r));
        cells(g, |i, q| {
            let live = cv[i] > 0.0;
            let mut flow = rv[i] - dv[i] * xv[i];
            let mut u_in = if live { lam[i] / cv[i] } else { xb[i] };
            for dim in 0..g.dims {
                let wv = m.view(w[dim], len);
                for hi in [false, true] {
                    if let Some(j) = beside(g, i, q, dim, hi) {
                        let k = wv[if hi { j } else { i }];
                        flow += k * (xv[j] - xv[i]);
                        if !live && cv[j] > 0.0 {
                            u_in += k * lam[j];
                        }
                        if !hi {
                            let li = if live { lam[i] } else { 0.0 };
                            let lj = if cv[j] > 0.0 { lam[j] } else { 0.0 };
                            if let Some(wb) = bar(w[dim]) {
                                wb[i] -= (li - lj) * (xv[i] - xv[j]);
                            }
                        }
                    }
                }
            }
            if let Some(b) = &mut ub {
                b[i] += u_in;
            }
            if live {
                if let Some(b) = &mut cb {
                    b[i] += lam[i] * flow / cv[i];
                }
                if let Some(b) = &mut db {
                    b[i] -= lam[i] * xv[i];
                }
                if let Some(b) = &mut rb {
                    b[i] += lam[i];
                }
            }
        });
        m.scratch = sc;
        res
    }

    // ---- pressure ------------------------------------------------------------------------

    fn load_pressure(&self, m: &mut Mem, op: &StepOp) {
        let StepOp::Project { free, p, .. } = op else { unreachable!() };
        let g = &self.l.grid;
        let len = g.len;
        let key = *p.min(&self.pressure_key(op));
        let (_, fresh) = self.solver(m, true, key);
        if !fresh {
            return;
        }
        let ih2 = 1.0 / (g.h * g.h);
        let mut aa = vec![0.0; len];
        let mut face = [vec![], vec![], vec![]];
        for d in 0..g.dims {
            face[d] = vec![0.0; len];
            let f = m.view(free[d], len);
            cells(g, |i, q| {
                match beside(g, i, q, d, false) {
                    Some(_) => face[d][i] = f[i] * ih2,
                    // At an open side the pressure is zero half a cell away.
                    None => aa[i] += 2.0 * f[i] * ih2,
                }
                if beside(g, i, q, d, true).is_none() {
                    aa[i] += 2.0 * f[i + g.stride[d]] * ih2;
                }
            });
        }
        let (s, _) = self.solver(m, true, key);
        s.matrix(g, |i| aa[i], |d, i| face[d][i]);
        s.find_floating(g);
    }
    fn pressure_key(&self, op: &StepOp) -> Buf {
        let StepOp::Project { guess, .. } = op else { unreachable!() };
        *guess
    }

    /// Visits each face as (position, cell below, cell above). Ordinary faces come through
    /// `f`; those on the edge of a world that doesn't wrap come through `edge`, with the one
    /// cell they touch and whether it is the upper end.
    fn faces(&self, d: usize, mut f: impl FnMut(usize, usize, usize), mut edge: impl FnMut(usize, usize, bool)) {
        let g = &self.l.grid;
        let (s, n) = (g.stride[d], g.n[d]);
        for r in &self.rows[&Range::Cells] {
            let c = [0, r.start / g.stride[1] % (g.n[1] + 2 * g.g[1]) - g.g[1], if g.dims == 3 { r.start / g.stride[2] - g.g[2] } else { 0 }];
            if d == 0 {
                if g.wrap[0] {
                    f(r.start, r.start + n - 1, r.start);
                } else {
                    edge(r.start, r.start, false);
                    edge(r.start + n, r.start + n - 1, true);
                }
                (r.start + 1..r.start + n).for_each(|i| f(i, i - 1, i));
                continue;
            }
            let row = r.start..r.start + r.n;
            if c[d] > 0 {
                row.clone().for_each(|i| f(i, i - s, i));
            } else if g.wrap[d] {
                row.clone().for_each(|i| f(i, i + (n - 1) * s, i));
            } else {
                row.clone().for_each(|i| edge(i, i, false));
            }
            if c[d] + 1 == n && !g.wrap[d] {
                row.for_each(|i| edge(i + s, i, true));
            }
        }
    }

    fn project(&self, m: &mut Mem, op: &StepOp) -> Result<(), String> {
        let StepOp::Project { v, out, p, guess, free, .. } = op else { unreachable!() };
        let g = &self.l.grid;
        let (len, h) = (g.len, g.h);
        self.load_pressure(m, op);
        let dt = m.p[self.l.dt];
        let mut b = vec![0.0; len];
        let mut moving = 0.0;
        for d in 0..g.dims {
            let (vv, ih) = (m.view(v[d], len), 1.0 / h);
            for r in &self.rows[&Range::Cells] {
                let (lo, hi) = (&vv[r.start..r.start + r.n], &vv[r.start + g.stride[d]..][..r.n]);
                for ((b, lo), hi) in b[r.start..r.start + r.n].iter_mut().zip(lo).zip(hi) {
                    *b -= (hi - lo) * ih;
                    moving += lo.abs() * ih;
                }
            }
        }
        let mut phi = vec![0.0; len];
        let old = m.view(*guess, len);
        cells(g, |i, _| phi[i] = old[i] * dt);
        let key = *p.min(guess);
        let (s, _) = self.solver(m, true, key);
        if s.imbalance(&b) > 1e-7 * moving {
            return Err("piles up".into());
        }
        s.solve(&|i| b[i], &mut phi, 1e-6)?;
        for d in 0..g.dims {
            let (vv, ov, fv) = (m.view(v[d], len), m.raw(out[d] as usize, len), m.view(free[d], len));
            let ov = std::cell::Cell::from_mut(ov).as_slice_of_cells();
            let ih = 1.0 / h;
            self.faces(d, |i, a, b| ov[i].set(vv[i] - fv[i] * (phi[b] - phi[a]) * ih), |i, c, up| ov[i].set(vv[i] - fv[i] * if up { -2.0 } else { 2.0 } * phi[c] * ih));
        }
        let pv = m.raw(*p as usize, len);
        cells(g, |i, _| pv[i] = if dt > 0.0 { phi[i] / dt } else { 0.0 });
        Ok(())
    }

    fn project_back(&self, m: &mut Mem, op: &StepOp) -> Result<(), String> {
        let StepOp::Project { v, out, p, guess, free, .. } = op else { unreachable!() };
        let g = &self.l.grid;
        let (len, h, nb) = (g.len, g.h, self.l.bufs.len());
        self.load_pressure(m, op);
        let dt = m.p[self.l.dt];
        let mut b = vec![0.0; len];
        if dt > 0.0 && !m.ptr[nb + *p as usize].is_null() {
            let pb = m.raw(nb + *p as usize, len);
            cells(g, |i, _| {
                b[i] += pb[i] / dt;
                pb[i] = 0.0;
            });
        }
        for d in 0..g.dims {
            let (ob, fv) = (m.raw(nb + out[d] as usize, len), m.view(free[d], len));
            let b = std::cell::Cell::from_mut(&mut b[..]).as_slice_of_cells();
            self.faces(
                d,
                |i, lo, hi| {
                    let q = ob[i] * fv[i] / h;
                    b[hi].set(b[hi].get() - q);
                    b[lo].set(b[lo].get() + q);
                },
                |i, c, up| b[c].set(b[c].get() + if up { 2.0 } else { -2.0 } * ob[i] * fv[i] / h),
            );
        }
        let key = *p.min(guess);
        let (s, _) = self.solver(m, true, key);
        let mut psi = std::mem::take(&mut s.last);
        s.solve(&|i| b[i], &mut psi, 1e-7)?;
        for d in 0..g.dims {
            let same = v[d] == out[d];
            let ob = std::cell::Cell::from_mut(m.raw(nb + out[d] as usize, len)).as_slice_of_cells();
            let vb = std::cell::Cell::from_mut(m.raw(nb + v[d] as usize, len)).as_slice_of_cells();
            let same_or_move = |i: usize, add: f64| {
                // Where the world wraps, the last face is read through its ghost.
                if same {
                    vb[i].set(vb[i].get() + add / h);
                } else {
                    vb[i].set(vb[i].get() + ob[i].get() + add / h);
                    ob[i].set(0.0);
                }
            };
            self.faces(d, |i, a, c| same_or_move(i, psi[c] - psi[a]), |i, c, up| same_or_move(i, if up { -psi[c] } else { psi[c] }));
        }
        self.solver(m, true, key).0.last = psi;
        Ok(())
    }
}

/// The operations that carry influence back through `ops`, last one first. Reverse kernels
/// are numbered like the forward ones; those that carry nothing have no stores.
pub fn reversed(ops: &[StepOp], back: &[Kernel], _n: usize) -> Vec<Undo> {
    ops.iter()
        .rev()
        .filter_map(|o| match o {
            StepOp::Kernel { k, range } => (!back[*k].stores.is_empty() || !back[*k].accums.is_empty()).then_some(Undo::Kernel { k: *k, range: *range }),
            o => Some(Undo::Op(o.clone())),
        })
        .collect()
}
