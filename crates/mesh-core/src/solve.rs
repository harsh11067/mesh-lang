//! Solves (a + sum w) x - sum w x_neighbour = b on a grid: the pressure that keeps a flow
//! from piling up, and implicit diffusion.
//!
//! Conjugate gradients, preconditioned by one multigrid cycle, so the number of iterations
//! hardly grows with the size of the world. The matrix is symmetric, which is why the same
//! solve carries influence backwards.

use crate::grid::Grid;

/// f32 or f64. The preconditioner only has to be roughly right, so it runs in single
/// precision, where twice as many numbers fit in every instruction and every cache line.
trait Real: Copy + Send + Sync + Default + PartialEq + std::ops::Add<Output = Self> + std::ops::Sub<Output = Self> + std::ops::Mul<Output = Self> + std::ops::AddAssign + 'static {}
impl Real for f32 {}
impl Real for f64 {}

struct Level<T> {
    n: [usize; 3],
    stride: [usize; 3],
    len: usize,
    /// Extra weight on the diagonal, beyond the faces.
    a: Vec<T>,
    /// w[d][i]: the face between cell i and the one before it.
    w: [Vec<T>; 3],
    inv: Vec<T>,
    x: Vec<T>,
    b: Vec<T>,
    r: Vec<T>,
    p: Vec<T>,
}

pub struct Solver {
    top: Level<f64>,
    levels: Vec<Level<f32>>,
    wrap: [bool; 3],
    dims: usize,
    /// Groups of cells with no fixed level, whose mean has to be taken out.
    floating: Vec<Vec<u32>>,
    /// The same cells, as positions in the world's buffers.
    floating_world: Vec<Vec<u32>>,
    /// Where each line of cells starts, here and in the world's buffers.
    spots: Vec<(usize, usize)>,
    sol: Vec<f64>,
    rhs: Vec<f64>,
    res: Vec<f64>,
    p: Vec<f64>,
    z: Vec<f64>,
    pub iterations: usize,
    /// Iterations over all solves so far.
    pub total: usize,
    /// The last answer going backwards in time, which is a good guess at the next.
    pub last: Vec<f64>,
}

struct Ptr<T>(*mut T);
unsafe impl<T> Send for Ptr<T> {}
unsafe impl<T> Sync for Ptr<T> {}
impl<T> Ptr<T> {
    /// Safe to use from several threads as long as each works on its own line.
    unsafe fn line<'x>(&self, s: usize, n: usize) -> &'x mut [T] {
        std::slice::from_raw_parts_mut(self.0.add(s), n)
    }
}

/// Runs f for each plane (3D) or line (2D), in parallel when there is enough to do.
fn each(count: usize, work: usize, f: impl Fn(usize) + Sync + Send) {
    #[cfg(feature = "parallel")]
    if work > 300_000 {
        use rayon::prelude::*;
        (0..count).into_par_iter().with_min_len((60_000 * count / work).max(1)).for_each(f);
        return;
    }
    let _ = work;
    (0..count).for_each(f);
}

fn sum(count: usize, work: usize, f: impl Fn(usize) -> f64 + Sync + Send) -> f64 {
    #[cfg(feature = "parallel")]
    if work > 300_000 {
        use rayon::prelude::*;
        // Collected in order first, so the total never depends on scheduling.
        return (0..count).into_par_iter().map(f).collect::<Vec<_>>().iter().sum();
    }
    let _ = work;
    (0..count).map(f).sum()
}

/// Compiles a loop over one line twice: once for any processor, and once for those with
/// 256-bit vectors. The arithmetic is the same in both, so the results are too. Taking plain
/// slices tells the compiler that nothing overlaps.
macro_rules! wide {
    ($name:ident, $wide:ident, ($($p:ident: $t:ty),*), $body:block) => {
        #[inline]
        fn $name<T: Real>(fast: bool, $($p: $t),*) {
            #[cfg(target_arch = "x86_64")]
            if fast {
                return unsafe { $wide::<T>($($p),*) };
            }
            let _ = fast;
            $body
        }
        #[cfg(target_arch = "x86_64")]
        #[target_feature(enable = "avx2")]
        #[inline(never)]
        fn $wide<T: Real>($($p: $t),*) $body
    };
}

