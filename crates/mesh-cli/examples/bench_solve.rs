use mesh_core::{ast::Space, grid::Grid, solve::Solver};
fn main() {
    for n in [vec![64, 64], vec![128, 128], vec![256, 256], vec![40, 30, 24], vec![96, 64, 64]] {
        let g = Grid::new(&Space::Grid { n: n.clone(), wrap: [false; 3], size: None });
        let mut s = Solver::new(&g);
        let h2 = 1.0 / (g.h * g.h);
        let t = std::time::Instant::now();
        s.matrix(&g, |_| 0.0, |d, i| { let c = [i % g.stride[1] - 3, i / g.stride[1] % (g.n[1] + 6) - 3, if g.dims == 3 { i / g.stride[2] - 3 } else { 0 }]; if c[d] > 0 { h2 } else { 0.0 } });
        s.find_floating(&g);
        let setup = t.elapsed();
        let f = |i: usize| ((i * 7919) % 1000) as f64 / 1000.0 - 0.5;
        let mut its = 0;
        let reps = 20;
        let t = std::time::Instant::now();
        for _ in 0..reps { let mut x = vec![0.0; g.len]; s.solve(&f, &mut x, 1e-8).unwrap(); its += s.iterations; }
        let e = t.elapsed();
        println!("{n:?}: setup {setup:.2?}, {} iterations each, {:.1?} per iteration, {:.1} ns/cell", its / reps, e / its as u32, e.as_nanos() as f64 / its as f64 / g.count() as f64);
    }
}
