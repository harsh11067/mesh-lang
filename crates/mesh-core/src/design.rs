//! Designing a shape: where a limited amount of something does the most good.
//!
//! Cells are given a density between 0 and 1 instead of a yes or a no, so the backward pass can
//! improve all of them at once. Densities are blurred over a cell or so, which keeps the
//! shape from breaking up into a chequerboard, and pressed towards 0 or 1 bit by bit. This is
//! the well-known density method of topology optimisation (SIMP with a projection), driven by
//! the slopes MESH already has. Plain shapes race against it, because a method that loses to
//! straight fins has no business giving advice.

use crate::maths;
use crate::ask::*;
use crate::ast::*;
use crate::check::Sym;
use crate::diag::Res;
use crate::geometry;
use crate::model::*;
use std::sync::Arc;

/// Where something may be placed, on one grid.
#[derive(Clone)]
pub(crate) struct Site<'q> {
    pub slot: usize,
    pub to: f64,
    pub free: Vec<bool>,
    pub area: Vec<f64>,
    pub land: f64,
    pub budget: f64,
    pub start: Vec<f64>,
    /// The cells of the places the goals are about.
    pub zone: Vec<usize>,
    pub objective: Option<&'q Objective>,
    pub goals: &'q [Goal],
}

type Rank = Box<dyn Fn([f64; 3]) -> f64 + Sync + Send>;

