//! Space: a regular grid in one, two or three dimensions, or a tiling of irregular cells.

use crate::maths;
use crate::ast::Space;

/// Ghost cells kept around the world on each side that has an outside.
pub const GHOST: usize = 3;

#[derive(Clone, Debug)]
pub struct Grid {
    pub dims: usize,
    pub n: [usize; 3],
    pub g: [usize; 3],
    pub stride: [usize; 3],
    pub len: usize,
    /// Side of a cell. For irregular cells, the side of a square of average area.
    pub h: f64,
    pub wrap: [bool; 3],
    pub size: [f64; 3],
    pub cells: Option<Cells>,
}

/// An irregular tiling, in the same terms as a grid: every cell has an area, and for each
/// neighbour a shared face length, a distance and a direction.
#[derive(Clone, Debug)]
pub struct Cells {
    pub most: usize,
    pub x: Vec<f64>,
    pub y: Vec<f64>,
    pub area: Vec<f64>,
    /// `nbr[k][i]`: the k-th neighbour of cell i, or i itself where there are fewer.
    pub nbr: Vec<Vec<i32>>,
    /// Face length over distance, face length, and unit vector to the neighbour.
    pub w: Vec<Vec<f64>>,
    pub face: Vec<Vec<f64>>,
    pub dx: Vec<Vec<f64>>,
    pub dy: Vec<Vec<f64>>,
    pub polygons: Vec<Vec<(f64, f64)>>,
}

/// A run of cells that follow each other in memory.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub start: usize,
    pub n: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Range {
    Cells,
    /// Faces across dimension d: one more than there are cells, unless the world wraps.
    Faces(u8),
    /// The layer of cells along one side; `face` widens it to cover that many faces too.
    Side { dim: u8, hi: bool, face: Option<u8> },
}

impl Grid {
    pub fn new(space: &Space) -> Grid {
        match space {
            Space::Grid { n, wrap, size } => {
                let dims = n.len();
                let mut nn = [1; 3];
                nn[..dims].copy_from_slice(n);
                let g = [0, 1, 2].map(|d| if d < dims { GHOST } else { 0 });
                let full = [0, 1, 2].map(|d| nn[d] + 2 * g[d]);
                let width = size.as_ref().map_or(1.0, |s| s[0].0);
                let h = width / nn[0] as f64;
                Grid { dims, n: nn, g, stride: [1, full[0], full[0] * full[1]], len: full.iter().product(), h, wrap: [0, 1, 2].map(|d| d < dims && wrap[d]), size: nn.map(|v| v as f64 * h), cells: None }
            }
            Space::Cells { n, size } => {
                let width = size.map_or(1.0, |s| s.0);
                let c = Cells::new(*n, width);
                let n = c.x.len();
                Grid { dims: 2, n: [n, 1, 1], g: [0; 3], stride: [1, n, n], len: n, h: width / (n as f64).sqrt(), wrap: [false; 3], size: [width, width, 1.0], cells: Some(c) }
            }
        }
    }

    pub fn index(&self, c: [i64; 3]) -> usize {
        (0..3).map(|d| (c[d] + self.g[d] as i64) as usize * self.stride[d]).sum()
    }
    pub fn shift(&self, off: [i8; 3]) -> i64 {
        (0..3).map(|d| off[d] as i64 * self.stride[d] as i64).sum()
    }
    pub fn count(&self) -> usize {
        self.n.iter().product()
    }
    /// Size of a cell: length, area or volume.
    pub fn volume(&self) -> f64 {
        self.h.powi(self.dims as i32)
    }

