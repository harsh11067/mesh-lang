//! Kernels to machine code in memory, with Cranelift.
//!
//! Each kernel becomes one function that walks along a row, two cells at a time where
//! nothing is looked up through a neighbour table, then one at a time for what is left.

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::immediates::{Ieee64, Offset32};
use cranelift_codegen::ir::{types, AbiParam, Block, FuncRef, InstBuilder, MemFlags, Signature, Type, Value};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module};
use mesh_core::maths;
use mesh_core::grid::Grid;
use mesh_core::kir::*;
use mesh_core::{Backend, Code, KernelFn};
use std::collections::HashMap;
use std::sync::Arc;

pub struct Jit;

/// The module owns the memory the functions live in, so it has to outlive them.
struct Keep(Option<JITModule>);
unsafe impl Send for Keep {}
unsafe impl Sync for Keep {}
impl Drop for Keep {
    fn drop(&mut self) {
        if let Some(m) = self.0.take() {
            // Safe: the code is only reachable through the `Code` that holds this.
            unsafe { m.free_memory() };
        }
    }
}

extern "C" fn m_exp(a: f64) -> f64 { maths::exp(a) }
extern "C" fn m_log(a: f64) -> f64 { maths::log(a) }
extern "C" fn m_sin(a: f64) -> f64 { maths::sin(a) }
extern "C" fn m_cos(a: f64) -> f64 { maths::cos(a) }
extern "C" fn m_tan(a: f64) -> f64 { maths::tan(a) }
extern "C" fn m_tanh(a: f64) -> f64 { maths::tanh(a) }
extern "C" fn m_pow(a: f64, b: f64) -> f64 { maths::pow(a, b) }
extern "C" fn m_noise(x: f64, y: f64, z: f64, d: f64, s: f64) -> f64 { noise(x, y, z, d, s) }

const MATHS: &[(&str, usize)] = &[("exp", 1), ("log", 1), ("sin", 1), ("cos", 1), ("tan", 1), ("tanh", 1), ("pow", 2), ("noise", 5)];

fn maths(o: &Op) -> Option<&'static str> {
    Some(match o {
        Op::Un(Un::Exp, _) => "exp",
        Op::Un(Un::Log, _) => "log",
        Op::Un(Un::Sin, _) => "sin",
        Op::Un(Un::Cos, _) => "cos",
        Op::Un(Un::Tan, _) => "tan",
        Op::Un(Un::Tanh, _) => "tanh",
        Op::Bin(Bi::Pow, ..) => "pow",
        Op::Noise(_) => "noise",
        _ => return None,
    })
}

impl Backend for Jit {
    fn name(&self) -> &str {
        "Cranelift"
    }

    fn compile(&self, kernels: &[Kernel], grid: &Grid) -> Result<Code, String> {
        let (mut module, maths) = module()?;
        let mut ids = vec![];
        let mut ctx = module.make_context();
        let mut fctx = FunctionBuilderContext::new();
        for (i, k) in kernels.iter().enumerate() {
            let sig = signature(&module);
            let id = module.declare_function(&format!("k{i}"), Linkage::Local, &sig).map_err(|e| e.to_string())?;
            ctx.func.signature = sig;
            build(&mut module, &mut ctx.func, &mut fctx, k, grid, &maths);
            module.define_function(id, &mut ctx).map_err(|e| format!("{}: {e:?}", k.name))?;
            module.clear_context(&mut ctx);
            ids.push(id);
        }
        module.finalize_definitions().map_err(|e| e.to_string())?;
        // Safe: every function was built with exactly this signature.
        let fns = ids.iter().map(|id| unsafe { std::mem::transmute::<*const u8, KernelFn>(module.get_finalized_function(*id)) }).collect();
        Ok(Code::Machine { fns, keep: Arc::new(Keep(Some(module))) })
    }
}

