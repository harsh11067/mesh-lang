//! The slopes that answers are built on, against plain finite differences, for every
//! kind of thing a program can contain; and the backends against each other.
use mesh_core::*;
use std::sync::Arc;

fn model(name: &str, text: &str, b: Arc<dyn Backend>) -> Arc<Model> {
    let show = |(d, s): (Diag, Vec<Source>)| -> ! { panic!("{name}:\n{}", d.render(&s)) };
    let prog = parser::parse(name, text, &|n| stdlib(n).map(str::to_string)).unwrap_or_else(|e| show(e));
    let c = check::check(prog).unwrap_or_else(|e| show(e));
    Model::new(c, b).unwrap_or_else(|e| panic!("{name}: {}", e.msg))
}

const WORLDS: &[(&str, f64, &str)] = &[
    ("diffusion past a wall", 1e-4, "world A\nspace grid 24 x 18\nfield h = 12\nparam q = 6 from 0 to 60\nparam k = 0.02 from 0.01 to 0.04\nparam w = 0.5 from 0.2 to 0.8\nwall rect(0.5, 0, 0.56, 0.5)\nh' = k * lap(h) + q * circle(0.2, w, 0.12) - 0.3 * (h - 10)\nwatch a = average h in circle(0.8, 0.3, 0.1)\nrun 4\n"),
    ("second order in time", 1e-5, "world A\nspace grid 24 x 18\nfield h = 0\nparam c = 0.4 from 0.2 to 0.8\nparam f = 9 from 1 to 20\nh'' = c^2 * lap(h) - 0.3 * h' + 20 * sin(f * t) * circle(0.3, 0.5, 0.1)\nwatch a = average h^2 in circle(0.7, 0.5, 0.15)\nrun 2\n"),
    ("nonlinear reaction", 1e-4, "world A\nspace grid 20 x 20 wrap\nfield u = 1 - 0.5 * circle(0.5, 0.5, 0.2)\nfield v = 0.25 * circle(0.5, 0.5, 0.2)\nparam feed = 0.037 from 0.01 to 0.08\nparam kill = 0.06 from 0.04 to 0.07\nu' = 0.0001 * lap(u) - u * v^2 + feed * (1 - u)\nv' = 0.00005 * lap(v) + u * v^2 - (feed + kill) * v\nwatch a = average v\nrun 40\n"),
    ("carried by a flow", 1e-4, "world A\nspace grid 24 x 16 size 1.5 x 1\nflow air = (0, 0)\nfield warm = 0\nparam lift = 3 from 0 to 9\nparam q = 2 from 0 to 5\nparam nu = 0.01 from 0.005 to 0.05\nair' = nu * lap(air) + (0, lift * warm) + carry(air, air)\nwarm' = 0.01 * lap(warm) + carry(warm, air) + q * circle(0.4, 0.2, 0.12)\nwatch a = average warm in circle(1.1, 0.8, 0.15)\nrun 1.5\n"),
    ("a flow through open sides", 1e-4, "world A\nspace grid 24 x 16 size 1.5 x 1\nflow air = (0.8, 0)\nfield dye = 0\nparam u = 1 from 0.5 to 2\nparam nu = 0.02 from 0.005 to 0.05\nwall circle(0.5, 0.5, 0.12)\nhold air = (u, 0) at left\nopen right\nslip top\nslip bottom\nair' = nu * lap(air) + carry(air, air)\ndye' = 0.01 * lap(dye) + carry(dye, air) + rect(0, 0.4, 0.2, 0.6)\nwatch a = average dye in rect(0.9, 0.3, 1.2, 0.7)\nrun 1\n"),
    ("three dimensions", 1e-4, "world A\nspace grid 10 x 8 x 8 size 1.25 x 1 x 1\nflow air = (0, 0, 0)\nfield warm = 0\nparam lift = 3 from 0 to 9\nparam q = 3 from 0 to 5\nair' = 0.02 * lap(air) + (0, 0, lift * warm) + carry(air, air)\nwarm' = 0.02 * lap(warm) + carry(warm, air) + q * sphere(0.4, 0.5, 0.25, 0.25)\nwatch a = average warm in sphere(0.9, 0.5, 0.7, 0.25)\nrun 1\n"),
    ("a watch that acts back", 1e-4, "world A\nspace grid 16 x 12\nfield h = 10\nparam gain = 2 from 0 to 5\nparam goal = 15 from 10 to 20\nwatch desk = average h in circle(0.7, 0.5, 0.15)\nh' = 0.03 * lap(h) + gain * (goal - desk) * circle(0.2, 0.5, 0.15) - 0.2 * (h - 8)\nrun 4\n"),
    ("added up over time", 1e-5, "world A\nspace grid 16 x 12\nfield h = 10\nparam q = 5 from 0 to 9\nh' = 0.03 * lap(h) + q * circle(0.2, 0.5, 0.15) - 0.2 * (h - 8)\ntally spent = total (h - 8) in rect(0, 0, 0.5, 1)\nrun 3\n"),
    ("materials in layers, implicitly", 1e-4, "world A\nspace grid 40 size 0.4 m\nfield heat [degC] = 5\nparam thick [cm] = 10 from 2 to 20\nparam inside [degC] = 20 from 10 to 30\nfill brick\nfill mineral_wool in rect(0.1, 0.1 + thick)\nhold heat = inside at left\nhold heat = 0 degC at right\nuse \"materials\"\nheat' = spread(heat, k) / (rho * cp)\nwatch mid [degC] = average heat in rect(0.2, 0.25)\nrun 20 hour\n"),
    ("what it settles to", 1e-4, "world A\nspace grid 20 x 16\nfield h = 0\nparam k = 0.05 from 0.01 to 0.2\nparam q = 1 from 0 to 5\nh' = k * lap(h) + q * circle(0.3, 0.5, 0.15) - 0.1 * h\nwatch a = average h in circle(0.8, 0.5, 0.1)\nrun until steady\n"),
    ("irregular cells", 1e-4, "world A\nspace cells 300\nfield h = 12\nparam q = 6 from 0 to 60\nparam k = 0.02 from 0.01 to 0.04\nh' = k * lap(h) + q * circle(0.2, 0.5, 0.12) - 0.3 * (h - 10)\nwatch a = average h in circle(0.8, 0.3, 0.15)\nrun 4\n"),
    ("a curve and a vector", 1e-4, "world A\nspace grid 20 x 14\nvector v = (0, 0)\nfield h = 0\nparam s = 1 from 0 to 3\ntable push = 0: 0, 0.5: 1, 2: 0.2\nv' = 0.02 * lap(v) + (s * push(t), 0.2) - 0.5 * v\nh' = 0.02 * lap(h) - dot(v, grad(h)) + circle(0.3, 0.5, 0.15)\nwatch a = average h in circle(0.8, 0.6, 0.15)\nrun 2\n"),
];