fn fast() -> bool {
    #[cfg(target_arch = "x86_64")]
    return std::arch::is_x86_feature_detected!("avx2");
    #[cfg(not(target_arch = "x86_64"))]
    false
}

/// A face pair: weights below and above, values below and above.
type Pair<'a, T> = [&'a [T]; 4];

wide!(line1, line1_wide, (r: &mut [T], b: &[T], a: &[T], x: &[T], p: Pair<T>), {
    let n = r.len();
    let [wl, wh, xl, xh] = p.map(|q| &q[..n]);
    let (b, a, x) = (&b[..n], &a[..n], &x[..n]);
    for i in 0..n {
        r[i] = b[i] - a[i] * x[i] + wl[i] * (xl[i] - x[i]) + wh[i] * (xh[i] - x[i]);
    }
});
wide!(line2, line2_wide, (r: &mut [T], b: &[T], a: &[T], x: &[T], p: Pair<T>, q: Pair<T>), {
    let n = r.len();
    let [wl, wh, xl, xh] = p.map(|q| &q[..n]);
    let [vl, vh, yl, yh] = q.map(|q| &q[..n]);
    let (b, a, x) = (&b[..n], &a[..n], &x[..n]);
    for i in 0..n {
        r[i] = b[i] - a[i] * x[i] + wl[i] * (xl[i] - x[i]) + wh[i] * (xh[i] - x[i]) + vl[i] * (yl[i] - x[i]) + vh[i] * (yh[i] - x[i]);
    }
});
wide!(add, add_wide, (r: &mut [T], x: &[T], p: Pair<T>), {
    let n = r.len();
    let [wl, wh, xl, xh] = p.map(|q| &q[..n]);
    let x = &x[..n];
    for i in 0..n {
        r[i] = r[i] + wl[i] * (xl[i] - x[i]) + wh[i] * (xh[i] - x[i]);
    }
});
wide!(advance, advance_wide, (x: &mut [T], p: &mut [T], r: &[T], v: &[T], alpha: T, beta: T), {
    let n = x.len();
    let (p, r, v) = (&mut p[..n], &r[..n], &v[..n]);
    for i in 0..n {
        p[i] = beta * p[i] + r[i] * v[i];
        x[i] = x[i] + alpha * p[i];
    }
});

impl<T: Real> Level<T> {
    fn new(n: [usize; 3], dims: usize) -> Level<T> {
        let pad = [0, 1, 2].map(|d| if d < dims { n[d] + 2 } else { 1 });
        let len = pad.iter().product();
        let z = || vec![T::default(); len];
        Level { n, stride: [1, pad[0], pad[0] * pad[1]], len, a: z(), w: [z(), z(), z()], inv: z(), x: z(), b: z(), r: z(), p: z() }
    }
    fn at(&self, c: [usize; 3], dims: usize) -> usize {
        (0..3).map(|d| (c[d] + usize::from(d < dims)) * self.stride[d]).sum()
    }
    /// Number of lines along x, and where line k starts.
    fn lines(&self) -> usize {
        self.n[1] * self.n[2]
    }
    fn line(&self, k: usize, dims: usize) -> usize {
        self.at([0, k % self.n[1], k / self.n[1]], dims)
    }
    fn cells(&self) -> usize {
        self.n.iter().product()
    }