fn module() -> Result<(JITModule, HashMap<&'static str, FuncId>), String> {
    let mut flags = settings::builder();
    flags.set("opt_level", "speed").map_err(|e| e.to_string())?;
    flags.set("is_pic", "false").map_err(|e| e.to_string())?;
    let isa = cranelift_native::builder()?.finish(settings::Flags::new(flags)).map_err(|e| e.to_string())?;
    let mut b = JITBuilder::with_isa(isa, cranelift_module::default_libcall_names());
    let table: [(&str, *const u8); 8] = [("exp", m_exp as *const u8), ("log", m_log as *const u8), ("sin", m_sin as *const u8), ("cos", m_cos as *const u8), ("tan", m_tan as *const u8), ("tanh", m_tanh as *const u8), ("pow", m_pow as *const u8), ("noise", m_noise as *const u8)];
    for (n, f) in table {
        b.symbol(format!("mesh_{n}"), f);
    }
    let mut m = JITModule::new(b);
    let mut maths = HashMap::new();
    for (n, args) in MATHS {
        let mut sig = m.make_signature();
        sig.params = vec![AbiParam::new(types::F64); *args];
        sig.returns = vec![AbiParam::new(types::F64)];
        maths.insert(*n, m.declare_function(&format!("mesh_{n}"), Linkage::Import, &sig).map_err(|e| e.to_string())?);
    }
    Ok((m, maths))
}

fn signature(m: &JITModule) -> Signature {
    let p = m.target_config().pointer_type();
    let mut s = m.make_signature();
    s.params = vec![AbiParam::new(p); 6];
    s
}

/// The Cranelift listing of the kernels, for `mesh emit clif`.
pub fn listing(kernels: &[Kernel], grid: &Grid) -> Result<String, String> {
    let (mut module, maths) = module()?;
    let mut fctx = FunctionBuilderContext::new();
    let mut out = String::new();
    for k in kernels {
        let mut ctx = module.make_context();
        ctx.func.signature = signature(&module);
        build(&mut module, &mut ctx.func, &mut fctx, k, grid, &maths);
        out += &format!("; {}\n{}\n", k.name, ctx.func.display());
    }
    Ok(out)
}

struct Gen<'a, 'b> {
    b: &'a mut FunctionBuilder<'b>,
    k: &'a Kernel,
    shift: Vec<i64>,
    bufs: HashMap<Buf, Value>,
    nbrs: HashMap<u8, Value>,
    /// Constants and parameters, the same for every cell.
    still: Vec<Option<Value>>,
    calls: HashMap<&'static str, FuncRef>,
}

fn off(o: &At, stride: &[usize; 3]) -> i64 {
    match o {
        At::Off(o) => (0..3).map(|d| o[d] as i64 * stride[d] as i64 * 8).sum(),
        At::Nbr(_) => 0,
    }
}

fn build(module: &mut JITModule, func: &mut cranelift_codegen::ir::Function, fctx: &mut FunctionBuilderContext, k: &Kernel, grid: &Grid, maths_ids: &HashMap<&'static str, FuncId>) {
    let mut b = FunctionBuilder::new(func, fctx);
    let entry = b.create_block();
    b.append_block_params_for_function_params(entry);
    b.switch_to_block(entry);
    let a: Vec<Value> = b.block_params(entry).to_vec();
    let (pbufs, pnbr, pp, pacc, start, n) = (a[0], a[1], a[2], a[3], a[4], a[5]);
    let ro = MemFlags::trusted().with_readonly();
    let mut calls = HashMap::new();
    for o in &k.ops {
        if let Some(f) = maths(o) {
            calls.entry(f).or_insert_with(|| module.declare_func_in_func(maths_ids[f], b.func));
        }
    }
    let mut bufs = HashMap::new();
    let mut nbrs = HashMap::new();
    let mut touch = |b: &mut FunctionBuilder, buf: Buf, at: &At| {
        bufs.entry(buf).or_insert_with(|| b.ins().load(types::I64, ro, pbufs, buf as i32 * 8));
        if let At::Nbr(j) = at {
            nbrs.entry(*j).or_insert_with(|| b.ins().load(types::I64, ro, pnbr, *j as i32 * 8));
        }
    };
    for o in &k.ops {
        if let Op::Load(buf, at) = o {
            touch(&mut b, *buf, at);
        }
    }
    for s in &k.stores {
        touch(&mut b, s.buf, &s.at);
    }
    let still = k
        .ops
        .iter()
        .map(|o| match o {
            Op::Const(v) => Some(b.ins().f64const(Ieee64::with_float(*v))),
            Op::Param(p) => Some(b.ins().load(types::F64, ro, pp, *p as i32 * 8)),
            _ => None,
        })
        .collect();
    let shift = k.ops.iter().map(|o| if let Op::Load(_, a) = o { off(a, &grid.stride) } else { 0 }).collect();
    let mut g = Gen { b: &mut b, k, shift, bufs, nbrs, still, calls };
    let irregular = !g.nbrs.is_empty();
    let first: Vec<Value> = k.accums.iter().map(|a| g.b.ins().load(types::F64, MemFlags::trusted(), pacc, a.slot as i32 * 8)).collect();
    let end = g.b.ins().iadd(start, n);
    let mut state = (start, first);
    if !irregular {
        let whole = g.b.ins().band_imm(n, -2);
        let stop = g.b.ins().iadd(start, whole);
        state = g.walk(types::F64X2, state, stop, grid);
    }
    let (_, acc) = g.walk(types::F64, state, end, grid);
    for (a, v) in k.accums.iter().zip(acc) {
        g.b.ins().store(MemFlags::trusted(), v, pacc, a.slot as i32 * 8);
    }
    b.ins().return_(&[]);
    b.seal_all_blocks();
    b.finalize();
}

