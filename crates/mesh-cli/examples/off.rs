//! Times a run with each cause switched off.
use mesh_core::*;
use std::sync::Arc;
fn main() {
    let f = std::env::args().nth(1).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    let c = check::check(parser::parse(&f, &text, &|_| None).unwrap()).ok().unwrap();
    let m = Model::new(c, Arc::new(mesh_native::jit::Jit)).unwrap();
    for t in &m.l.terms {
        let mut p = m.params();
        p[t.sw] = 0.0;
        let t0 = std::time::Instant::now();
        let mut r = Run::new(&m, &p, Default::default()).unwrap();
        let e = loop { match r.advance() { Err(e) => break e.msg, Ok(false) => break "done".into(), _ => {} } if t0.elapsed().as_secs() > 4 { break "slow".into() } };
        println!("{:<44} {:>8} steps t={:<8.3} of {} {:.2?} {e} {:?} {:?}", t.label, r.steps(), r.t, r.end, t0.elapsed(), r.method, r.series(0).last());
    }
}