    /// r = b - A x, and zero where there is no equation.
    fn residual(&mut self, wrap: [bool; 3], dims: usize) {
        halo(&mut self.x, self.n, self.stride, wrap, dims);
        let r = Ptr(self.r.as_mut_ptr());
        let (l, n, fast) = (&*self, self.n[0], fast());
        each(l.lines(), l.cells(), |k| {
            let s = l.line(k, dims);
            let r = unsafe { r.line(s, n) };
            let pair = |d: usize| -> Pair<T> {
                let j = l.stride[d];
                [&l.w[d][s..s + n], &l.w[d][s + j..s + j + n], &l.x[s - j..s - j + n], &l.x[s + j..s + j + n]]
            };
            let (b, a, x) = (&l.b[s..s + n], &l.a[s..s + n], &l.x[s..s + n]);
            if dims == 1 {
                line1(fast, r, b, a, x, pair(0));
            } else {
                line2(fast, r, b, a, x, pair(0), pair(1));
                if dims == 3 {
                    add(fast, r, x, pair(2));
                }
            }
        });
    }
}

fn halo<T: Copy>(v: &mut [T], n: [usize; 3], stride: [usize; 3], wrap: [bool; 3], dims: usize) {
    for d in 0..dims {
        if !wrap[d] {
            continue;
        }
        let (a, b) = ((d + 1) % 3, (d + 2) % 3);
        let full = |q: usize| if q < dims { n[q] + 2 } else { 1 };
        for u in 0..full(a) {
            for w in 0..full(b) {
                let base = u * stride[a] + w * stride[b];
                v[base] = v[base + n[d] * stride[d]];
                v[base + (n[d] + 1) * stride[d]] = v[base + stride[d]];
            }
        }
    }
}

impl Solver {
    pub fn new(g: &Grid) -> Solver {
        let dims = g.dims;
        let top: Level<f64> = Level::new(g.n, dims);
        let mut levels: Vec<Level<f32>> = vec![Level::new(g.n, dims)];
        loop {
            let n = levels.last().unwrap().n;
            if n.iter().product::<usize>() <= 48 {
                break;
            }
            let c = [0, 1, 2].map(|d| if d < dims && n[d] >= 4 { n[d].div_ceil(2) } else { n[d] });
            if c == n {
                break;
            }
            levels.push(Level::new(c, dims));
        }
        let len = top.len;
        let spots = (0..top.lines()).map(|k| (top.line(k, dims), g.index([0, (k % top.n[1]) as i64, (k / top.n[1]) as i64]))).collect();
        Solver { top, levels, wrap: g.wrap, dims, floating: vec![], floating_world: vec![], spots, sol: vec![0.0; len], rhs: vec![0.0; len], res: vec![0.0; len], p: vec![0.0; len], z: vec![0.0; len], iterations: 0, total: 0, last: vec![0.0; g.len] }
    }

    /// Loads the matrix. `a` and `w` are given in the layout of the world's buffers.
    pub fn matrix(&mut self, g: &Grid, a: impl Fn(usize) -> f64, w: impl Fn(usize, usize) -> f64) {
        let (dims, wrap) = (self.dims, self.wrap);
        let l = &mut self.top;
        let mut most: f64 = 0.0;
        for k in 0..l.lines() {
            let (s, r) = (l.line(k, dims), g.index([0, (k % l.n[1]) as i64, (k / l.n[1]) as i64]));
            for i in 0..l.n[0] {
                l.a[s + i] = a(r + i);
                for d in 0..dims {
                    l.w[d][s + i] = w(d, r + i);
                }
            }
        }
        for d in 0..dims {
            halo(&mut l.w[d], l.n, l.stride, wrap, dims);
        }
        for k in 0..l.lines() {
            let s = l.line(k, dims);
            for i in s..s + l.n[0] {
                let mut t = l.a[i];
                for d in 0..dims {
                    t += l.w[d][i] + l.w[d][i + l.stride[d]];
                }
                most = most.max(t);
                l.inv[i] = if t > 0.0 { 1.0 / t } else { 0.0 };
            }
        }
        // Single precision has a short range, so the copy is scaled to about 1. Cells that
        // are all but fixed are capped: they barely take part anyway.
        let k = if most > 0.0 { 1e12 / most.max(1e-300) } else { 1.0 };
        let big = l.w[..dims].iter().flat_map(|w| w.iter()).fold(0.0f64, |m, w| m.max(*w));
        let k = if big > 0.0 { 1.0 / big } else { k };
        let f = &mut self.levels[0];
        f.a.iter_mut().zip(&l.a).for_each(|(f, a)| *f = (a * k).min(1e12) as f32);
        for d in 0..dims {
            f.w[d].iter_mut().zip(&l.w[d]).for_each(|(f, w)| *f = (w * k) as f32);
        }
        self.finish_level(0);
        for q in 1..self.levels.len() {
            let (fine, coarse) = self.levels.split_at_mut(q);
            let (f, c) = (&fine[q - 1], &mut coarse[0]);
            c.a.fill(0.0);
            c.w.iter_mut().for_each(|w| w.fill(0.0));
            let ratio = [0, 1, 2].map(|d| if c.n[d] < f.n[d] { 2 } else { 1 });
            for z in 0..f.n[2] {
                for y in 0..f.n[1] {
                    let (fs, cs) = (f.at([0, y, z], dims), c.at([0, y / ratio[1], z / ratio[2]], dims));
                    for x in 0..f.n[0] {
                        let (i, j) = (fs + x, cs + x / ratio[0]);
                        c.a[j] += f.a[i];
                        let p = [x, y, z];
                        for d in 0..dims {
                            if p[d] % ratio[d] == 0 {
                                c.w[d][j] += f.w[d][i] / ratio[d] as f32;
                            }
                        }
                    }
                }
            }
            self.finish_level(q);
        }
    }