impl Gen<'_, '_> {
    /// A loop from the current cell up to `stop`, one vector or one number at a time.
    fn walk(&mut self, ty: Type, from: (Value, Vec<Value>), stop: Value, grid: &Grid) -> (Value, Vec<Value>) {
        let wide = ty == types::F64X2;
        let head = self.b.create_block();
        let body = self.b.create_block();
        let exit = self.b.create_block();
        let still: Vec<Option<Value>> = self.still.iter().map(|s| s.map(|s| if wide { self.b.ins().splat(ty, s) } else { s })).collect();
        let with = |b: &mut FunctionBuilder, block: Block| -> (Value, Vec<Value>) {
            let i = b.append_block_param(block, types::I64);
            (i, from.1.iter().map(|_| b.append_block_param(block, types::F64)).collect())
        };
        let (i, acc) = with(self.b, head);
        let args = |i: Value, acc: &[Value]| std::iter::once(i).chain(acc.iter().copied()).map(|v| v.into()).collect::<Vec<_>>();
        self.b.ins().jump(head, &args(from.0, &from.1));
        self.b.switch_to_block(head);
        let more = self.b.ins().icmp(IntCC::UnsignedLessThan, i, stop);
        self.b.ins().brif(more, body, &[], exit, &[]);
        self.b.switch_to_block(body);
        let acc2 = self.cell(ty, i, &acc, &still, grid);
        let next = self.b.ins().iadd_imm(i, if wide { 2 } else { 1 });
        self.b.ins().jump(head, &args(next, &acc2));
        self.b.switch_to_block(exit);
        (i, acc)
    }