    pub fn rows(&self, r: Range) -> Vec<Row> {
        let mut lo = [0i64; 3];
        let mut hi = self.n.map(|v| v as i64);
        let widen = |hi: &mut [i64; 3], d: u8| {
            if !self.wrap[d as usize] {
                hi[d as usize] += 1;
            }
        };
        match r {
            Range::Cells => {}
            Range::Faces(d) => widen(&mut hi, d),
            Range::Side { dim, hi: top, face } => {
                if let Some(f) = face {
                    if f != dim {
                        widen(&mut hi, f);
                    }
                }
                let d = dim as usize;
                if top {
                    lo[d] = self.n[d] as i64 - 1;
                }
                hi[d] = lo[d] + 1;
            }
        }
        let mut out = vec![];
        for k in lo[2]..hi[2] {
            for j in lo[1]..hi[1] {
                let (start, n) = (self.index([lo[0], j, k]), (hi[0] - lo[0]) as usize);
                // Long rows are cut so that work can be shared out evenly.
                if self.cells.is_some() {
                    for s in (0..n).step_by(512) {
                        out.push(Row { start: start + s, n: (n - s).min(512) });
                    }
                } else {
                    out.push(Row { start, n });
                }
            }
        }
        out
    }

    /// Centre of an interior cell, by its position among the interior cells.
    pub fn center(&self, k: usize) -> [f64; 3] {
        if let Some(c) = &self.cells {
            return [c.x[k], c.y[k], 0.0];
        }
        let c = [k % self.n[0], k / self.n[0] % self.n[1], k / self.n[0] / self.n[1]];
        [0, 1, 2].map(|d| if d < self.dims { (c[d] as f64 + 0.5) * self.h } else { 0.0 })
    }
    /// Memory position of an interior cell.
    pub fn interior(&self, k: usize) -> usize {
        if self.cells.is_some() {
            return k;
        }
        self.index([(k % self.n[0]) as i64, (k / self.n[0] % self.n[1]) as i64, (k / self.n[0] / self.n[1]) as i64])
    }
    /// The interior cells of a buffer, without the ghosts.
    pub fn compact(&self, b: &[f64]) -> Vec<f64> {
        let mut out = Vec::with_capacity(self.count());
        for r in self.rows(Range::Cells) {
            out.extend_from_slice(&b[r.start..r.start + r.n]);
        }
        out
    }
    pub fn nearest(&self, p: [f64; 3]) -> usize {
        if let Some(c) = &self.cells {
            return (0..c.x.len()).min_by(|a, b| ((c.x[*a] - p[0]).powi(2) + (c.y[*a] - p[1]).powi(2)).total_cmp(&((c.x[*b] - p[0]).powi(2) + (c.y[*b] - p[1]).powi(2)))).unwrap_or(0);
        }
        let c = [0, 1, 2].map(|d| ((p[d] / self.h).floor().max(0.0) as usize).min(self.n[d] - 1));
        c[0] + self.n[0] * (c[1] + self.n[1] * c[2])
    }
}

type P = (f64, f64);

impl Cells {
    /// Jittered seeds, evened out once, then their Voronoi tiling, built by cutting each
    /// cell out of the world with the bisectors to its neighbours.
    fn new(want: usize, width: f64) -> Cells {
        let k = (want as f64).sqrt().round() as usize;
        let mut seed = 7u32;
        let mut rnd = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f64 / 4294967296.0
        };
        let mut pts: Vec<P> = vec![];
        for y in 0..k {
            for x in 0..k {
                let (a, b) = (rnd(), rnd());
                pts.push(((x as f64 + 0.5 + (a - 0.5) * 0.9) / k as f64, (y as f64 + 0.5 + (b - 0.5) * 0.9) / k as f64));
            }
        }
        let even: Vec<P> = (0..pts.len()).map(|i| centroid(&cell(&pts, k, i).0)).collect();
        pts = even;
        let n = pts.len();
        let made: Vec<(Vec<P>, Vec<usize>)> = (0..n).map(|i| cell(&pts, k, i)).collect();
        // Keep a face only if both sides agree it exists, so what leaves one cell enters the next.
        let mut adj: Vec<Vec<(usize, f64)>> = vec![vec![]; n];
        for (i, (poly, who)) in made.iter().enumerate() {
            for (e, j) in who.iter().enumerate() {
                if *j == usize::MAX {
                    continue;
                }
                let (a, b) = (poly[e], poly[(e + 1) % poly.len()]);
                let len = maths::hypot(a.0 - b.0, a.1 - b.1);
                if len > 1e-9 && made[*j].1.contains(&i) {
                    adj[i].push((*j, len));
                }
            }
        }
        for i in 0..n {
            for e in 0..adj[i].len() {
                let (j, len) = adj[i][e];
                if j > i {
                    if let Some(back) = adj[j].iter_mut().find(|b| b.0 == i) {
                        back.1 = len;
                    }
                }
            }
        }
        let most = adj.iter().map(|a| a.len()).max().unwrap_or(0);
        let zero = vec![vec![0.0; n]; most];
        let mut c = Cells {
            most,
            x: pts.iter().map(|p| p.0 * width).collect(),
            y: pts.iter().map(|p| p.1 * width).collect(),
            area: made.iter().map(|m| area(&m.0) * width * width).collect(),
            nbr: vec![(0..n as i32).collect(); most],
            w: zero.clone(),
            face: zero.clone(),
            dx: zero.clone(),
            dy: zero,
            polygons: made.iter().map(|m| m.0.iter().map(|p| (p.0 * width, p.1 * width)).collect()).collect(),
        };
        for i in 0..n {
            for (e, (j, len)) in adj[i].iter().enumerate() {
                let (dx, dy) = (pts[*j].0 - pts[i].0, pts[*j].1 - pts[i].1);
                let d = maths::hypot(dx, dy);
                c.nbr[e][i] = *j as i32;
                c.w[e][i] = len / d;
                c.face[e][i] = len * width;
                c.dx[e][i] = dx / d;
                c.dy[e][i] = dy / d;
            }
        }
        c
    }
}