    fn finish_level(&mut self, q: usize) {
        let l = &mut self.levels[q];
        let dims = self.dims;
        for d in 0..dims {
            halo(&mut l.w[d], l.n, l.stride, self.wrap, dims);
        }
        for k in 0..l.lines() {
            let s = l.line(k, dims);
            for i in s..s + l.n[0] {
                let mut t = l.a[i];
                for d in 0..dims {
                    t += l.w[d][i] + l.w[d][i + l.stride[d]];
                }
                l.inv[i] = if t > 0.0 { 1.0 / t } else { 0.0 };
            }
        }
    }

    /// Finds the pockets of the world whose overall level nothing fixes.
    pub fn find_floating(&mut self, g: &Grid) {
        let dims = self.dims;
        self.floating_world.clear();
        let l = &self.top;
        let mut seen = vec![false; l.len];
        self.floating.clear();
        for k in 0..l.cells() {
            let c = [k % l.n[0], k / l.n[0] % l.n[1], k / l.n[0] / l.n[1]];
            if seen[l.at(c, dims)] || l.inv[l.at(c, dims)] == 0.0 {
                continue;
            }
            let (mut group, mut stack, mut fixed) = (vec![], vec![c], false);
            let mut world = vec![];
            seen[l.at(c, dims)] = true;
            while let Some(c) = stack.pop() {
                let i = l.at(c, dims);
                group.push(i as u32);
                world.push(g.index(c.map(|c| c as i64)) as u32);
                fixed |= l.a[i] > 0.0;
                for d in 0..dims {
                    for up in [false, true] {
                        let w = if up { l.w[d][i + l.stride[d]] } else { l.w[d][i] };
                        if w == 0.0 {
                            continue;
                        }
                        let mut q = c;
                        q[d] = if up { (c[d] + 1) % l.n[d] } else { (c[d] + l.n[d] - 1) % l.n[d] };
                        let j = l.at(q, dims);
                        if !seen[j] {
                            seen[j] = true;
                            stack.push(q);
                        }
                    }
                }
            }
            if !fixed {
                self.floating.push(group);
                self.floating_world.push(world);
            }
        }
    }

    /// The most that goes into any closed pocket without coming out.
    pub fn imbalance(&self, b: &[f64]) -> f64 {
        self.floating_world.iter().map(|q| q.iter().map(|i| b[*i as usize]).sum::<f64>().abs()).fold(0.0, f64::max)
    }

