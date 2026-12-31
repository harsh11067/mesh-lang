//! The compiler for browsers. It compiles a world to WebAssembly, hands the bytes to the
//! page to be instantiated against this module's own memory and function table, and from
//! then on calls the result like any other function.
//!
//! Text goes in as (pointer, length). Answers come out through `mesh_out` and `mesh_len`.

#![allow(clippy::missing_safety_doc)]

use mesh_core::maths;
use mesh_core::ask::{Answer, Asker};
use mesh_core::ast::Question;
use mesh_core::grid::Grid;
use mesh_core::kir::Kernel;
use mesh_core::model::{Opts, Placed};
use mesh_core::*;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::sync::Arc;

#[link(wasm_import_module = "env")]
extern "C" {
    /// Instantiates a module and returns where in the table its functions begin, or -1.
    fn mesh_link(bytes: *const u8, len: usize, count: usize) -> i32;
    fn mesh_progress(note: *const u8, len: usize, done: f64);
    fn mesh_panic(msg: *const u8, len: usize);
}

macro_rules! maths {
    ($($name:ident($($a:ident),*) = $e:expr;)*) => { $(#[no_mangle] pub extern "C" fn $name($($a: f64),*) -> f64 { $e })* };
}
maths! {
    m_exp(a) = maths::exp(a);
    m_log(a) = maths::log(a);
    m_sin(a) = maths::sin(a);
    m_cos(a) = maths::cos(a);
    m_tan(a) = maths::tan(a);
    m_tanh(a) = maths::tanh(a);
    m_pow(a, b) = maths::pow(a, b);
    m_noise(x, y, z, d, s) = kir::noise(x, y, z, d, s);
}

struct Web;
impl Backend for Web {
    fn name(&self) -> &str {
        "WebAssembly"
    }
    fn compile(&self, kernels: &[Kernel], grid: &Grid) -> Result<Code, String> {
        let bytes = wasm::module(kernels, grid, false);
        let base = unsafe { mesh_link(bytes.as_ptr(), bytes.len(), kernels.len()) };
        if base < 0 {
            return Err("The browser refused the compiled world.".into());
        }
        // Safe: on this platform a function pointer is an index into the table, and the
        // functions just placed there have this signature.
        let fns = (0..kernels.len()).map(|i| unsafe { std::mem::transmute::<usize, KernelFn>(base as usize + i) }).collect();
        Ok(Code::Machine { fns, keep: Arc::new(()) })
    }
}

#[derive(Default)]
struct State {
    m: Option<Arc<Model>>,
    p: Vec<f64>,
    run: Option<Run>,
    place: Option<Arc<Placed>>,
    out: Vec<u8>,
    trail: Vec<f32>,
    /// The latest question, its answer and what that cost, until someone tries to break it.
    asked: Option<(Question, Answer, (usize, u64))>,
}

thread_local!(static S: RefCell<State> = RefCell::new(State::default()));

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    S.with(|s| f(&mut s.borrow_mut()))
}
fn say(v: Value) {
    with(|s| s.out = v.to_string().into_bytes());
}
unsafe fn text<'a>(p: *const u8, n: usize) -> &'a str {
    std::str::from_utf8(std::slice::from_raw_parts(p, n)).unwrap_or("")
}
fn bytes<T: Copy>(v: &[T]) -> Vec<u8> {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }.to_vec()
}
fn trouble(d: &Diag) -> Value {
    json!({"ok": false, "problems": [ide::diagnostic(d, "error")]})
}

#[no_mangle]
pub extern "C" fn mesh_init() {
    std::panic::set_hook(Box::new(|p| {
        let s = p.to_string();
        unsafe { mesh_panic(s.as_ptr(), s.len()) }
    }));
}
#[no_mangle]
pub extern "C" fn mesh_alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}
#[no_mangle]
pub unsafe extern "C" fn mesh_free(p: *mut u8, n: usize) {
    drop(Vec::from_raw_parts(p, 0, n.max(1)));
}
#[no_mangle]
pub extern "C" fn mesh_out() -> *const u8 {
    with(|s| s.out.as_ptr())
}
#[no_mangle]
pub extern "C" fn mesh_len() -> usize {
    with(|s| s.out.len())
}