#[test]
fn slopes_match_finite_differences() {
    let mut bad = vec![];
    for (name, tol, text) in WORLDS {
        let m = model(name, text, Arc::new(mesh_native::jit::Jit));
        let p = m.params();
        let end = |p: &[f64]| m.run(p, Default::default()).unwrap_or_else(|e| panic!("{name}: {}", e.msg)).pick(0, &ast::How::End).value;
        let mut r = m.run(&p, model::Opts { tape: true, ..Default::default() }).unwrap_or_else(|e| panic!("{name}: {}", e.msg));
        let seeds: Vec<_> = r.pick(0, &ast::How::End).weights.iter().map(|w| (0, w.0, w.1)).collect();
        let b = r.back(&seeds, false).unwrap_or_else(|e| panic!("{name}: {}", e.msg));
        let mut largest = 0.0f64;
        let mut rows = vec![];
        for i in 0..m.l.t {
            if m.l.names[i].is_empty() || i >= m.l.user && !m.l.terms.iter().any(|t| t.sw == i) {
                continue;
            }
            let h = 1e-3 * p[i].abs().max(1e-6);
            let at = |k: f64| { let mut q = p.clone(); q[i] += k * h; end(&q) };
            // Fourth order, so that the difference itself is not what is being measured.
            let fd = (8.0 * (at(1.0) - at(-1.0)) - (at(2.0) - at(-2.0))) / (12.0 * h);
            largest = largest.max((fd * p[i]).abs());
            rows.push((m.l.names[i].clone(), b.params[i], fd, p[i]));
        }
        for (n, a, fd, at) in rows {
            let off = ((a - fd) * at).abs() / largest.max(1e-12);
            println!("{name:<34} {n:<34} {a:>13.6e} {fd:>13.6e}  {off:.1e}");
            if !(off < *tol) {
                bad.push(format!("{name}: {n}: slope {a:e}, finite difference {fd:e}, off by {off:.1e}"));
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

#[test]
fn backends_agree() {
    let mut backs: Vec<(&str, Arc<dyn Backend>)> = vec![("jit", Arc::new(mesh_native::jit::Jit))];
    let clang = std::env::var("MESH_CLANG").unwrap_or("clang".into());
    if std::process::Command::new(clang).arg("--version").output().is_ok_and(|o| o.status.success()) {
        backs.push(("llvm", Arc::new(mesh_native::llvm::Llvm)));
    }
    for (name, _, text) in WORLDS {
        let last = |b: Arc<dyn Backend>| {
            let m = model(name, text, b);
            let r = m.run(&m.params(), Default::default()).unwrap_or_else(|e| panic!("{name}: {}", e.msg));
            *r.series(0).last().unwrap()
        };
        let plain = last(Arc::new(Interpreter));
        for (which, b) in &backs {
            let v = last(b.clone());
            assert!(((v - plain) / plain).abs() < 1e-9, "{name}: {which} gives {v:e}, the interpreter {plain:e}");
        }
    }
}