    fn center(&self, v: &mut [f64]) {
        for g in &self.floating {
            let m = g.iter().map(|i| v[*i as usize]).sum::<f64>() / g.len() as f64;
            g.iter().for_each(|i| v[*i as usize] -= m);
        }
    }

    /// A few Chebyshev steps on level q, which damp every error between `low` and 2 (the
    /// largest there can be, once each row is divided by its diagonal). Unlike sweeping cell
    /// by cell, whole lines can be worked on at once.
    fn smooth(&mut self, q: usize, times: usize, low: f32, fresh: bool) {
        let (wrap, dims, fast) = (self.wrap, self.dims, fast());
        let l = &mut self.levels[q];
        let (mid, half) = ((2.0 + low) / 2.0, (2.0 - low) / 2.0);
        let mut alpha = 0.0f32;
        for t in 0..times {
            if t == 0 && fresh {
                l.x.fill(0.0);
                l.r.copy_from_slice(&l.b);
            } else {
                l.residual(wrap, dims);
            }
            let beta = match t {
                0 => 0.0,
                1 => 0.5 * (half * alpha).powi(2),
                _ => (half * alpha / 2.0).powi(2),
            };
            alpha = if t == 0 { 1.0 / mid } else { 1.0 / (mid - beta / alpha) };
            let (x, p) = (Ptr(l.x.as_mut_ptr()), Ptr(l.p.as_mut_ptr()));
            let l = &*l;
            let n = l.n[0];
            each(l.lines(), l.cells(), |k| {
                let s = l.line(k, dims);
                let (x, p) = unsafe { (x.line(s, n), p.line(s, n)) };
                advance(fast, x, p, &l.r[s..s + n], &l.inv[s..s + n], alpha, beta);
            });
        }
    }

    fn cycle(&mut self, q: usize) {
        let dims = self.dims;
        if q + 1 == self.levels.len() {
            self.smooth(q, 24, 0.02, true);
            return;
        }
        let low = if dims == 3 { 0.3 } else { 0.45 };
        self.smooth(q, 3, low, true);
        self.levels[q].residual(self.wrap, dims);
        let (fine, coarse) = self.levels.split_at_mut(q + 1);
        {
            let (f, c) = (&fine[q], &mut coarse[0]);
            c.b.fill(0.0);
            let r = [0, 1, 2].map(|d| if c.n[d] < f.n[d] { 2 } else { 1 });
            for k in 0..f.lines() {
                let (y, z) = (k % f.n[1], k / f.n[1]);
                let (s, t) = (f.line(k, dims), c.at([0, y / r[1], z / r[2]], dims));
                if r[0] == 2 {
                    for (c, f) in c.b[t..].iter_mut().zip(f.r[s..s + f.n[0]].chunks(2)) {
                        *c += f.iter().sum::<f32>();
                    }
                } else {
                    c.b[t..].iter_mut().zip(&f.r[s..s + f.n[0]]).for_each(|(c, f)| *c += f);
                }
            }
            // Cells without an equation take no part.
            c.b.iter_mut().zip(&c.inv).for_each(|(b, v)| *b = if *v == 0.0 { 0.0 } else { *b });
        }
        self.cycle(q + 1);
        {
            let (fine, coarse) = self.levels.split_at_mut(q + 1);
            let (f, c) = (&mut fine[q], &coarse[0]);
            let r = [0, 1, 2].map(|d| if c.n[d] < f.n[d] { 2 } else { 1 });
            let n = f.n[0];
            for k in 0..f.lines() {
                let (y, z) = (k % f.n[1], k / f.n[1]);
                let (s, t) = (f.line(k, dims), c.at([0, y / r[1], z / r[2]], dims));
                let (x, v) = (&mut f.x[s..s + n], &f.inv[s..s + n]);
                for i in 0..n {
                    x[i] += if v[i] != 0.0 { c.x[t + i / r[0]] } else { 0.0 };
                }
            }
        }
        self.smooth(q, 3, low, false);
    }