    fn cell(&mut self, ty: Type, i: Value, acc: &[Value], still: &[Option<Value>], grid: &Grid) -> Vec<Value> {
        let wide = ty == types::F64X2;
        let flags = MemFlags::new().with_notrap();
        let byte = self.b.ins().ishl_imm(i, 3);
        let mut v: Vec<Value> = Vec::with_capacity(self.k.ops.len());
        let mut at_nbr: HashMap<u8, Value> = HashMap::new();
        let mut spot = |s: &mut Self, buf: Buf, at: &At| -> Value {
            let base = s.bufs[&buf];
            match at {
                At::Off(_) => s.b.ins().iadd(base, byte),
                At::Nbr(j) => {
                    let o = *at_nbr.entry(*j).or_insert_with(|| {
                        let four = s.b.ins().ishl_imm(i, 2);
                        let p = s.b.ins().iadd(s.nbrs[j], four);
                        let q = s.b.ins().load(types::I32, flags, p, 0);
                        let q = s.b.ins().sextend(types::I64, q);
                        s.b.ins().ishl_imm(q, 3)
                    });
                    s.b.ins().iadd(base, o)
                }
            }
        };
        for (q, op) in self.k.ops.iter().enumerate() {
            let x = match op {
                Op::Const(_) | Op::Param(_) => still[q].unwrap(),
                Op::Load(buf, at) => {
                    let p = spot(self, *buf, at);
                    self.b.ins().load(ty, flags, p, Offset32::new(self.shift[q] as i32))
                }
                _ if maths(op).is_some() => {
                    let f = self.calls[maths(op).unwrap()];
                    let mut a = vec![];
                    args(op, |i| a.push(v[i as usize]));
                    if wide {
                        let mut out = vec![];
                        for lane in 0..2u8 {
                            let one: Vec<Value> = a.iter().map(|a| self.b.ins().extractlane(*a, lane)).collect();
                            let c = self.b.ins().call(f, &one);
                            out.push(self.b.inst_results(c)[0]);
                        }
                        let r = self.b.ins().splat(ty, out[0]);
                        self.b.ins().insertlane(r, out[1], 1)
                    } else {
                        let c = self.b.ins().call(f, &a);
                        self.b.inst_results(c)[0]
                    }
                }
                Op::Un(o, a) => {
                    let a = v[*a as usize];
                    match o {
                        Un::Neg => self.b.ins().fneg(a),
                        Un::Abs => self.b.ins().fabs(a),
                        Un::Sqrt => self.b.ins().sqrt(a),
                        _ => self.b.ins().floor(a),
                    }
                }
                Op::Bin(o, a, b) => {
                    let (a, b) = (v[*a as usize], v[*b as usize]);
                    match o {
                        Bi::Add => self.b.ins().fadd(a, b),
                        Bi::Sub => self.b.ins().fsub(a, b),
                        Bi::Mul => self.b.ins().fmul(a, b),
                        Bi::Div => self.b.ins().fdiv(a, b),
                        Bi::Min => self.pick(ty, FloatCC::LessThan, a, b, a, b),
                        Bi::Max => self.pick(ty, FloatCC::GreaterThan, a, b, a, b),
                        _ => {
                            let (one, z) = (self.b.ins().f64const(1.0), self.b.ins().f64const(0.0));
                            let (one, z) = if wide { (self.b.ins().splat(ty, one), self.b.ins().splat(ty, z)) } else { (one, z) };
                            self.pick(ty, FloatCC::GreaterThan, a, b, one, z)
                        }
                    }
                }
                Op::Select(c, a, b) => {
                    let z = self.b.ins().f64const(0.0);
                    let z = if wide { self.b.ins().splat(ty, z) } else { z };
                    self.pick(ty, FloatCC::NotEqual, v[*c as usize], z, v[*a as usize], v[*b as usize])
                }
                Op::Noise(_) => unreachable!(),
            };
            v.push(x);
        }
        for s in &self.k.stores {
            let p = spot(self, s.buf, &s.at);
            let o = Offset32::new(off(&s.at, &grid.stride) as i32);
            let mut x = v[s.node as usize];
            if s.mode == Mode::Add {
                let old = self.b.ins().load(ty, flags, p, o);
                x = self.b.ins().fadd(old, x);
            }
            self.b.ins().store(flags, x, p, o);
        }
        self.k
            .accums
            .iter()
            .zip(acc)
            .map(|(a, old)| {
                let x = v[a.node as usize];
                let lanes = if wide { vec![self.b.ins().extractlane(x, 0), self.b.ins().extractlane(x, 1)] } else { vec![x] };
                lanes.into_iter().fold(*old, |o, x| if a.max { self.pick(types::F64, FloatCC::GreaterThan, x, o, x, o) } else { self.b.ins().fadd(o, x) })
            })
            .collect()
    }

    fn pick(&mut self, ty: Type, c: FloatCC, l: Value, r: Value, yes: Value, no: Value) -> Value {
        let m = self.b.ins().fcmp(c, l, r);
        if ty == types::F64X2 {
            let m = self.b.ins().bitcast(ty, MemFlags::new().with_endianness(cranelift_codegen::ir::Endianness::Little), m);
            self.b.ins().bitselect(m, yes, no)
        } else {
            self.b.ins().select(m, yes, no)
        }
    }
}