// ---- for the editor ---------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn mesh_words() {
    say(json!({"words": ide::words(), "version": VERSION, "help": ide::HELP.iter().map(|h| json!({"name": h.0, "about": h.1, "example": h.2})).collect::<Vec<_>>(),
        "functions": check::FUNCTIONS.iter().map(|f| f.3).collect::<Vec<_>>(), "library": STDLIB.iter().map(|l| json!({"name": l.0, "text": l.1})).collect::<Vec<_>>()}));
}
#[no_mangle]
pub unsafe extern "C" fn mesh_lint(p: *const u8, n: usize) {
    let (problems, c) = ide::problems("world.mesh", text(p, n), &|_| None);
    say(json!({"problems": problems, "symbols": c.as_ref().map(ide::symbols)}));
}
#[no_mangle]
pub unsafe extern "C" fn mesh_hover(p: *const u8, n: usize, at: u32) {
    let t = text(p, n);
    let c = parser::parse("world.mesh", t, &|_| None).and_then(check::check).ok();
    say(ide::hover(c.as_ref(), t, at).map_or(Value::Null, |(s, a, b)| json!({"from": s.start, "to": s.end, "title": a, "about": b})));
}
#[no_mangle]
pub unsafe extern "C" fn mesh_complete(p: *const u8, n: usize, at: usize) {
    let v = ide::complete("world.mesh", text(p, n), at, &|_| None);
    say(v.into_iter().map(|c| json!({"label": c.0, "kind": c.1, "detail": c.2})).collect());
}

// ---- a world ----------------------------------------------------------------------------

fn describe(m: &Model, p: &[f64]) -> Value {
    let (c, g) = (&m.c, &m.l.grid);
    let q = &c.prog;
    let unit = |u: &units::Unit| json!({"label": u.label, "factor": u.factor, "offset": u.offset});
    let none = units::Unit::none();
    let own = |f: &ast::Expr| if let ast::EK::Name(n, 0) = &f.k { q.fields.iter().position(|x| &x.name == n) } else { None };
    json!({
        "ok": true, "name": q.name, "dims": g.dims, "n": g.n, "h": g.h, "size": g.size, "wrap": g.wrap, "count": g.count(),
        "problems": c.warnings.iter().map(|w| ide::diagnostic(w, "warning")).collect::<Vec<_>>(),
        "cells": g.cells.as_ref().map(|c| c.polygons.clone()),
        "fields": q.fields.iter().map(|f| json!({"name": f.name, "unit": f.unit.as_ref().map(unit), "vector": f.kind != ast::FieldKind::Scalar})).collect::<Vec<_>>(),
        "params": q.params.iter().map(|x| json!({"name": x.name, "unit": unit(x.unit.as_ref().unwrap_or(&none)), "value": x.value, "lo": x.lo, "hi": x.hi, "sigma": x.sigma, "file": x.span.file, "from": x.span.start, "to": x.span.end})).collect::<Vec<_>>(),
        "watches": q.watches.iter().enumerate().map(|(i, w)| json!({"name": w.name, "unit": unit(&c.watch_units[i]), "tally": w.tally, "from": w.span.start, "to": w.span.end})).collect::<Vec<_>>(),
        "shows": m.l.shows.iter().enumerate().map(|(i, s)| { let f = own(&q.shows[i].e); json!({"text": s.text, "palette": s.palette, "field": f, "vector": s.vector.is_some(), "unit": f.and_then(|f| q.fields[f].unit.as_ref()).map(unit)}) }).collect::<Vec<_>>(),
        "data": q.data.iter().map(|d| json!({"watch": d.watch, "points": d.points})).collect::<Vec<_>>(),
        "scenarios": q.scenarios.iter().map(|s| s.name.clone()).collect::<Vec<_>>(),
        "questions": q.questions.iter().map(|x| json!({"text": x.text, "line": q.line(x.span), "from": x.span.start, "to": x.span.end})).collect::<Vec<_>>(),
        "duration": q.run.duration, "steady": q.run.steady, "time": unit(q.run.unit.as_ref().unwrap_or(&none)),
        "kernels": m.l.kernels.iter().filter(|k| !k.ops.is_empty()).count(),
        "open": q.opens.iter().map(|o| [o.0.dim, o.0.hi as u8]).collect::<Vec<_>>(),
        "model": q.model.as_ref().map(|m| &m.0),
        "base": q.fills.iter().rfind(|f| f.within.is_none()).map(|f| &f.material),
        "regions": ide::regions(c, p),
        "values": &p[..q.params.len()],
    })
}

