//! The kernel IR: what every backend compiles.
//!
//! A kernel is one loop over cells. Its body is a pure graph of arithmetic whose only
//! contact with memory is loading a buffer at a fixed neighbour offset, storing to one, and
//! adding to a running total. That is small enough to print as WebAssembly, LLVM IR or
//! machine code in a few hundred lines each, and regular enough to differentiate exactly:
//! `reverse` turns any kernel into the one that carries influence backwards through it.

use crate::maths;
use std::collections::HashMap;
use std::fmt::Write;

pub type Id = u32;
pub type Buf = u16;

/// Where a load looks, relative to the current cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum At {
    Off([i8; 3]),
    /// The k-th neighbour in an irregular space.
    Nbr(u8),
}

pub const HERE: At = At::Off([0, 0, 0]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Un {
    Neg,
    Abs,
    Sqrt,
    Floor,
    Exp,
    Log,
    Sin,
    Cos,
    Tan,
    Tanh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bi {
    Add,
    Sub,
    Mul,
    Div,
    Min,
    Max,
    Pow,
    /// 1 if a > b, else 0.
    Gt,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    Const(f64),
    /// A number that is the same for every cell: a parameter, a switch, the time, the step.
    Param(u16),
    Load(Buf, At),
    Un(Un, Id),
    Bin(Bi, Id, Id),
    /// b where a is non-zero, else c.
    Select(Id, Id, Id),
    /// Smooth value noise at (x, y, z): position nodes, detail and seed.
    Noise([Id; 5]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Set,
    Add,
}

#[derive(Clone, Debug)]
pub struct Store {
    pub buf: Buf,
    pub at: At,
    pub mode: Mode,
    pub node: Id,
}

/// `acc[slot] += node`, or the maximum if `max`.
#[derive(Clone, Debug)]
pub struct Accum {
    pub slot: u16,
    pub max: bool,
    pub node: Id,
}

#[derive(Clone, Debug, Default)]
pub struct Kernel {
    pub name: String,
    pub ops: Vec<Op>,
    pub stores: Vec<Store>,
    pub accums: Vec<Accum>,
}

/// Builds a kernel, folding constants and sharing repeated work as it goes.
#[derive(Default)]
pub struct Build {
    pub ops: Vec<Op>,
    memo: HashMap<Key, Id>,
    pub stores: Vec<Store>,
    pub accums: Vec<Accum>,
}

#[derive(PartialEq, Eq, Hash)]
enum Key {
    Const(u64),
    Param(u16),
    Load(Buf, At),
    Un(Un, Id),
    Bin(Bi, Id, Id),
    Select(Id, Id, Id),
    Noise([Id; 5]),
}

impl Build {
    pub fn put(&mut self, op: Op) -> Id {
        let key = match op {
            Op::Const(v) => Key::Const(v.to_bits()),
            Op::Param(p) => Key::Param(p),
            Op::Load(b, a) => Key::Load(b, a),
            Op::Un(o, a) => Key::Un(o, a),
            Op::Bin(o, a, b) => Key::Bin(o, a, b),
            Op::Select(a, b, c) => Key::Select(a, b, c),
            Op::Noise(a) => Key::Noise(a),
        };
        *self.memo.entry(key).or_insert_with(|| {
            self.ops.push(op);
            self.ops.len() as Id - 1
        })
    }
    pub fn value(&self, a: Id) -> Option<f64> {
        if let Op::Const(v) = self.ops[a as usize] {
            Some(v)
        } else {
            None
        }
    }
    pub fn num(&mut self, v: f64) -> Id {
        self.put(Op::Const(if v == 0.0 { 0.0 } else { v }))
    }
    pub fn param(&mut self, p: usize) -> Id {
        self.put(Op::Param(p as u16))
    }
    pub fn load(&mut self, b: Buf, at: At) -> Id {
        self.put(Op::Load(b, at))
    }
    pub fn un(&mut self, o: Un, a: Id) -> Id {
        if let Some(v) = self.value(a) {
            return self.num(eval_un(o, v));
        }
        if let (Un::Neg, Op::Un(Un::Neg, b)) = (o, self.ops[a as usize]) {
            return b;
        }
        self.put(Op::Un(o, a))
    }
    pub fn bin(&mut self, o: Bi, a: Id, b: Id) -> Id {
        let (x, y) = (self.value(a), self.value(b));
        if let (Some(x), Some(y)) = (x, y) {
            return self.num(eval_bin(o, x, y));
        }
        match (o, x, y) {
            (Bi::Add, Some(0.0), _) | (Bi::Mul, Some(1.0), _) => return b,
            (Bi::Add | Bi::Sub, _, Some(0.0)) | (Bi::Mul | Bi::Div | Bi::Pow, _, Some(1.0)) => return a,
            (Bi::Mul, Some(0.0), _) | (Bi::Mul, _, Some(0.0)) | (Bi::Div, Some(0.0), _) => return self.num(0.0),
            (Bi::Sub, Some(0.0), _) => return self.un(Un::Neg, b),
            (Bi::Mul, Some(v), _) if v == -1.0 => return self.un(Un::Neg, b),
            (Bi::Mul, _, Some(v)) if v == -1.0 => return self.un(Un::Neg, a),
            (Bi::Div, _, Some(v)) if v != 0.0 => {
                let r = self.num(1.0 / v);
                return self.bin(Bi::Mul, a, r);
            }
            (Bi::Sub, _, _) if a == b => return self.num(0.0),
            (Bi::Min | Bi::Max, _, _) if a == b => return a,
            (Bi::Pow, _, Some(p)) if p.fract() == 0.0 && p.abs() <= 8.0 => {
                let mut r = self.num(1.0);
                for _ in 0..p.abs() as i32 {
                    r = self.bin(Bi::Mul, r, a);
                }
                if p < 0.0 {
                    let one = self.num(1.0);
                    r = self.bin(Bi::Div, one, r);
                }
                return r;
            }
            (Bi::Pow, _, Some(0.5)) => return self.un(Un::Sqrt, a),
            _ => {}
        }
        // Order the arguments of symmetric operations so equal work is recognised.
        let (a, b) = if matches!(o, Bi::Add | Bi::Mul | Bi::Min | Bi::Max) && a > b { (b, a) } else { (a, b) };
        self.put(Op::Bin(o, a, b))
    }
    pub fn add(&mut self, a: Id, b: Id) -> Id {
        self.bin(Bi::Add, a, b)
    }
    pub fn sub(&mut self, a: Id, b: Id) -> Id {
        self.bin(Bi::Sub, a, b)
    }
    pub fn mul(&mut self, a: Id, b: Id) -> Id {
        self.bin(Bi::Mul, a, b)
    }
    pub fn div(&mut self, a: Id, b: Id) -> Id {
        self.bin(Bi::Div, a, b)
    }
    pub fn scale(&mut self, a: Id, v: f64) -> Id {
        let v = self.num(v);
        self.mul(a, v)
    }
    pub fn select(&mut self, c: Id, a: Id, b: Id) -> Id {
        if a == b {
            return a;
        }
        match self.value(c) {
            Some(0.0) => b,
            Some(_) => a,
            None => self.put(Op::Select(c, a, b)),
        }
    }
    pub fn store(&mut self, buf: Buf, at: At, mode: Mode, node: Id) {
        self.stores.push(Store { buf, at, mode, node });
    }
    pub fn accum(&mut self, slot: usize, max: bool, node: Id) {
        self.accums.push(Accum { slot: slot as u16, max, node });
    }
    /// Drops everything that no store or total depends on.
    pub fn finish(self, name: impl Into<String>) -> Kernel {
        let mut live = vec![false; self.ops.len()];
        for r in self.stores.iter().map(|s| s.node).chain(self.accums.iter().map(|a| a.node)) {
            live[r as usize] = true;
        }
        for i in (0..self.ops.len()).rev() {
            if live[i] {
                args(&self.ops[i], |a| live[a as usize] = true);
            }
        }
        let mut map = vec![0 as Id; self.ops.len()];
        let mut ops = vec![];
        for (i, op) in self.ops.iter().enumerate() {
            if live[i] {
                map[i] = ops.len() as Id;
                ops.push(remap(op, &map));
            }
        }
        let stores = self.stores.into_iter().map(|s| Store { node: map[s.node as usize], ..s }).collect();
        let accums = self.accums.into_iter().map(|s| Accum { node: map[s.node as usize], ..s }).collect();
        Kernel { name: name.into(), ops, stores, accums }
    }
}

pub fn args(op: &Op, mut f: impl FnMut(Id)) {
    match op {
        Op::Const(_) | Op::Param(_) | Op::Load(..) => {}
        Op::Un(_, a) => f(*a),
        Op::Bin(_, a, b) => {
            f(*a);
            f(*b);
        }
        Op::Select(a, b, c) => {
            f(*a);
            f(*b);
            f(*c);
        }
        Op::Noise(v) => v.iter().for_each(|a| f(*a)),
    }
}

fn remap(op: &Op, m: &[Id]) -> Op {
    let g = |a: &Id| m[*a as usize];
    match op {
        Op::Un(o, a) => Op::Un(*o, g(a)),
        Op::Bin(o, a, b) => Op::Bin(*o, g(a), g(b)),
        Op::Select(a, b, c) => Op::Select(g(a), g(b), g(c)),
        Op::Noise(v) => Op::Noise([g(&v[0]), g(&v[1]), g(&v[2]), g(&v[3]), g(&v[4])]),
        _ => *op,
    }
}

pub fn eval_un(o: Un, a: f64) -> f64 {
    match o {
        Un::Neg => -a,
        Un::Abs => a.abs(),
        Un::Sqrt => a.sqrt(),
        Un::Floor => a.floor(),
        Un::Exp => maths::exp(a),
        Un::Log => maths::log(a),
        Un::Sin => maths::sin(a),
        Un::Cos => maths::cos(a),
        Un::Tan => maths::tan(a),
        Un::Tanh => maths::tanh(a),
    }
}
pub fn eval_bin(o: Bi, a: f64, b: f64) -> f64 {
    match o {
        Bi::Add => a + b,
        Bi::Sub => a - b,
        Bi::Mul => a * b,
        Bi::Div => a / b,
        Bi::Min => if a < b { a } else { b },
        Bi::Max => if a > b { a } else { b },
        Bi::Pow => maths::pow(a, b),
        Bi::Gt => f64::from(a > b),
    }
}

/// Four octaves of smooth value noise, from 0 to 1.
pub fn noise(x: f64, y: f64, z: f64, detail: f64, seed: f64) -> f64 {
    let hash = |i: i32, j: i32, k: i32, o: i32| {
        let mut h = i.wrapping_mul(374761393).wrapping_add(j.wrapping_mul(668265263)).wrapping_add(k.wrapping_mul(1440662683)).wrapping_add(o.wrapping_mul(977)).wrapping_add((seed as i32).wrapping_mul(1274126177));
        h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
        ((h ^ ((h as u32) >> 16) as i32) as u32) as f64 / 4294967296.0
    };
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (mut v, mut a, mut f) = (0.0, 0.5, detail);
    for o in 0..4 {
        let (u, w, q) = (x * f, y * f, z * f);
        let (i, j, k) = (u.floor(), w.floor(), q.floor());
        let (fu, fw, fq) = (s(u - i), s(w - j), s(q - k));
        let (i, j, k) = (i as i32, j as i32, k as i32);
        let plane = |k: i32| (hash(i, j, k, o) * (1.0 - fu) + hash(i + 1, j, k, o) * fu) * (1.0 - fw) + (hash(i, j + 1, k, o) * (1.0 - fu) + hash(i + 1, j + 1, k, o) * fu) * fw;
        v += a * if fq == 0.0 { plane(k) } else { plane(k) * (1.0 - fq) + plane(k + 1) * fq };
        f *= 2.0;
        a /= 2.0;
    }
    v / 0.9375
}

/// How influence is wired through a kernel. `adj` maps a buffer to the one holding its
/// influence (None: nothing upstream cares), and `slot` maps a parameter to its running total.
pub struct Wiring<'a> {
    pub adj: &'a dyn Fn(Buf) -> Option<Buf>,
    pub slot: &'a dyn Fn(u16) -> Option<usize>,
}

/// Adds to `b` the derivative of the weighted `outputs` with respect to every leaf they
/// touch, returned as (leaf node, weight) pairs. This is reverse-mode differentiation.
pub fn gradient(b: &mut Build, outputs: &[(Id, Id)]) -> Vec<(Id, Id)> {
    let n = outputs.iter().map(|o| o.0 as usize + 1).max().unwrap_or(0);
    let mut bar: Vec<Option<Id>> = vec![None; n];
    fn push(b: &mut Build, bar: &mut [Option<Id>], i: Id, g: Id) {
        if b.value(g) == Some(0.0) {
            return;
        }
        let i = i as usize;
        bar[i] = Some(match bar[i] {
            Some(old) => b.add(old, g),
            None => g,
        });
    }
    for (node, seed) in outputs {
        push(b, &mut bar, *node, *seed);
    }
    let mut leaves = vec![];
    for i in (0..n).rev() {
        let Some(g) = bar[i] else { continue };
        let me = i as Id;
        match b.ops[i] {
            Op::Const(_) => {}
            Op::Param(_) | Op::Load(..) => leaves.push((me, g)),
            // Noise only appears in fixed scenery; its detail is not something to steer by slope.
            Op::Noise(_) => {}
            Op::Un(o, a) => {
                let d = match o {
                    Un::Neg => b.un(Un::Neg, g),
                    Un::Abs => {
                        let (z, neg) = (b.num(0.0), b.un(Un::Neg, g));
                        let c = b.bin(Bi::Gt, a, z);
                        b.select(c, g, neg)
                    }
                    Un::Sqrt => {
                        // Flat at zero rather than infinitely steep.
                        let two = b.scale(me, 2.0);
                        let tiny = b.num(1e-12);
                        let safe = b.bin(Bi::Max, two, tiny);
                        let (q, z) = (b.div(g, safe), b.num(0.0));
                        let c = b.bin(Bi::Gt, me, tiny);
                        b.select(c, q, z)
                    }
                    Un::Floor => continue,
                    Un::Exp => b.mul(g, me),
                    Un::Log => b.div(g, a),
                    Un::Sin => {
                        let c = b.un(Un::Cos, a);
                        b.mul(g, c)
                    }
                    Un::Cos => {
                        let s = b.un(Un::Sin, a);
                        let m = b.mul(g, s);
                        b.un(Un::Neg, m)
                    }
                    Un::Tan => {
                        let (sq, one) = (b.mul(me, me), b.num(1.0));
                        let d = b.add(one, sq);
                        b.mul(g, d)
                    }
                    Un::Tanh => {
                        let (sq, one) = (b.mul(me, me), b.num(1.0));
                        let d = b.sub(one, sq);
                        b.mul(g, d)
                    }
                };
                push(b, &mut bar, a, d);
            }
            Op::Bin(o, x, y) => match o {
                Bi::Add => {
                    push(b, &mut bar, x, g);
                    push(b, &mut bar, y, g);
                }
                Bi::Sub => {
                    push(b, &mut bar, x, g);
                    let m = b.un(Un::Neg, g);
                    push(b, &mut bar, y, m);
                }
                Bi::Mul => {
                    let (dx, dy) = (b.mul(g, y), b.mul(g, x));
                    push(b, &mut bar, x, dx);
                    push(b, &mut bar, y, dy);
                }
                Bi::Div => {
                    let dx = b.div(g, y);
                    push(b, &mut bar, x, dx);
                    let m = b.mul(dx, me);
                    let m = b.un(Un::Neg, m);
                    push(b, &mut bar, y, m);
                }
                Bi::Min | Bi::Max => {
                    let c = if o == Bi::Min { b.bin(Bi::Gt, y, x) } else { b.bin(Bi::Gt, x, y) };
                    let z = b.num(0.0);
                    let (dx, dy) = (b.select(c, g, z), b.select(c, z, g));
                    push(b, &mut bar, x, dx);
                    push(b, &mut bar, y, dy);
                }
                Bi::Pow => {
                    // d(x^y) = y x^(y-1) dx + x^y ln(x) dy
                    let one = b.num(1.0);
                    let e = b.sub(y, one);
                    let p = b.bin(Bi::Pow, x, e);
                    let p = b.mul(y, p);
                    let dx = b.mul(g, p);
                    push(b, &mut bar, x, dx);
                    if b.value(y).is_none() {
                        let l = b.un(Un::Log, x);
                        let l = b.mul(me, l);
                        let dy = b.mul(g, l);
                        push(b, &mut bar, y, dy);
                    }
                }
                Bi::Gt => {}
            },
            Op::Select(c, x, y) => {
                let z = b.num(0.0);
                let (dx, dy) = (b.select(c, g, z), b.select(c, z, g));
                push(b, &mut bar, x, dx);
                push(b, &mut bar, y, dy);
            }
        }
    }
    leaves
}

/// The kernel that carries influence backwards through `k`: it reads the influence on what
/// `k` stored, and adds to the influence on everything `k` loaded.
///
/// A kernel that writes over something (a buffer it also reads, or cells to the side of the
/// one it visits, which is how ghost cells are filled) replaces what was there, so the
/// influence it has consumed is cleared. Without that, what a side is held at counts twice.
pub fn reverse(k: &Kernel, w: &Wiring) -> Option<Kernel> {
    let mut b = Build::default();
    for op in &k.ops {
        // Rebuilding through `put` keeps ids identical, because the kernel is already folded.
        b.put(*op);
    }
    let mut outs = vec![];
    for s in &k.stores {
        if let Some(a) = (w.adj)(s.buf) {
            let seed = b.load(a, s.at);
            outs.push((s.node, seed));
        }
    }
    let in_place: Vec<(Buf, At)> = k.stores.iter().filter(|s| k.ops.iter().any(|o| matches!(o, Op::Load(b, _) if *b == s.buf)) || k.stores.iter().any(|t| t.buf == s.buf && !matches!(t.at, At::Off([0, 0, 0])))).filter_map(|s| (w.adj)(s.buf).map(|a| (a, s.at))).collect();
    for (a, at) in in_place {
        let z = b.num(0.0);
        b.store(a, at, Mode::Set, z);
    }
    let leaves = gradient(&mut b, &outs);
    let mut any = false;
    for (leaf, g) in leaves {
        match b.ops[leaf as usize] {
            Op::Load(buf, at) => {
                if let Some(a) = (w.adj)(buf) {
                    b.store(a, at, Mode::Add, g);
                    any = true;
                }
            }
            Op::Param(p) => {
                if let Some(s) = (w.slot)(p) {
                    b.accum(s, false, g);
                    any = true;
                }
            }
            _ => {}
        }
    }
    any.then(|| b.finish(format!("{}_back", k.name)))
}

impl Kernel {
    /// A readable listing, for `mesh emit ir`.
    pub fn show(&self, buf: &dyn Fn(Buf) -> String, par: &dyn Fn(u16) -> String) -> String {
        let at = |a: &At| match a {
            At::Off([0, 0, 0]) => String::new(),
            At::Off(o) => {
                let p: Vec<String> = o.iter().zip(["x", "y", "z"]).filter(|(v, _)| **v != 0).map(|(v, d)| format!("{d}{v:+}")).collect();
                format!("[{}]", p.join(","))
            }
            At::Nbr(k) => format!("[neighbour {k}]"),
        };
        let r = |i: &Id| match self.ops[*i as usize] {
            Op::Const(v) => format!("{v}"),
            Op::Param(p) => par(p),
            _ => format!("%{i}"),
        };
        let mut s = format!("kernel {} {{\n", self.name);
        for (i, op) in self.ops.iter().enumerate() {
            let rhs = match op {
                Op::Const(_) | Op::Param(_) => continue,
                Op::Load(b, a) => format!("{}{}", buf(*b), at(a)),
                Op::Un(o, a) => format!("{} {}", format!("{o:?}").to_lowercase(), r(a)),
                Op::Bin(o, a, b) => format!("{} {}, {}", format!("{o:?}").to_lowercase(), r(a), r(b)),
                Op::Select(a, b, c) => format!("select {}, {}, {}", r(a), r(b), r(c)),
                Op::Noise(v) => format!("noise {}", v.iter().map(r).collect::<Vec<_>>().join(", ")),
            };
            let _ = writeln!(s, "  %{i} = {rhs}");
        }
        for t in &self.stores {
            let _ = writeln!(s, "  {}{} {} {}", buf(t.buf), at(&t.at), if t.mode == Mode::Set { "=" } else { "+=" }, r(&t.node));
        }
        for a in &self.accums {
            let _ = writeln!(s, "  {}({}) {}", if a.max { "max" } else { "sum" }, a.slot, r(&a.node));
        }
        s + "}\n"
    }
}
