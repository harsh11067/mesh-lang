//! Turns walls, holds and open sides into numbers for each cell and face.

use crate::maths;
use crate::ast::*;
use crate::check::{constant, Checked};
use crate::diag::{Diag, Res};
use crate::grid::Grid;
use crate::lower::Geo;

/// How much of a cell of side h around p the shape covers.
fn cover(s: &Shape, p: [f64; 3], h: f64, flat: bool, k: &dyn Fn(&Expr) -> f64) -> f64 {
    let v = |e: &[Expr]| e.iter().map(k).collect::<Vec<_>>();
    let slab = |x: f64, a: f64, b: f64| (((a.max(b)).min(x + h / 2.0) - (a.min(b)).max(x - h / 2.0)) / h).clamp(0.0, 1.0);
    let ramp = |d: f64| (0.5 + d / h).clamp(0.0, 1.0);
    match s {
        Shape::Rect(e) => {
            let a = v(e);
            slab(p[0], a[0], a[2]) * if flat { 1.0 } else { slab(p[1], a[1], a[3]) }
        }
        Shape::Cuboid(e) => {
            let a = v(e);
            (0..3).map(|d| slab(p[d], a[d], a[d + 3])).product()
        }
        Shape::Circle(e) => {
            let a = v(e);
            ramp(a[2] - maths::hypot(p[0] - a[0], if flat { 0.0 } else { p[1] - a[1] }))
        }
        Shape::Sphere(e) => {
            let a = v(e);
            ramp(a[3] - ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2) + (p[2] - a[2]).powi(2)).sqrt())
        }
        Shape::Line(e) => {
            let a = v(e);
            let (ex, ey) = (a[2] - a[0], a[3] - a[1]);
            let len = (ex * ex + ey * ey).max(1e-18);
            let t = (((p[0] - a[0]) * ex + (p[1] - a[1]) * ey) / len).clamp(0.0, 1.0);
            ramp(a[4] / 2.0 - maths::hypot(p[0] - a[0] - t * ex, p[1] - a[1] - t * ey))
        }
        Shape::Any(a, b) => cover(a, p, h, flat, k).max(cover(b, p, h, flat, k)),
        Shape::Both(a, b) => cover(a, p, h, flat, k).min(cover(b, p, h, flat, k)),
        Shape::Outside(a) => 1.0 - cover(a, p, h, flat, k),
    }
}

/// Whether anything here has to be redone when a parameter changes.
pub fn moves_with_params(c: &Checked) -> bool {
    let mut hit = false;
    let mut look = |s: &Shape| walk_shape(s, &mut |e| hit |= matches!(e.k, EK::Name(..)));
    c.prog.walls.iter().for_each(&mut look);
    for h in &c.prog.holds {
        if let Place::In(s) = &h.place {
            look(s);
        }
    }
    hit
}

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Open,
    Wall,
    Outside,
}

pub struct Geometry<'a> {
    c: &'a Checked,
    grid: &'a Grid,
    p: &'a [f64],
    wall: Vec<bool>,
}

