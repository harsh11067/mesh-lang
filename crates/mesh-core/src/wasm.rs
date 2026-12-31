//! Kernels to WebAssembly, written byte by byte.
//!
//! The module imports the memory and function table of the compiler itself (which is also
//! WebAssembly) and puts its functions into that table, so the compiler can call them like
//! any other function pointer. Regular grids run two cells at a time with SIMD.

use crate::grid::Grid;
use crate::kir::*;
use std::collections::BTreeMap;

const F64: u8 = 0x7c;
const I32: u8 = 0x7f;
const V128: u8 = 0x7b;

/// Functions the module asks for, with how many numbers each takes.
pub const IMPORTS: &[(&str, usize)] = &[("exp", 1), ("log", 1), ("sin", 1), ("cos", 1), ("tan", 1), ("tanh", 1), ("pow", 2), ("noise", 5)];

fn uleb(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        out.push(if v == 0 { b } else { b | 0x80 });
        if v == 0 {
            break;
        }
    }
}
fn sleb(mut v: i64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        let done = v == 0 && b & 0x40 == 0 || v == -1 && b & 0x40 != 0;
        out.push(if done { b } else { b | 0x80 });
        if done {
            break;
        }
    }
}
fn name(s: &str, out: &mut Vec<u8>) {
    uleb(s.len() as u64, out);
    out.extend(s.as_bytes());
}
fn section(id: u8, body: Vec<u8>, out: &mut Vec<u8>) {
    out.push(id);
    uleb(body.len() as u64, out);
    out.extend(body);
}
fn list(items: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = vec![];
    uleb(items.len() as u64, &mut out);
    out.extend(items.into_iter().flatten());
    out
}

fn call_of(o: &Op) -> Option<usize> {
    let n = match o {
        Op::Un(Un::Exp, _) => "exp",
        Op::Un(Un::Log, _) => "log",
        Op::Un(Un::Sin, _) => "sin",
        Op::Un(Un::Cos, _) => "cos",
        Op::Un(Un::Tan, _) => "tan",
        Op::Un(Un::Tanh, _) => "tanh",
        Op::Bin(Bi::Pow, ..) => "pow",
        Op::Noise(_) => "noise",
        _ => return None,
    };
    IMPORTS.iter().position(|i| i.0 == n)
}

/// The whole module. `shared` says whether the imported memory is shared between threads.
pub fn module(kernels: &[Kernel], grid: &Grid, shared: bool) -> Vec<u8> {
    let mut out = b"\0asm\x01\0\0\0".to_vec();
    // Types: 0 is a kernel; then one per number of arguments.
    let kinds = [1usize, 2, 5];
    let mut types = vec![vec![0x60, 6, I32, I32, I32, I32, I32, I32, 0]];
    for k in kinds {
        let mut t = vec![0x60, k as u8];
        t.extend(vec![F64; k]);
        t.extend([1, F64]);
        types.push(t);
    }
    section(1, list(types), &mut out);

    let mut imports: Vec<Vec<u8>> = vec![];
    let mut import = |n: &str, d: &[u8]| {
        let mut v = vec![];
        name("mesh", &mut v);
        name(n, &mut v);
        v.extend(d);
        imports.push(v);
    };
    // At least one page; a shared memory must also state a ceiling.
    import("memory", if shared { &[2, 3, 1, 0x80, 0x80, 0x04] } else { &[2, 0, 1] });
    import("table", &[1, 0x70, 0, 0]);
    import("base", &[3, I32, 0]);
    for (n, args) in IMPORTS {
        import(n, &[0, 1 + kinds.iter().position(|k| k == args).unwrap() as u8]);
    }
    section(2, list(imports), &mut out);
    section(3, list(kernels.iter().map(|_| vec![0]).collect()), &mut out);

    let first = IMPORTS.len();
    // One element segment, placed at the imported base, listing every kernel.
    let mut e = vec![1, 0, 0x23, 0, 0x0b];
    e.extend(list((0..kernels.len()).map(|i| {
        let mut v = vec![];
        uleb((first + i) as u64, &mut v);
        v
    }).collect()));
    section(9, e, &mut out);
    section(
        10,
        list(kernels
            .iter()
            .map(|k| {
                let body = Gen::new(k, grid).body();
                let mut v = vec![];
                uleb(body.len() as u64, &mut v);
                v.extend(body);
                v
            })
            .collect()),
        &mut out,
    );
    // Names, so profilers and debuggers can say which rule is running.
    let mut n = vec![];
    name("name", &mut n);
    let names = list(kernels.iter().enumerate().map(|(i, k)| {
        let mut v = vec![];
        uleb((first + i) as u64, &mut v);
        name(if k.name.is_empty() { "nothing" } else { &k.name }, &mut v);
        v
    }).collect());
    n.push(1);
    uleb(names.len() as u64, &mut n);
    n.extend(names);
    section(0, n, &mut out);
    out
}