/// Polygon of cell i, and for each edge the neighbour across it (MAX: the edge of the world).
fn cell(pts: &[P], k: usize, i: usize) -> (Vec<P>, Vec<usize>) {
    let p = pts[i];
    let mut poly: Vec<P> = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let mut who = vec![usize::MAX; 4];
    let (cx, cy) = ((i % k) as i64, (i / k) as i64);
    let mut near: Vec<usize> = vec![];
    for y in (cy - 4).max(0)..(cy + 5).min(k as i64) {
        for x in (cx - 4).max(0)..(cx + 5).min(k as i64) {
            let j = (y * k as i64 + x) as usize;
            if j != i {
                near.push(j);
            }
        }
    }
    let d2 = |j: usize| (pts[j].0 - p.0).powi(2) + (pts[j].1 - p.1).powi(2);
    near.sort_by(|a, b| d2(*a).total_cmp(&d2(*b)));
    for j in near {
        let q = pts[j];
        let (nx, ny) = (q.0 - p.0, q.1 - p.1);
        let c = (nx * (p.0 + q.0) + ny * (p.1 + q.1)) / 2.0;
        let side = |v: P| nx * v.0 + ny * v.1 - c;
        if poly.iter().all(|v| side(*v) <= 0.0) {
            continue;
        }
        let (mut np, mut nw) = (vec![], vec![]);
        for e in 0..poly.len() {
            let (a, b) = (poly[e], poly[(e + 1) % poly.len()]);
            let (sa, sb) = (side(a), side(b));
            let cut = || {
                let t = sa / (sa - sb);
                (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1))
            };
            if sa <= 0.0 {
                np.push(a);
                nw.push(who[e]);
                if sb > 0.0 {
                    np.push(cut());
                    nw.push(j);
                }
            } else if sb <= 0.0 {
                np.push(cut());
                nw.push(who[e]);
            }
        }
        poly = np;
        who = nw;
    }
    (poly, who)
}

fn area(p: &[P]) -> f64 {
    (0..p.len()).map(|i| p[i].0 * p[(i + 1) % p.len()].1 - p[(i + 1) % p.len()].0 * p[i].1).sum::<f64>().abs() / 2.0
}
fn centroid(p: &[P]) -> P {
    let (mut x, mut y, mut a) = (0.0, 0.0, 0.0);
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        let k = u.0 * v.1 - v.0 * u.1;
        a += k;
        x += (u.0 + v.0) * k;
        y += (u.1 + v.1) * k;
    }
    (x / (3.0 * a), y / (3.0 * a))
}