impl<'a> Asker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn site<'q>(&self, _field: usize, slot: usize, to: f64, within: Option<&Shape>, budget: f64, objective: Option<&'q Objective>, goals: &'q [Goal], r: &Run) -> Res<Site<'q>> {
        let (m, g) = (&self.m, &self.m.l.grid);
        let n = g.count();
        let walls = m.walls(&self.p);
        let start = r.slot_start(slot);
        let area: Vec<f64> = (0..n).map(|i| g.cells.as_ref().map_or(1.0, |c| c.area[i])).collect();
        let inside = |s: &Shape, i: usize| geometry::inside(&m.c, g, &self.p, s, i);
        let mut zones: Vec<&Shape> = vec![];
        for gl in goals {
            if let Goal::Cmp { a, .. } = gl {
                walk(a, &mut |e| {
                    if let EK::Name(n, _) | EK::Reading(n, _) = &e.k {
                        if let Some(Sym::Watch(w)) = m.c.syms.get(n) {
                            zones.extend(m.c.prog.watches[*w].within.as_ref());
                        }
                    }
                });
            }
        }
        let zone: Vec<usize> = (0..n).filter(|i| zones.iter().any(|z| inside(z, *i))).collect();
        let mut free: Vec<bool> = (0..n).map(|i| !walls[i] && within.is_none_or(|w| inside(w, i)) && (start[i] - to).abs() > 1e-9 * to.abs().max(1.0)).collect();
        if within.is_none() {
            // Changing the very place that is measured would be cheating.
            zone.iter().for_each(|i| free[*i] = false);
        }
        let land = (0..n).filter(|i| !walls[*i]).map(|i| area[i]).sum();
        Ok(Site { slot, to, free, area, land, budget, start, zone, objective, goals })
    }

    /// Whether the goals hold, and how good it is: higher is better.
    fn grade(&self, s: &Site, r: &Run) -> Res<(bool, f64)> {
        let mut worst = f64::INFINITY;
        for g in s.goals {
            worst = worst.min(self.margin(g, r, r.p())?.0);
        }
        let f = match s.objective {
            Some(Objective::Minimize(e, _)) => -self.number(e, r)?,
            Some(Objective::Maximize(e, _)) => self.number(e, r)?,
            None => worst,
        };
        Ok((worst >= 0.0, if worst < 0.0 && s.objective.is_some() { worst - 1e6 } else { f }))
    }

    fn placed(&self, s: &Site, share: Vec<f64>, tape: bool) -> Res<Run> {
        let value = vec![s.to; share.len()];
        self.run(&self.p, Opts { tape, place: Some(Arc::new(Placed { slot: s.slot, share, value })), ..Default::default() })
    }

    // ---- plain shapes ---------------------------------------------------------------------

    /// Bars, plates, blocks, edges and rings, all of the same amount, best first. They are
    /// sifted on a coarser grid where there is one; only the best `keep` get a full run.
    pub(crate) fn plain_shapes(&self, site: &Site, keep: usize, done: f64) -> Res<Vec<(String, Vec<u32>, (bool, f64))>> {
        let g = &self.m.l.grid;
        let shapes = self.shapes(site);
        self.step("Trying plain shapes", done)?;
        let coarse = self.on_cells(0.5).filter(|_| g.dims > 1).and_then(|a| {
            let r = Run::new(&a.m, &a.p, Opts::default()).ok()?;
            let mut s = a.site(0, site.slot, site.to, None, site.budget, site.objective, site.goals, &r).ok()?;
            // Where it may go was decided on this grid.
            let up = parents(&self.m.l.grid, &a.m.l.grid);
            let mut may = vec![0; s.free.len()];
            up.iter().enumerate().filter(|(i, _)| site.free[*i]).for_each(|(_, p)| may[*p] += 1);
            let many = up.len() / s.free.len();
            s.free.iter_mut().zip(may).for_each(|(f, k)| *f = 2 * k >= many);
            Some((a, s))
        });
        let mut order: Vec<usize> = (0..shapes.len()).collect();
        if let Some((mut a, s)) = coarse {
            a.loose = 100.0;
            let got = each(&order, |k| a.placed(&s, cover(&s, &a.m.l.grid, &shapes[*k].1), false).and_then(|r| a.grade(&s, &r)).map_or(f64::NEG_INFINITY, |g| g.1));
            self.owe(&a);
            order.sort_by(|a, b| got[*b].total_cmp(&got[*a]));
        }
        order.truncate(keep);
        let mut out: Vec<(String, Vec<u32>, (bool, f64))> = each(&order, |k| {
            let cells = fill(site, |i| -shapes[*k].1(g.center(i)), f64::NEG_INFINITY);
            let mut share = vec![0.0; g.count()];
            cells.iter().for_each(|i| share[*i as usize] = 1.0);
            let s = self.placed(site, share, false).and_then(|r| self.grade(site, &r)).ok()?;
            Some((shapes[*k].0.clone(), cells, s))
        })
        .into_iter()
        .flatten()
        .collect();
        out.sort_by(|a, b| b.2 .1.total_cmp(&a.2 .1));
        Ok(out)
    }

    /// Each shape as a distance: the cells nearest to it are filled first.
    fn shapes(&self, site: &Site) -> Vec<(String, Rank)> {
        let g = &self.m.l.grid;
        let (dims, size) = (g.dims, g.size);
        let mut out: Vec<(String, Rank)> = vec![];
        let ends = [["the left", "the right"], ["the bottom", "the top"], ["the front", "the back"]];
        let counts: &[usize] = if dims == 3 { &[2, 4, 8] } else { &[1, 2, 3, 4, 6, 8, 10, 12, 16] };
        for d in 0..dims {
            for k in counts.iter().copied().filter(|k| k * 2 <= (size[d] / g.h).round() as usize) {
                let near = move |x: f64| {
                    let w = size[d] / k as f64;
                    ((x / w).rem_euclid(1.0) - 0.5).abs() * w
                };
                let noun = format!("{k} straight {}{}", if dims == 3 { "plate" } else { "bar" }, if k == 1 { "" } else { "s" });
                if dims == 1 {
                    out.push((noun, Box::new(move |c| near(c[0]))));
                    continue;
                }
                out.push((format!("{noun} right across"), Box::new(move |c| near(c[d]))));
                for e in (0..dims).filter(|e| *e != d) {
                    for (hi, reach) in [(false, 0.8), (true, 0.8), (false, 0.65), (true, 0.65)] {
                        out.push((format!("{noun} from {}, {:.0}% of the way", ends[e][hi as usize], reach * 100.0), Box::new(move |c| {
                            let along = if hi { size[e] - c[e] } else { c[e] };
                            near(c[d]) + if along > reach * size[e] { size[d] } else { 0.0 }
                        })));
                    }
                }
            }
            for hi in [false, true] {
                out.push((format!("all of it along {}", ends[d][hi as usize]), Box::new(move |c| if hi { size[d] - c[d] } else { c[d] })));
            }
        }
        let mid = |cells: &mut dyn Iterator<Item = usize>| {
            let (mut c, mut n) = ([0.0; 3], 0.0);
            cells.for_each(|i| {
                let p = g.center(i);
                (0..3).for_each(|d| c[d] += p[d]);
                n += 1.0;
            });
            c.map(|v| v / f64::max(n, 1.0))
        };
        let far = |a: [f64; 3], b: [f64; 3]| (0..3).map(|d| (a[d] - b[d]).powi(2)).sum::<f64>().sqrt();
        let c = mid(&mut (0..g.count()).filter(|i| site.free[*i]));
        out.push(("one block in the middle".into(), Box::new(move |x| far(x, c))));
        if !site.zone.is_empty() {
            let c = mid(&mut site.zone.iter().copied());
            out.push(("a ring around the place that matters".into(), Box::new(move |x| far(x, c))));
        }
        out
    }

    // ---- growing a design ---------------------------------------------------------------------

    /// Grows designs from an even spread and from the best plain shape.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn grow(&self, site: &Site, fi: usize, within: Option<&Shape>, budget: f64, objective: Option<&Objective>, goals: &[Goal], plain: Option<(&[u32], f64)>) -> Res<Vec<(&'static str, Vec<u32>)>> {
        let n = self.m.l.grid.count();
        let even = (budget * site.land / (0..n).filter(|i| site.free[*i]).map(|i| site.area[i]).sum::<f64>().max(1e-300)).min(1.0);
        let coarse = self.on_cells(0.5).and_then(|a| {
            let r = Run::new(&a.m, &a.p, Opts::default()).ok()?;
            let s = a.site(fi, site.slot, site.to, within, budget, objective, goals, &r).ok()?;
            Some((a, s))
        });
        let mut me = self.at(self.p.clone());
        me.loose = 100.0;
        // The two starts have nothing to do with each other, so they can go side by side.
        let grown = each(&[false, true], |from_plain| -> Res<Option<(&'static str, Vec<u32>)>> {
            if *from_plain {
                let Some((p, _)) = plain else { return Ok(None) };
                // Soft enough that bars can still branch, shift or go.
                let mut x = vec![0.1; n];
                p.iter().for_each(|i| x[*i as usize] = 0.6);
                let d = me.improve(site, x, 20, (0.2, 1.0), 1.2, &|k| 0.6 + 0.27 * k)?;
                return Ok(Some(("grown from a plain shape", fill(site, |i| d[i], 0.3))));
            }
            let d = match &coarse {
                Some((a, s)) => {
                    let mut a = a.at(a.p.clone());
                    a.loose = 100.0;
                    let small = a.improve(s, vec![even; s.free.len()], 28, (0.0, 1.0), 1.5, &|k| 0.6 + 0.12 * k)?;
                    self.owe(&a);
                    let first: Vec<f64> = parents(&self.m.l.grid, &a.m.l.grid).into_iter().map(|p| small[p]).collect();
                    // If it is far behind a plain shape by now, finishing it is a waste.
                    if let Some((_, score)) = plain {
                        let grade = |x: Vec<f64>| me.placed(site, x, false).and_then(|r| me.grade(site, &r)).map_or(f64::NEG_INFINITY, |g| g.1);
                        let mut on = vec![0.0; n];
                        fill(site, |i| first[i], 0.3).iter().for_each(|i| on[*i as usize] = 1.0);
                        if grade(on) < score - 0.2 * (score - grade(vec![0.0; n])).abs() {
                            return Ok(None);
                        }
                    }
                    me.improve(site, first, 14, (0.6, 1.0), 1.2, &|k| 0.72 + 0.15 * k)?
                }
                None => me.improve(site, vec![even; n], 40, (0.0, 1.0), 1.5, &|k| 0.6 + 0.27 * k)?,
            };
            Ok(Some(("grown from an even spread", fill(site, |i| d[i], 0.3))))
        });
        self.owe(&me);
        grown.into_iter().filter_map(|g| g.transpose()).collect()
    }

    /// Optimality criteria on blurred, projected densities. `ripe` runs from 0 (soft shapes) to
    /// 1 (nearly black and white); `blur_to` is how far densities are blurred, in cells. Returns the density each cell ends up with.
    fn improve(&self, s: &Site, mut x: Vec<f64>, rounds: usize, ripe: (f64, f64), blur_to: f64, done: &dyn Fn(f64) -> f64) -> Res<Vec<f64>> {
        let g = &self.m.l.grid;
        let n = g.count();
        let blur: Vec<Vec<(u32, f64)>> = (0..n)
            .map(|i| {
                if !s.free[i] {
                    return vec![];
                }
                let (c, reach) = (g.center(i), blur_to * g.h);
                let mut seen = vec![i];
                geometry::beside(g, i, &mut |a| {
                    seen.push(a);
                    geometry::beside(g, a, &mut |b| seen.push(b));
                });
                seen.sort_unstable();
                seen.dedup();
                let w: Vec<(u32, f64)> = seen.into_iter().filter(|j| s.free[*j]).filter_map(|j| {
                    let q = g.center(j);
                    let d = (0..3).map(|k| {
                        let d = (q[k] - c[k]).abs();
                        if g.wrap[k] { d.min(g.size[k] - d) } else { d }.powi(2)
                    }).sum::<f64>().sqrt();
                    (d < reach).then_some((j as u32, (reach - d) * s.area[j]))
                }).collect();
                let all: f64 = w.iter().map(|w| w.1).sum();
                w.into_iter().map(|(j, w)| (j, w / all)).collect()
            })
            .collect();
        let soft = |x: &[f64]| -> Vec<f64> { blur.iter().map(|w| w.iter().map(|(j, w)| w * x[*j as usize]).sum()).collect() };
        let limit = s.budget * s.land;
        let mut shown = soft(&x);
        for k in 0..rounds {
            let t = ripe.0 + (ripe.1 - ripe.0) * k as f64 / (rounds - 1).max(1) as f64;
            // Half-filled cells are made ever poorer value, and the edge ever sharper.
            let (power, sharp) = (1.0 + 2.0 * (t * 1.6).min(1.0), if t < 0.4 { 1.0 } else { maths::pow(2.0, (t - 0.4) / 0.6 * 4.0) });
            let press = |v: f64| (maths::tanh(sharp * 0.5) + maths::tanh(sharp * (v - 0.5))) / (2.0 * maths::tanh(sharp * 0.5));
            let slope = |v: f64| sharp * (1.0 - maths::tanh(sharp * (v - 0.5)).powi(2)) / (2.0 * maths::tanh(sharp * 0.5));
            self.step("Growing a shape", done(k as f64 / rounds as f64))?;
            let v = soft(&x);
            let mut r = self.placed(s, v.iter().map(|v| maths::pow(press(*v), power)).collect(), true)?;
            let mut leaves: Vec<(Leaf, f64)> = vec![];
            let mut missed = false;
            for gl in s.goals {
                let m = self.margin(gl, &r, &self.p)?;
                if m.0 < 0.0 {
                    leaves = join(&leaves, 1.0, &m.1, 1.0);
                    missed = true;
                }
            }
            if !missed {
                leaves = match s.objective {
                    Some(Objective::Minimize(e, _)) => join(&self.value(e, &r, &self.p)?.1, -1.0, &[], 0.0),
                    Some(Objective::Maximize(e, _)) => self.value(e, &r, &self.p)?.1,
                    None => vec![],
                };
            }
            let b = self.slopes_of(&leaves, &mut r, false)?;
            drop(r);
            let (mut gain, mut cost) = (vec![0.0; n], vec![0.0; n]);
            for i in (0..n).filter(|i| s.free[*i]) {
                let q = press(v[i]).max(1e-3);
                let dg = b.start[s.slot][i] * (s.to - s.start[i]) * power * maths::pow(q, power - 1.0) * slope(v[i]);
                for (j, w) in &blur[i] {
                    gain[*j as usize] += w * dg;
                    cost[*j as usize] += w * s.area[i] * slope(v[i]);
                }
            }
            let most = gain.iter().copied().fold(0.0, f64::max);
            if most <= 0.0 {
                break;
            }
            let next = |price: f64| -> Vec<f64> {
                (0..n).map(|i| if !s.free[i] { 0.0 } else {
                    let f = (gain[i].max(0.0) / (price * cost[i]).max(1e-300)).sqrt();
                    (x[i].max(1e-3) * f).clamp(x[i] - 0.2, x[i] + 0.2).clamp(0.0, 1.0)
                }).collect()
            };
            let used = |x: &[f64]| soft(x).iter().zip(&s.area).map(|(v, a)| press(*v) * a).sum::<f64>();
            let top = most / cost.iter().copied().filter(|c| *c > 0.0).fold(f64::INFINITY, f64::min) * 1e6;
            let (mut lo, mut hi) = (top * 1e-24, top);
            for _ in 0..60 {
                let mid = (lo * hi).sqrt();
                if used(&next(mid)) > limit {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            x = next(hi);
            shown = soft(&x);
        }
        Ok(shown)
    }

    /// The same cells on a finer grid, as something to start a run with.
    pub(crate) fn carried(&self, onto: &Asker, slot: usize, to: f64, cells: &[u32]) -> Arc<Placed> {
        let up = parents(&onto.m.l.grid, &self.m.l.grid);
        let mut on = vec![false; self.m.l.grid.count()];
        cells.iter().for_each(|i| on[*i as usize] = true);
        Arc::new(Placed { slot, share: up.iter().map(|p| f64::from(on[*p])).collect(), value: vec![to; up.len()] })
    }
}

/// For each cell of one grid, the cell of a coarser grid that its centre lies in.
fn parents(fine: &crate::grid::Grid, coarse: &crate::grid::Grid) -> Vec<usize> {
    if let Some(c) = &coarse.cells {
        return (0..fine.count())
            .map(|i| {
                let p = fine.center(i);
                (0..c.x.len()).min_by(|a, b| ((c.x[*a] - p[0]).powi(2) + (c.y[*a] - p[1]).powi(2)).total_cmp(&((c.x[*b] - p[0]).powi(2) + (c.y[*b] - p[1]).powi(2)))).unwrap()
            })
            .collect();
    }
    (0..fine.count())
        .map(|i| {
            let p = fine.center(i);
            let at = |d: usize| if d < coarse.dims { ((p[d] / coarse.h) as usize).min(coarse.n[d] - 1) } else { 0 };
            at(0) + coarse.n[0] * (at(1) + coarse.n[1] * at(2))
        })
        .collect()
}

/// Fills the cells with the highest worth until the budget is spent.
fn fill(s: &Site, worth: impl Fn(usize) -> f64, least: f64) -> Vec<u32> {
    let mut order: Vec<(f64, usize)> = (0..s.free.len()).filter(|i| s.free[*i]).map(|i| (worth(i), i)).filter(|w| w.0 >= least).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut used, mut out) = (0.0, vec![]);
    for (_, i) in order {
        if used + s.area[i] > s.budget * s.land * (1.0 + 1e-9) {
            break;
        }
        used += s.area[i];
        out.push(i as u32);
    }
    out
}

/// How much of each cell a shape covers, thickened until it uses up the budget. Bars thinner
/// than a cell still count for what they are.
fn cover(s: &Site, g: &crate::grid::Grid, rank: &Rank) -> Vec<f64> {
    let d: Vec<f64> = (0..s.free.len()).map(|i| if s.free[i] { rank(g.center(i)) } else { f64::INFINITY }).collect();
    let share = |t: f64| -> Vec<f64> { d.iter().map(|d| ((t - d) / g.h + 0.5).clamp(0.0, 1.0)).collect() };
    let (mut lo, mut hi) = (-g.h, 2.0 * g.size.iter().sum::<f64>());
    for _ in 0..50 {
        let mid = 0.5 * (lo + hi);
        if share(mid).iter().zip(&s.area).map(|(s, a)| s * a).sum::<f64>() > s.budget * s.land {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    share(lo)
}