#[no_mangle]
pub unsafe extern "C" fn mesh_open(p: *const u8, n: usize) -> i32 {
    let t = text(p, n);
    with(|s| {
        s.run = None;
        s.m = None;
        s.place = None;
        s.trail = vec![];
    });
    let c = match parser::parse("world.mesh", t, &|_| None).and_then(check::check) {
        Ok(c) => c,
        Err((d, _)) => {
            say(trouble(&d));
            return 0;
        }
    };
    match Model::new(c, Arc::new(Web)) {
        Err(d) => {
            say(trouble(&d));
            0
        }
        Ok(m) => {
            let p = m.params();
            let mut v = describe(&m, &p);
            v["walls"] = json!(m.walls(&p).iter().enumerate().filter(|w| *w.1).map(|w| w.0).collect::<Vec<_>>());
            say(v);
            with(|s| {
                s.p = p;
                s.m = Some(m);
            });
            1
        }
    }
}

/// Sets every parameter, in SI units, and returns the regions as they are then.
#[no_mangle]
pub unsafe extern "C" fn mesh_set(v: *const f64, n: usize) {
    let v = std::slice::from_raw_parts(v, n);
    let out = with(|s| {
        let m = s.m.clone()?;
        let k = m.c.prog.params.len().min(n);
        s.p[..k].copy_from_slice(&v[..k]);
        Some(json!({"regions": ide::regions(&m.c, &s.p), "walls": m.walls(&s.p).iter().enumerate().filter(|w| *w.1).map(|w| w.0).collect::<Vec<_>>()}))
    });
    say(json!(out));
}
#[no_mangle]
pub unsafe extern "C" fn mesh_scenario(p: *const u8, n: usize) {
    let name = text(p, n);
    let (m, p) = with(|s| (s.m.clone().unwrap(), s.p.clone()));
    let k = m.c.prog.params.len();
    say(json!(Asker::new(m, p, &|_, _| false).scenario(name)[..k]));
}

/// Chosen cells start with a value: `{"field": .., "to": .., "cells": [..]}`, or nothing.
#[no_mangle]
pub unsafe extern "C" fn mesh_place(p: *const u8, n: usize) {
    let v: Value = serde_json::from_str(text(p, n)).unwrap_or(Value::Null);
    with(|s| {
        let m = s.m.clone().unwrap();
        s.place = v["field"].as_str().and_then(|f| {
            let i = m.c.prog.fields.iter().position(|x| x.name == f)?;
            let slot = m.l.slots.iter().position(|x| x.field == i && !x.velocity)?;
            let n = m.l.grid.count();
            let mut share = vec![0.0; n];
            v["cells"].as_array()?.iter().filter_map(|c| c.as_u64()).filter(|c| (*c as usize) < n).for_each(|c| share[c as usize] = 1.0);
            Some(Arc::new(Placed { slot, share, value: vec![v["to"].as_f64()?; n] }))
        });
    });
}

#[no_mangle]
pub extern "C" fn mesh_start() -> i32 {
    let (m, p, place) = with(|s| (s.m.clone().unwrap(), s.p.clone(), s.place.clone()));
    match Run::new(&m, &p, Opts { place, ..Default::default() }) {
        Ok(r) => {
            with(|s| s.run = Some(r));
            1
        }
        Err(d) => {
            say(trouble(&d));
            0
        }
    }
}
/// Goes on to the next moment worth showing. 1: more to come; 0: finished; -1: it went wrong.
#[no_mangle]
pub extern "C" fn mesh_advance() -> i32 {
    let mut r = with(|s| s.run.take()).unwrap();
    let go = r.advance();
    let info = json!({"t": r.t, "end": r.end, "steps": r.steps(), "steady": r.steady, "implicit": r.method.implicit, "precise": r.method.precise});
    with(|s| s.run = Some(r));
    match go {
        Ok(more) => {
            say(info);
            more as i32
        }
        Err(d) => {
            say(trouble(&d));
            -1
        }
    }
}
/// What is shown, as one f32 per cell.
#[no_mangle]
pub extern "C" fn mesh_frame(show: usize) -> i32 {
    let mut r = with(|s| s.run.take()).unwrap();
    let f = r.frame(show);
    with(|s| s.run = Some(r));
    match f {
        Ok(f) => {
            with(|s| s.out = bytes(&f));
            1
        }
        Err(d) => {
            say(trouble(&d));
            0
        }
    }
}
/// A vector field at cell centres: all of x, then all of y, then all of z.
#[no_mangle]
pub extern "C" fn mesh_vector(field: usize) {
    with(|s| {
        let v = s.run.as_ref().unwrap().vector(field);
        s.out = bytes(&v.concat());
    });
}
/// The latest reading of every watch, in SI units.
#[no_mangle]
pub extern "C" fn mesh_readings() {
    with(|s| {
        let r = s.run.as_ref().unwrap();
        let v: Vec<f64> = (0..s.m.as_ref().unwrap().c.prog.watches.len()).map(|w| *r.series(w).last().unwrap()).collect();
        s.out = bytes(&v);
    });
}
#[no_mangle]
pub unsafe extern "C" fn mesh_palette(p: *const u8, n: usize) {
    let t = palette::table(text(p, n));
    with(|s| s.out = t);
}