    /// Solves for x, starting from the guess it holds. Both are in the world's layout.
    pub fn solve(&mut self, b: &(dyn Fn(usize) -> f64 + Sync), x: &mut [f64], tol: f64) -> Result<(), String> {
        let (dims, wrap) = (self.dims, self.wrap);
        let (nx, lines, work) = (self.top.n[0], self.top.lines(), self.top.cells());
        let mut sol = std::mem::take(&mut self.sol);
        let mut rhs = std::mem::take(&mut self.rhs);
        let mut res = std::mem::take(&mut self.res);
        for (s, r) in &self.spots {
            for i in 0..nx {
                let live = self.top.inv[s + i] != 0.0;
                sol[s + i] = if live { x[r + i] } else { 0.0 };
                rhs[s + i] = if live { b(r + i) } else { 0.0 };
            }
        }
        self.center(&mut rhs);
        let spots = std::mem::take(&mut self.spots);
        let dot = |a: &[f64], b: &[f64]| sum(lines, work, |k| a[spots[k].0..spots[k].0 + nx].iter().zip(&b[spots[k].0..spots[k].0 + nx]).map(|(a, b)| a * b).sum());
        // How large something is, measured the way the diagonal sees it.
        let norm = |a: &[f64], v: &[f64]| sum(lines, work, |k| a[spots[k].0..spots[k].0 + nx].iter().zip(&v[spots[k].0..spots[k].0 + nx]).map(|(a, v)| a * a * v).sum());
        let scale = norm(&rhs, &self.top.inv);
        self.iterations = 0;
        let mut out = Ok(());
        if scale > 0.0 {
            self.top.b.copy_from_slice(&rhs);
            self.top.x.copy_from_slice(&sol);
            self.top.residual(wrap, dims);
            res.copy_from_slice(&self.top.r);
            let (mut rz_old, mut best, mut stale) = (0.0, f64::INFINITY, 0);
            for it in 0..400 {
                let now = norm(&res, &self.top.inv);
                if !now.is_finite() {
                    out = Err("the solver met a value that is not a number".into());
                    break;
                }
                if now <= tol * tol * scale {
                    break;
                }
                // Rounding sets a floor; stop when nothing more is gained.
                stale = if now < best * 0.5 { 0 } else { stale + 1 };
                best = best.min(now);
                if stale > 12 {
                    break;
                }
                // Scaled to about 1 for single precision; the scale cancels out.
                let size = res.iter().fold(0.0f64, |m, r| m.max(r.abs())).max(1e-300);
                self.levels[0].b.iter_mut().zip(&res).for_each(|(b, r)| *b = (r / size) as f32);
                self.cycle(0);
                self.z.iter_mut().zip(&self.levels[0].x).for_each(|(z, x)| *z = *x as f64 * size);
                let rz = dot(&res, &self.z);
                let beta = if it == 0 { 0.0 } else { rz / rz_old };
                rz_old = rz;
                if it == 0 {
                    self.p.copy_from_slice(&self.z);
                } else {
                    self.p.iter_mut().zip(&self.z).for_each(|(p, z)| *p = z + beta * *p);
                }
                // q = A p, by way of the residual of a zero right-hand side.
                self.top.b.fill(0.0);
                self.top.x.copy_from_slice(&self.p);
                self.top.residual(wrap, dims);
                let pq = -dot(&self.p, &self.top.r);
                if pq <= 0.0 {
                    break;
                }
                let alpha = rz / pq;
                sol.iter_mut().zip(&self.p).for_each(|(s, p)| *s += alpha * p);
                res.iter_mut().zip(&self.top.r).for_each(|(s, q)| *s += alpha * q);
                self.iterations = it + 1;
            }
            self.center(&mut sol);
            self.total += self.iterations + 1;
        } else {
            sol.fill(0.0);
        }
        for (s, r) in &spots {
            x[*r..r + nx].copy_from_slice(&sol[*s..s + nx]);
        }
        self.spots = spots;
        self.sol = sol;
        self.rhs = rhs;
        self.res = res;
        out
    }
}