impl<'a> Geometry<'a> {
    pub fn new(c: &'a Checked, grid: &'a Grid, p: &'a [f64]) -> Res<Geometry<'a>> {
        let mut g = Geometry { c, grid, p, wall: vec![false; grid.count()] };
        for s in &c.prog.walls {
            let mut any = false;
            for i in 0..grid.count() {
                if g.covers(s, grid.center(i), 0.5) {
                    g.wall[i] = true;
                    any = true;
                }
            }
            if !any {
                let mut span = None;
                walk_shape(s, &mut |e| span = Some(span.map_or(e.span, |x: crate::diag::Span| x.to(e.span))));
                return Err(Diag::new("This wall is thinner than half a cell (or outside the world), so it would vanish.", span.unwrap_or_default()).hint(format!("A cell here is {:.3} wide. Make the wall thicker or the grid finer.", grid.h)));
            }
        }
        if g.wall.iter().all(|w| *w) {
            return Err(Diag::plain("The walls fill the whole world."));
        }
        Ok(g)
    }

    pub fn walls(&self) -> &[bool] {
        &self.wall
    }

    fn covers(&self, s: &Shape, p: [f64; 3], least: f64) -> bool {
        let k = |e: &Expr| constant(e, &self.c.syms, &self.c.prog.lets, self.p).unwrap_or(f64::NAN);
        cover(s, p, self.grid.h, self.grid.dims == 1, &k) >= least - 1e-9
    }

    /// The cell at a position that may lie in the ghost layers.
    fn cell(&self, mut c: [i64; 3]) -> Cell {
        for d in 0..3 {
            let n = self.grid.n[d] as i64;
            if c[d] < 0 || c[d] >= n {
                if self.grid.wrap[d] {
                    c[d] = c[d].rem_euclid(n);
                } else {
                    return Cell::Outside;
                }
            }
        }
        if self.wall[(c[0] + self.grid.n[0] as i64 * (c[1] + self.grid.n[1] as i64 * c[2])) as usize] {
            Cell::Wall
        } else {
            Cell::Open
        }
    }

    fn pass(&self, c: [i64; 3], d: usize, lo: bool, hi: bool) -> bool {
        let mut b = c;
        b[d] -= 1;
        let n = self.grid.n[d] as i64;
        match (self.cell(b), self.cell(c)) {
            (Cell::Open, Cell::Open) => true,
            (Cell::Outside, Cell::Open) => lo && c[d] == 0,
            (Cell::Open, Cell::Outside) => hi && c[d] == n,
            (Cell::Outside, Cell::Outside) => {
                // Beyond an open end, ghosts carry on from the inside.
                let mut q = c;
                q[d] = if c[d] < 0 { 0 } else { n - 1 };
                ((c[d] < 0 && lo) || (c[d] > n && hi)) && self.cell(q) == Cell::Open
            }
            _ => false,
        }
    }

    pub fn build(&self, geo: Geo) -> Vec<f64> {
        let g = self.grid;
        if let Some(cells) = &g.cells {
            let n = g.len;
            let open = |i: usize| !self.wall[i];
            let edge = |k: u8, v: &Vec<Vec<f64>>| (0..n).map(|i| if open(i) && open(cells.nbr[k as usize][i] as usize) { v[k as usize][i] } else { 0.0 }).collect();
            return match geo {
                Geo::Pos(0) => cells.x.clone(),
                Geo::Pos(_) => cells.y.clone(),
                Geo::Open => (0..n).map(|i| f64::from(open(i))).collect(),
                Geo::InvArea => cells.area.iter().map(|a| 1.0 / a).collect(),
                Geo::NbrW(k) => edge(k, &cells.w),
                Geo::NbrFace(k) => edge(k, &cells.face),
                Geo::NbrX(k) => cells.dx[k as usize].clone(),
                Geo::NbrY(k) => cells.dy[k as usize].clone(),
                Geo::Held(i) => {
                    let Place::In(s) = &self.c.prog.holds[i as usize].place else { return vec![0.0; n] };
                    (0..n).map(|q| f64::from(open(q) && self.covers(s, g.center(q), 0.5))).collect()
                }
                _ => vec![0.0; n],
            };
        }
        let mut out = vec![0.0; g.len];
        let ends = |d: usize| {
            let mut e = [false; 2];
            for (s, _) in &self.c.prog.opens {
                if s.dim as usize == d {
                    e[s.hi as usize] = true;
                }
            }
            e
        };
        let lim = |d: usize| (-(g.g[d] as i64), (g.n[d] + g.g[d]) as i64);
        let mut i = 0;
        for z in lim(2).0..lim(2).1 {
            for y in lim(1).0..lim(1).1 {
                for x in lim(0).0..lim(0).1 {
                    let c = [x, y, z];
                    let center = |half: Option<u8>| [0, 1, 2].map(|d| if d < g.dims { (c[d] as f64 + if half == Some(d as u8) { 0.0 } else { 0.5 }) * g.h } else { 0.0 });
                    let v = match geo {
                        Geo::Pos(d) => (c[d as usize] as f64 + 0.5) * g.h,
                        Geo::Open => f64::from(self.cell(c) == Cell::Open),
                        Geo::Pass { d, lo, hi } => f64::from(self.pass(c, d as usize, lo, hi)),
                        Geo::Free { slot, d } => {
                            let e = ends(d as usize);
                            let mut ok = self.pass(c, d as usize, e[0], e[1]) && (0..3).all(|q| q == d as usize || g.wrap[q] || (c[q] >= 0 && c[q] < g.n[q] as i64));
                            // Beyond the edge face nothing is free to change.
                            ok &= g.wrap[d as usize] || (c[d as usize] >= 0 && c[d as usize] <= g.n[d as usize] as i64);
                            let name = &self.c.prog.fields[slot as usize].name;
                            for h in self.c.prog.holds.iter().filter(|h| &h.field == name) {
                                ok &= match &h.place {
                                    Place::In(s) => !self.covers(s, center(Some(d)), 0.5),
                                    Place::Sides(v) => !v.iter().any(|s| s.dim == d && c[d as usize] == if s.hi { g.n[d as usize] as i64 } else { 0 }),
                                };
                            }
                            f64::from(ok)
                        }
                        Geo::Solid(d) => {
                            let mut b = c;
                            b[d as usize] -= 1;
                            f64::from(match (self.cell(b), self.cell(c)) {
                                (Cell::Wall, Cell::Wall | Cell::Outside) | (Cell::Outside, Cell::Wall) => true,
                                _ => false,
                            })
                        }
                        Geo::Held(i) => match &self.c.prog.holds[i as usize].place {
                            Place::In(s) => f64::from(self.cell(c) == Cell::Open && self.covers(s, center(None), 0.5)),
                            _ => 0.0,
                        },
                        Geo::HeldFace(i, d) => match &self.c.prog.holds[i as usize].place {
                            Place::In(s) => f64::from(self.pass(c, d as usize, false, false) && self.covers(s, center(Some(d)), 0.5)),
                            _ => 0.0,
                        },
                        Geo::Edge { d, hi } => f64::from(self.cell(c) == Cell::Open && c[d as usize] == if hi { g.n[d as usize] as i64 - 1 } else { 0 }),
                        _ => 0.0,
                    };
                    out[i] = v;
                    i += 1;
                }
            }
        }
        out
    }
}

/// Whether interior cell i lies mostly inside a shape.
pub fn inside(c: &Checked, g: &Grid, p: &[f64], s: &Shape, i: usize) -> bool {
    let k = |e: &Expr| constant(e, &c.syms, &c.prog.lets, p).unwrap_or(f64::NAN);
    cover(s, g.center(i), g.h, g.dims == 1, &k) >= 0.5 - 1e-9
}

/// The interior cells that share a face with interior cell i.
pub fn beside(g: &Grid, i: usize, f: &mut dyn FnMut(usize)) {
    if let Some(c) = &g.cells {
        c.nbr.iter().map(|n| n[i] as usize).filter(|j| *j != i).for_each(f);
        return;
    }
    let c = [i % g.n[0], i / g.n[0] % g.n[1], i / g.n[0] / g.n[1]];
    let mut step = 1;
    for d in 0..g.dims {
        let n = g.n[d];
        if c[d] > 0 {
            f(i - step);
        } else if g.wrap[d] {
            f(i + (n - 1) * step);
        }
        if c[d] + 1 < n {
            f(i + step);
        } else if g.wrap[d] {
            f(i - (n - 1) * step);
        }
        step *= n;
    }
}