struct Gen<'a> {
    k: &'a Kernel,
    stride: [i64; 3],
    code: Vec<u8>,
    locals: Vec<u8>,
    /// Address of each buffer, moved back to the furthest cell looked at behind this one,
    /// because offsets in instructions can't be negative.
    base: BTreeMap<Buf, (u32, i64)>,
    nbr: BTreeMap<u8, u32>,
}

// Parameters: bufs, nbr, p, acc, start, n
const BUFS: u32 = 0;
const NBR: u32 = 1;
const P: u32 = 2;
const ACC: u32 = 3;
const START: u32 = 4;
const N: u32 = 5;

impl<'a> Gen<'a> {
    fn new(k: &'a Kernel, g: &Grid) -> Gen<'a> {
        Gen { k, stride: g.stride.map(|s| s as i64), code: vec![], locals: vec![], base: BTreeMap::new(), nbr: BTreeMap::new() }
    }
    fn local(&mut self, t: u8) -> u32 {
        self.locals.push(t);
        6 + self.locals.len() as u32 - 1
    }
    fn get(&mut self, l: u32) {
        self.code.push(0x20);
        uleb(l as u64, &mut self.code);
    }
    fn set(&mut self, l: u32) {
        self.code.push(0x21);
        uleb(l as u64, &mut self.code);
    }
    fn i32(&mut self, v: i64) {
        self.code.push(0x41);
        sleb(v, &mut self.code);
    }
    fn f64(&mut self, v: f64) {
        self.code.push(0x44);
        self.code.extend(v.to_le_bytes());
    }
    fn simd(&mut self, o: u32) {
        self.code.push(0xfd);
        uleb(o as u64, &mut self.code);
    }
    /// A load or store of one number (or two), at an offset known in advance.
    fn mem(&mut self, wide: bool, store: bool, at: u64) {
        match (wide, store) {
            (false, false) => self.code.push(0x2b),
            (false, true) => self.code.push(0x39),
            (true, false) => self.simd(0),
            (true, true) => self.simd(11),
        }
        self.code.push(3);
        uleb(at, &mut self.code);
    }
    fn shift(&self, a: &At) -> i64 {
        match a {
            At::Off(o) => (0..3).map(|d| o[d] as i64 * self.stride[d]).sum::<i64>() * 8,
            At::Nbr(_) => 0,
        }
    }

    fn body(mut self) -> Vec<u8> {
        let k = self.k;
        let looks: Vec<(Buf, At)> = k.ops.iter().filter_map(|o| if let Op::Load(b, a) = o { Some((*b, *a)) } else { None }).chain(k.stores.iter().map(|s| (s.buf, s.at))).collect();
        for (b, a) in &looks {
            let s = self.shift(a);
            let e = self.base.entry(*b).or_insert((0, 0));
            e.1 = e.1.min(s);
            if let At::Nbr(j) = a {
                self.nbr.insert(*j, 0);
            }
        }
        for b in self.base.keys().copied().collect::<Vec<_>>() {
            let l = self.local(I32);
            let low = self.base[&b].1;
            self.get(BUFS);
            self.code.extend([0x28, 2]);
            uleb(b as u64 * 4, &mut self.code);
            if low != 0 {
                self.i32(low);
                self.code.push(0x6a);
            }
            self.set(l);
            self.base.insert(b, (l, low));
        }
        for j in self.nbr.keys().copied().collect::<Vec<_>>() {
            let l = self.local(I32);
            self.get(NBR);
            self.code.extend([0x28, 2]);
            uleb(j as u64 * 4, &mut self.code);
            self.set(l);
            self.nbr.insert(j, l);
        }
        let accs: Vec<u32> = k.accums.iter().map(|a| {
            let l = self.local(F64);
            self.get(ACC);
            self.mem(false, false, a.slot as u64 * 8);
            self.set(l);
            l
        }).collect();
        // Parameters are the same for every cell, so they are read once.
        let still: Vec<Option<u32>> = k.ops.iter().map(|o| if let Op::Param(p) = o {
            let l = self.local(F64);
            self.get(P);
            self.mem(false, false, *p as u64 * 8);
            self.set(l);
            Some(l)
        } else { None }).collect();
        let (i, end) = (self.local(I32), self.local(I32));
        self.get(START);
        self.set(i);
        if self.nbr.is_empty() {
            // end = start + (n & -2)
            self.get(START);
            self.get(N);
            self.i32(-2);
            self.code.extend([0x71, 0x6a]);
            self.set(end);
            self.walk(true, i, end, &still, &accs);
        }
        self.get(START);
        self.get(N);
        self.code.push(0x6a);
        self.set(end);
        self.walk(false, i, end, &still, &accs);
        for (a, l) in k.accums.iter().zip(&accs) {
            self.get(ACC);
            self.get(*l);
            self.mem(false, true, a.slot as u64 * 8);
        }
        self.code.push(0x0b);
        // Locals are declared in runs of the same type.
        let mut runs: Vec<(u32, u8)> = vec![];
        for t in &self.locals {
            match runs.last_mut() {
                Some(r) if r.1 == *t => r.0 += 1,
                _ => runs.push((1, *t)),
            }
        }
        let mut out = list(runs.into_iter().map(|(n, t)| {
            let mut v = vec![];
            uleb(n as u64, &mut v);
            v.push(t);
            v
        }).collect());
        out.extend(self.code);
        out
    }

    /// while i < end { cell; i += 1 or 2 }
    fn walk(&mut self, wide: bool, i: u32, end: u32, still: &[Option<u32>], accs: &[u32]) {
        // Values that are the same everywhere are spread over both lanes before the loop.
        let k = self.k;
        let ready: Vec<Option<u32>> = k.ops.iter().zip(still).map(|(o, s)| match (o, s) {
            (Op::Const(_), _) | (_, Some(_)) if wide => {
                let l = self.local(V128);
                if let (Op::Const(v), _) = (o, s) { self.f64(*v) } else { self.get(s.unwrap()) }
                self.simd(20);
                self.set(l);
                Some(l)
            }
            _ => *s,
        }).collect();
        self.code.extend([0x02, 0x40, 0x03, 0x40]); // block, loop
        self.get(i);
        self.get(end);
        self.code.extend([0x4f, 0x0d, 1]); // i >= end: leave
        self.cell(wide, i, &ready, accs);
        self.get(i);
        self.i32(if wide { 2 } else { 1 });
        self.code.push(0x6a);
        self.set(i);
        self.code.extend([0x0c, 0, 0x0b, 0x0b]);
    }

    fn cell(&mut self, wide: bool, i: u32, ready: &[Option<u32>], accs: &[u32]) {
        let k = self.k;
        let ty = if wide { V128 } else { F64 };
        let byte = self.local(I32);
        self.get(i);
        self.i32(3);
        self.code.push(0x74);
        self.set(byte);
        let mut there: BTreeMap<u8, u32> = BTreeMap::new();
        for (j, l) in self.nbr.clone() {
            // The neighbour's position, as a byte offset.
            let q = self.local(I32);
            self.get(l);
            self.get(i);
            self.i32(2);
            self.code.extend([0x74, 0x6a, 0x28, 2, 0]);
            self.i32(3);
            self.code.push(0x74);
            self.set(q);
            there.insert(j, q);
        }
        let mut v: Vec<u32> = Vec::with_capacity(k.ops.len());
        for (q, op) in k.ops.iter().enumerate() {
            if let Some(l) = ready[q] {
                v.push(l);
                continue;
            }
            match op {
                Op::Const(c) => self.f64(*c),
                Op::Param(_) => unreachable!(),
                Op::Load(b, a) => {
                    let o = self.address(*b, a, byte, &there);
                    self.mem(wide, false, o);
                }
                _ if call_of(op).is_some() => {
                    let f = call_of(op).unwrap();
                    let mut a = vec![];
                    args(op, |i| a.push(v[i as usize]));
                    for lane in 0..if wide { 2u8 } else { 1 } {
                        for x in &a {
                            self.get(*x);
                            if wide {
                                self.simd(33);
                                self.code.push(lane);
                            }
                        }
                        self.code.push(0x10);
                        uleb(f as u64, &mut self.code);
                        if wide {
                            if lane == 0 {
                                self.simd(20);
                            } else {
                                self.simd(34);
                                self.code.push(1);
                            }
                        }
                    }
                }
                Op::Un(o, a) => {
                    self.get(v[*a as usize]);
                    match (o, wide) {
                        (Un::Neg, false) => self.code.push(0x9a),
                        (Un::Abs, false) => self.code.push(0x99),
                        (Un::Sqrt, false) => self.code.push(0x9f),
                        (_, false) => self.code.push(0x9c),
                        (Un::Neg, _) => self.simd(237),
                        (Un::Abs, _) => self.simd(236),
                        (Un::Sqrt, _) => self.simd(239),
                        _ => self.simd(117),
                    }
                }
                Op::Bin(o, a, b) => {
                    let (a, b) = (v[*a as usize], v[*b as usize]);
                    match (o, wide) {
                        (Bi::Min | Bi::Max, true) => {
                            self.get(b);
                            self.get(a);
                            self.simd(if *o == Bi::Min { 246 } else { 247 });
                        }
                        (Bi::Min | Bi::Max, false) => {
                            self.get(a);
                            self.get(b);
                            self.get(a);
                            self.get(b);
                            self.code.extend([if *o == Bi::Min { 0x63 } else { 0x64 }, 0x1b]);
                        }
                        (Bi::Gt, true) => {
                            // All ones where true; keep only the bits of 1.0.
                            self.get(a);
                            self.get(b);
                            self.simd(74);
                            self.f64(1.0);
                            self.simd(20);
                            self.simd(78);
                        }
                        (Bi::Gt, false) => {
                            self.get(a);
                            self.get(b);
                            self.code.extend([0x64, 0xb8]); // to a number
                        }
                        _ => {
                            self.get(a);
                            self.get(b);
                            let n = match o {
                                Bi::Add => 0,
                                Bi::Sub => 1,
                                Bi::Mul => 2,
                                _ => 3,
                            };
                            if wide {
                                self.simd(240 + n);
                            } else {
                                self.code.push(0xa0 + n as u8);
                            }
                        }
                    }
                }
                Op::Select(c, a, b) => {
                    self.get(v[*a as usize]);
                    self.get(v[*b as usize]);
                    self.get(v[*c as usize]);
                    self.f64(0.0);
                    if wide {
                        self.simd(20);
                        self.simd(72);
                        self.simd(82);
                    } else {
                        self.code.extend([0x62, 0x1b]);
                    }
                }
                Op::Noise(_) => unreachable!(),
            }
            let l = self.local(ty);
            self.set(l);
            v.push(l);
        }
        for s in &k.stores {
            let o = self.address(s.buf, &s.at, byte, &there);
            if s.mode == Mode::Add {
                self.address(s.buf, &s.at, byte, &there);
                self.mem(wide, false, o);
                self.get(v[s.node as usize]);
                if wide {
                    self.simd(240);
                } else {
                    self.code.push(0xa0);
                }
            } else {
                self.get(v[s.node as usize]);
            }
            self.mem(wide, true, o);
        }
        for (a, l) in k.accums.iter().zip(accs) {
            for lane in 0..if wide { 2u8 } else { 1 } {
                let x = |g: &mut Self| {
                    g.get(v[a.node as usize]);
                    if wide {
                        g.simd(33);
                        g.code.push(lane);
                    }
                };
                if a.max {
                    x(self);
                    self.get(*l);
                    x(self);
                    self.get(*l);
                    self.code.extend([0x64, 0x1b]);
                } else {
                    self.get(*l);
                    x(self);
                    self.code.push(0xa0);
                }
                self.set(*l);
            }
        }
    }

    /// Leaves an address on the stack, and returns what is left to add in the instruction.
    fn address(&mut self, b: Buf, a: &At, byte: u32, there: &BTreeMap<u8, u32>) -> u64 {
        let (l, low) = self.base[&b];
        self.get(l);
        self.get(if let At::Nbr(j) = a { there[j] } else { byte });
        self.code.push(0x6a);
        (self.shift(a) - low) as u64
    }
}