fn tell(note: &str, done: f64) -> bool {
    unsafe { mesh_progress(note.as_ptr(), note.len(), done) };
    false
}

/// Tries to break the latest answer. The world has to be set as it was then.
#[no_mangle]
pub extern "C" fn mesh_challenge(all: i32) {
    let Some((q, mut a, cost)) = with(|s| s.asked.clone()) else { return say(Value::Null) };
    let k = with(|s| Asker::new(s.m.clone().unwrap(), s.p.clone(), &tell));
    k.resume(cost);
    if let Err(d) = k.challenge(&q, &mut a, if all != 0 { challenge::ALL } else { challenge::USUAL }) {
        return say(json!({"error": ide::diagnostic(&d, "error")}));
    }
    let mut v = a.json();
    v["plain"] = json!(a.text(88));
    say(v);
}

/// Answers questions about the world as it is set now.
#[no_mangle]
pub unsafe extern "C" fn mesh_ask(p: *const u8, n: usize) {
    let t = text(p, n);
    let (m, p) = with(|s| (s.m.clone().unwrap(), s.p.clone()));
    let bad = |d: &Diag| say(json!({"error": ide::diagnostic(d, "error")}));
    let mut q = match parser::parse_questions(&m.c.prog, t) {
        Ok(q) if !q.is_empty() => q,
        Ok(_) => return bad(&Diag::plain("That is not a question.").hint("Try \"why desk\", \"find heater so desk > 19\" or \"when desk > 19\", with names from your own program.")),
        Err((d, _)) => return bad(&d),
    };
    if let Err(d) = check::check_questions(&m.c, &mut q) {
        return bad(&d);
    }
    let k = Asker::new(m.clone(), p, &tell);
    match k.ask(&q[0]) {
        Err(d) => bad(&d),
        Ok(mut a) => {
            let mut v = a.json();
            v["plain"] = json!(a.text(88));
            with(|s| s.asked = Some((q.swap_remove(0), a.clone(), k.cost())));
            let trail = a.trail.take().map(|t| t.concat()).unwrap_or_default();
            v["trail"] = json!(trail.len());
            with(|s| s.trail = trail);
            say(v);
        }
    }
}
#[no_mangle]
pub extern "C" fn mesh_trail() -> *const f32 {
    with(|s| s.trail.as_ptr())
}

/// What the compiler made of the world: "ir", "adjoint", "llvm" or "wasm".
#[no_mangle]
pub unsafe extern "C" fn mesh_code(p: *const u8, n: usize) {
    let kind = text(p, n);
    let m = with(|s| s.m.clone().unwrap());
    let l = &m.l;
    let k = l.bufs.len();
    let buf = |b: u16| if (b as usize) < k { l.bufs[b as usize].0.clone() } else { format!("d[{}]", l.bufs[b as usize - k].0) };
    let par = |p: u16| l.names[p as usize].clone();
    let show = |v: &[Kernel]| v.iter().filter(|k| !k.ops.is_empty()).map(|k| k.show(&buf, &par)).collect::<Vec<_>>().join("\n");
    let mut all: Vec<Kernel> = l.kernels.iter().filter(|k| !k.ops.is_empty()).cloned().collect();
    let out = match kind {
        "ir" => show(&all).into_bytes(),
        "adjoint" => show(&m.reverse_kernels()).into_bytes(),
        "llvm" => llvm::module(&all, &l.grid, false).into_bytes(),
        _ => {
            all.extend(m.reverse_kernels().into_iter().filter(|k| !k.ops.is_empty()));
            wasm::module(&all, &l.grid, false)
        }
    };
    with(|s| s.out = out);
}
