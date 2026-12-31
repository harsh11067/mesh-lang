//! Runs a program with the interpreter, prints what it watches, and checks slopes.
use mesh_core::*;
use std::sync::Arc;
fn main() {
    let f = std::env::args().nth(1).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    let show = |(d, s): (Diag, Vec<Source>)| -> ! { eprintln!("{}", d.render(&s)); std::process::exit(1) };
    let prog = parser::parse(&f, &text, &|n| std::fs::read_to_string(n).ok()).unwrap_or_else(|e| show(e));
    let c = check::check(prog).unwrap_or_else(|e| show(e));
    let src = c.prog.sources.clone();
    let die = |d: Diag| -> ! { show((d, src.clone())) };
    let has = |x: &str| std::env::args().any(|a| a == x);
    let back: Arc<dyn Backend> = if has("interp") { Arc::new(Interpreter) } else { Arc::new(mesh_native::jit::Jit) };
    let t0 = std::time::Instant::now();
    let m = Model::new(c, back).unwrap_or_else(|e| die(e));
    println!("compiled {} kernels in {:.2?}", m.l.kernels.len(), t0.elapsed());
    if has("ir") {
        for k in &m.l.kernels { println!("{}", k.show(&|b| m.l.bufs[b as usize].0.clone(), &|p| m.l.names[p as usize].clone())); }
        for k in &m.reverse_kernels() { println!("{}", k.show(&|b| { let n = m.l.bufs.len(); let b = b as usize; if b < n { m.l.bufs[b].0.clone() } else { format!("d[{}]", m.l.bufs[b - n].0) } }, &|p| m.l.names[p as usize].clone())); }
        println!("{:#?}", m.l.explicit);
    }
    let p = m.params();
    let t0 = std::time::Instant::now();
    let mut r = m.run(&p, model::Opts { tape: true, ..Default::default() }).unwrap_or_else(|e| die(e));
    println!("{} steps, {:?}, {:.2?}", r.steps(), r.method, t0.elapsed());
    for (i, w) in m.c.prog.watches.iter().enumerate() {
        let s = r.series(i);
        println!("{} {:.5} -> {:.6}  max {:.5}", w.name, s[0], s.last().unwrap(), s.iter().cloned().fold(f64::MIN, f64::max));
    }
    if m.c.prog.watches.is_empty() { return; }
    let t0 = std::time::Instant::now();
    let pick = r.pick(0, &ast::How::End);
    let seeds: Vec<_> = pick.weights.iter().map(|w| (0, w.0, w.1)).collect();
    let b = r.back(&seeds, false).unwrap_or_else(|e| die(e));
    println!("back {:.2?}", t0.elapsed());
    if has("fast") { return; }
    for i in 0..m.l.t {
        if m.l.names[i].is_empty() || i >= m.l.user && !m.l.terms.iter().any(|t| t.sw == i) { continue; }
        let h = 1e-4 * p[i].abs().max(1e-6);
        let g = |v: f64| { let mut q = p.clone(); q[i] = v; m.run(&q, Default::default()).map(|r| r.pick(0, &ast::How::End).value).unwrap_or(f64::NAN) };
        let fd = (g(p[i] + h) - g(p[i] - h)) / (2.0 * h);
        println!("{:<40} adj {:>14.6e}  fd {:>14.6e}  {:.1e}", m.l.names[i], b.params[i], fd, ((b.params[i] - fd) / fd.abs().max(1e-30)).abs());
    }
}
