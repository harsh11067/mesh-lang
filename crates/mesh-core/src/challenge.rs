//! Trying to break an answer before anyone relies on it.
//!
//! None of the checks here is new; they are what a careful modeller does by hand and what
//! someone in a hurry leaves out: solve it again on finer cells and with shorter steps, and see
//! whether the conclusion is still the same one. The checks on causes, on rival designs and on
//! searches that came up empty happen while the answer is being made (see [`crate::ask`] and
//! [`crate::design`]), because they can change it.

use crate::ask::*;
use crate::ast::*;
use crate::diag::Res;
use crate::model::*;
use crate::report::{num, sig};
use std::sync::{atomic::Ordering, Arc};

/// How much the default checks may cost, in answers.
pub const USUAL: f64 = 3.0;
/// Everything there is, whatever it costs.
pub const ALL: f64 = 1e9;
/// Work that is always allowed: a second or so.
const SMALL: f64 = 5e8;
/// Where checks stop being quick. Beyond it they may at most double the wait.
const QUICK: f64 = 8e9;
/// What it may cost to check advice that a check itself gives: a few seconds.
const ADVICE: f64 = 8e9;

/// What a second look has to say.
struct Second {
    fate: Fate,
    text: String,
}

impl<'a> Asker<'a> {
    /// Asks, and then does its best to break the answer.
    pub fn ask_hard(&self, q: &Question, effort: f64) -> Res<Answer> {
        let mut a = self.ask(q)?;
        self.challenge(q, &mut a, effort)?;
        Ok(a)
    }

    /// What the answer cost, so that it can be challenged later by a new asker.
    pub fn cost(&self) -> (usize, u64) {
        (self.runs.load(Ordering::Relaxed), self.work.load(Ordering::Relaxed))
    }
    pub fn resume(&self, cost: (usize, u64)) {
        self.runs.store(cost.0, Ordering::Relaxed);
        self.work.store(cost.1, Ordering::Relaxed);
    }

    /// Adds to an answer what came of trying to break it. `effort` caps the cost, as a multiple
    /// of what the answer itself took.
    pub fn challenge(&self, q: &Question, a: &mut Answer, effort: f64) -> Res<()> {
        let cost = self.work.load(Ordering::Relaxed) as f64;
        let worth = if effort >= ALL { f64::INFINITY } else { (cost * effort).min(cost.max(QUICK)).max(SMALL) };
        if matches!(q.ask, Ask::CompareParam { .. } | Ask::CompareScenarios { .. } | Ask::Budget { .. }) {
            return Ok(());
        }
        if a.undecided {
            // Running a blind search again on other cells would only look like evidence.
            return Ok(());
        }
        // Someone may have been told that nothing needs to change; there is nothing to refine.
        let before = self.runs.load(Ordering::Relaxed);
        let each_run = self.work.load(Ordering::Relaxed) as f64 / before.max(1) as f64;
        self.step("Trying shorter steps", 0.1)?;
        let mut quick = self.at(self.p.clone());
        quick.fine = 2.0;
        quick.spare = worth.max(ADVICE);
        if self.m.c.prog.run.steady {
            a.trial.push(Check { name: "Shorter steps", fate: Fate::Held, text: "Not needed: this world is solved for where it settles, not stepped there.".into() });
        } else {
            self.look_again(q, a, &quick, "Shorter steps", "With steps half as long")?;
        }
        self.owe(&quick);
        self.step("Trying smaller cells", 0.4)?;
        let cells = self.m.per_step();
        let mut done = false;
        if let Some(mut fine) = self.on_cells(2.0) {
            let n = fine.m.per_step();
            fine.spare = worth.max(ADVICE);
            fine.most = (worth / n / runs_needed(q)).clamp(2.0, 1e9) as usize;
            // Not worth starting if even as many steps as before would cost too much.
            if each_run / cells * n * runs_needed(q) <= worth {
                done = self.look_again(q, a, &fine, "Smaller cells", "On cells half the size")?;
            }
            self.owe(&fine);
        }
        if !done {
            let coarse = self.on_cells(0.5);
            let n = a.trial.len();
            let found = match &coarse {
                Some(c) => self.look_again(q, a, c, "Larger cells", "On cells twice the size")?,
                None => false,
            };
            if let Some(c) = &coarse {
                self.owe(c);
            }
            // Coarse cells may break an answer that is sound, so they can only speak for it.
            if found && a.trial[n].fate == Fate::Broke {
                a.trial[n].fate = Fate::Open;
                a.trial[n].text += " Larger cells can blur what matters, so this settles nothing. Smaller ones would cost much more than the answer did: ask for the full challenge to run them.";
            } else if !found {
                a.trial.push(Check { name: "Smaller cells", fate: Fate::Open, text: "Too costly to do unasked. Ask for the full challenge to run it.".into() });
            }
        }
        if effort >= ALL {
            self.step("Measuring how fast the error shrinks", 0.8)?;
            if let Some(c) = self.order(q)? {
                a.trial.push(c);
            }
        }
        a.runs += self.runs.load(Ordering::Relaxed) - before;
        self.step("Writing it down", 1.0)
    }

    /// Puts one answer to one other version of the world. False if that couldn't be run.
    fn look_again(&self, q: &Question, a: &mut Answer, other: &Asker, name: &'static str, how: &str) -> Res<bool> {
        let s = match &q.ask {
            Ask::Why { q } => self.again_why(q, a, other, how),
            Ask::WhyNot { goal } => self.again_goals(std::slice::from_ref(goal), a, other, how),
            Ask::Expect { goals } => self.again_goals(goals, a, other, how),
            Ask::When { goal } => self.again_when(goal, other, how),
            Ask::HowSure { q } => self.again_sure(q, a, other, how),
            Ask::Find { params, goals, .. } if goals.iter().any(|g| matches!(g, Goal::Fits { .. })) => {
                let ids: Vec<usize> = params.iter().map(|p| self.param(&p.0)).collect();
                self.again_fit(&ids, goals, q, a, other, how)
            }
            Ask::Find { objective, goals, .. } => self.again_find(objective.as_ref(), goals, a, other, how),
            Ask::FindWhere { field, value, objective, goals, .. } => self.again_where(field, value, objective.as_ref(), goals, a, other, how),
            _ => return Ok(false),
        };
        match s {
            Ok(Some(s)) => {
                a.trial.push(Check { name, fate: s.fate, text: s.text });
                Ok(true)
            }
            Ok(None) => Ok(false),
            // Stopped by the person asking, or it could not be run in this form.
            Err(d) if d.msg == "Stopped." => Err(d),
            Err(_) => Ok(false),
        }
    }

    fn again_why(&self, q: &Expr, a: &Answer, other: &Asker, how: &str) -> Res<Option<Second>> {
        let u = self.unit_of(q);
        let v = self.number(q, &self.plain(&self.p)?)?;
        let Some(Part::Bars { bars, .. }) = a.parts.iter().find(|p| matches!(p, Part::Bars { .. })) else {
            let w = other.number(q, &other.plain(&other.p)?)?;
            let ok = (w - v).abs() <= 0.05 * v.abs().max(1e-300);
            return Ok(Some(Second { fate: if ok { Fate::Held } else { Fate::Broke }, text: format!("{how} it is {}.", changed(&u.say(v), &u.say(w))) }));
        };
        // The leading cause each way, and the runner-up that might overtake it.
        let mut pick: Vec<&Bar> = vec![];
        for up in [true, false] {
            pick.extend(bars.iter().filter(|b| (b.change < 0.0) == up).take(2));
        }
        let mut sets: Vec<Vec<f64>> = vec![other.p.clone()];
        for b in &pick {
            let mut p = other.p.clone();
            p[other.m.l.terms[b.term].sw] = 0.0;
            sets.push(p);
        }
        let got: Vec<f64> = each(&sets, |p| other.plain(p).and_then(|r| other.number(q, &r))).into_iter().collect::<Res<_>>()?;
        let w = got[0];
        let change = |k: usize| (got[k + 1] - w) / u.factor;
        let biggest = pick.iter().map(|b| b.change.abs()).fold(1e-300, f64::max);
        let moved = ((w - v) / u.factor).abs();
        let mut bad = None;
        for up in [true, false] {
            let same: Vec<usize> = (0..pick.len()).filter(|k| (pick[*k].change < 0.0) == up).collect();
            if let Some(k) = same.first() {
                if (change(*k) < 0.0) != up && change(*k).abs() > 0.02 * biggest {
                    bad = Some(format!("\"{}\" pushes the other way", pick[*k].label));
                } else if let Some(j) = same.get(1).filter(|j| change(**j).abs() > 1.05 * change(*k).abs() && change(**j).abs() > 0.05 * biggest) {
                    bad = Some(format!("\"{}\" matters more than \"{}\"", pick[*j].label, pick[*k].label));
                }
            }
        }
        let said = format!("{how} it is {}", changed(&u.say(v), &u.say(w)));
        Ok(Some(match bad {
            Some(b) => Second { fate: Fate::Broke, text: format!("{said}, and {b}. The order of the causes can't be trusted at this resolution.") },
            None if moved > 0.1 * biggest => Second { fate: Fate::Broke, text: format!("{said}. The same causes lead, but the number moved by a tenth or more of what they do, so it needs a finer world.") },
            None if moved > 0.05 * biggest || moved > 0.01 * biggest && moved > 0.2 * u.show(v).abs() => Second { fate: Fate::Close, text: format!("{said}. The same causes lead, but don't quote the number itself to more digits than that.") },
            None => Second { fate: Fate::Held, text: format!("{said}, and the same causes lead.") },
        }))
    }

    fn again_goals(&self, goals: &[Goal], a: &Answer, other: &Asker, how: &str) -> Res<Option<Second>> {
        let (r, s) = (self.plain(&self.p)?, other.plain(&other.p)?);
        let mut ok = true;
        let mut said = vec![];
        for g in goals {
            let Goal::Cmp { a, .. } = g else { return Ok(None) };
            ok &= other.margin(g, &s, &other.p)?.0 >= 0.0;
            let u = self.unit_of(a);
            let t = format!("{} is {}", self.said(a), changed(&u.say(self.number(a, &r)?), &u.say(other.number(a, &s)?)));
            if !said.contains(&t) {
                said.push(t);
            }
        }
        let same = Some(ok) == a.ok;
        Ok(Some(Second { fate: if same { Fate::Held } else { Fate::Broke }, text: format!("{how}, {}. {}", said.join(" and "), if same { "The answer is the same." } else { "That turns the answer around: it is too close to call at this resolution." }) }))
    }

    fn again_when(&self, goal: &Goal, other: &Asker, how: &str) -> Res<Option<Second>> {
        let (a, b) = (self.crossings(goal)?, other.crossings(goal)?);
        let end = self.m.c.prog.run.duration;
        if a.len() != b.len() {
            return Ok(Some(Second { fate: Fate::Broke, text: format!("{how} it happens {} instead of {}.", times(b.len()), times(a.len())) }));
        }
        let worst = a.iter().zip(&b).flat_map(|(a, b)| [(a.0, b.0), (a.1, b.1)]).max_by(|x, y| (x.0 - x.1).abs().total_cmp(&(y.0 - y.1).abs()));
        Ok(Some(match worst {
            None => Second { fate: Fate::Held, text: format!("{how} it still never happens.") },
            Some((x, y)) if (x - y).abs() <= 1e-9 * end => Second { fate: Fate::Held, text: format!("{how} nothing changes.") },
            Some((x, y)) => Second { fate: if (x - y).abs() <= 0.005 * end { Fate::Held } else if (x - y).abs() <= 0.02 * end { Fate::Close } else { Fate::Broke }, text: format!("{how} the moment moves from {} to {}.", self.time(x), self.time(y)) },
        }))
    }

    fn crossings(&self, goal: &Goal) -> Res<Vec<(f64, f64)>> {
        let r = self.plain(&self.p)?;
        self.spans(goal, &r)
    }

    fn again_sure(&self, q: &Expr, a: &Answer, other: &Asker, how: &str) -> Res<Option<Second>> {
        let u = self.unit_of(q);
        let (v, w) = (self.number(q, &self.plain(&self.p)?)?, other.number(q, &other.plain(&other.p)?)?);
        let sd = a.errors.first().copied().unwrap_or(0.0);
        let ok = (v - w).abs() <= sd;
        Ok(Some(Second { fate: if !ok { Fate::Broke } else if (v - w).abs() > 0.5 * sd { Fate::Close } else { Fate::Held }, text: format!("{how} it is {}, {} the spread given above.", changed(&u.say(v), &u.say(w)), if ok { "within" } else { "which is more than" }) }))
    }

    fn again_fit(&self, ids: &[usize], goals: &[Goal], q: &Question, a: &Answer, other: &Asker, how: &str) -> Res<Option<Second>> {
        let Some(found) = &a.found else { return Ok(None) };
        let close: Vec<f64> = found.iter().map(|f| f.1).collect();
        let tight = other.tight();
        let b = tight.fit_from(ids, goals, q.span, Some(&close));
        other.owe(&tight);
        let b = b?;
        let Some(new) = b.found else { return Ok(None) };
        let prog = &self.m.c.prog;
        let mut said = vec![];
        let (mut fate, mut over) = (Fate::Held, false);
        for ((i, x), ((_, y), se)) in found.iter().zip(new.iter().zip(&a.errors)) {
            let unit = prog.params[*i].unit.clone().unwrap_or_else(crate::units::Unit::none);
            let (moved, size) = ((y - x).abs(), (prog.params[*i].hi - prog.params[*i].lo).min(x.abs().max(1e-300)));
            // Perfect data gives an error bar of nothing, and then any rounding would exceed it.
            if moved > *se && moved > 1e-3 * size {
                fate = Fate::Broke;
            }
            over |= moved > *se && moved > 1e-9 * size;
            said.push(if moved <= 1e-9 * size { format!("{} stays put", prog.params[*i].name) } else { format!("{} moves by {} (its error bar is {})", prog.params[*i].name, sig(moved / unit.factor, 2), sig(se / unit.factor, 2)) });
        }
        Ok(Some(Second { fate, text: format!("Fitted again {}, {}.{}", how.to_lowercase(), said.join(" and "), if fate == Fate::Broke { " That is more than the data allows for, so the constant above carries an error of the solver's own." } else if over { " The data is so clean that the solver's own error is the larger one, though still far too small to matter." } else { "" }) }))
    }

    fn again_find(&self, objective: Option<&Objective>, goals: &[Goal], a: &mut Answer, other: &Asker, how: &str) -> Res<Option<Second>> {
        let Some(found) = a.found.clone() else {
            return self.again_goals(goals, a, other, how).map(|s| s.filter(|_| objective.is_none()));
        };
        let prog = &self.m.c.prog;
        let with = |base: &[f64], v: &[(usize, f64)]| {
            let mut p = base.to_vec();
            v.iter().for_each(|(i, x)| p[*i] = *x);
            p
        };
        let p = with(&other.p, &found);
        let r = other.plain(&p)?;
        let (before, after) = (self.plain(&self.p)?, self.plain(&with(&self.p, &found))?);
        let worst = |k: &Asker, r: &Run| -> Res<f64> { goals.iter().try_fold(f64::INFINITY, |w, g| k.margin(g, r, r.p()).map(|m| w.min(m.0))) };
        if a.ok == Some(false) {
            let ok = worst(other, &r)? >= 0.0;
            return Ok(Some(Second { fate: if ok { Fate::Broke } else { Fate::Held }, text: format!("{how} the closest design {}.", if ok { "does reach the goal" } else { "still falls short" }) }));
        }
        // How far the goals got from where they were: what a miss is measured against.
        let mut miss = 0.0f64;
        let mut gone_most = 1e-300f64;
        let mut said = vec![];
        for g in goals {
            let Goal::Cmp { a, text, .. } = g else { continue };
            let gone = (self.number(a, &after)? - self.number(a, &before)?).abs().max(1e-3 * self.number(a, &after)?.abs()).max(1e-300);
            let short = -other.margin(g, &r, &p)?.0;
            miss = miss.max(short / gone);
            gone_most = gone_most.max(gone);
            let u = self.unit_of(a);
            let t = format!("{} is {}", self.said(a), u.say(other.number(a, &r)?));
            if !said.contains(&t) && !text.is_empty() {
                said.push(t);
            }
        }
        let mut better = false;
        if let Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) = objective {
            let u = self.unit_of(e);
            let s = if matches!(objective, Some(Objective::Minimize(..))) { 1.0 } else { -1.0 };
            let f = |r: &Run| other.number(e, r).map(|v| v * s);
            let here = f(&r)?;
            said.push(format!("{} is {}", self.said(e), u.say(here * s)));
            // Would a step to either side now do clearly better?
            let gain = (f(&other.plain(&other.p)?)? - here).abs();
            let mut near = vec![];
            for (i, x) in &found {
                let w = 0.05 * (prog.params[*i].hi - prog.params[*i].lo);
                near.extend([-w, w].map(|d| {
                    let mut q = p.clone();
                    q[*i] = (x + d).clamp(prog.params[*i].lo, prog.params[*i].hi);
                    q
                }));
            }
            let got = each(&near, |q| other.plain(q).ok().and_then(|r| Some((worst(other, &r).ok()?, f(&r).ok()?))));
            better = got.into_iter().flatten().any(|(w, v)| (w >= 0.0 || goals.is_empty()) && v < here - 0.05 * gain.max(0.01 * here.abs()));
        }
        let said = format!("{how}, {}", said.join(" and "));
        if better {
            return Ok(Some(Second { fate: Fate::Broke, text: format!("{said}, and a design close by does better there.") }));
        }
        if miss <= 1e-3 {
            return Ok(Some(Second { fate: Fate::Held, text: format!("{said}, so it still works{}.", if miss > 0.0 { ", to within a thousandth of the way it had to go" } else { "" }) }));
        }
        // A goal just met on one grid is just missed on another. For one parameter, say by how
        // much the answer itself has to move.
        let mut tip = String::new();
        let mut lost = false;
        if let ([(i, x)], None) = (found.as_slice(), objective) {
            let q = &prog.params[*i];
            let now = self.p[*i];
            let (mut x0, mut y0) = (*x, worst(other, &r)?);
            let mut x1 = (x + (x - now) * 0.05).clamp(q.lo, q.hi);
            let mut fixed = None;
            for _ in 0..4 {
                let y1 = worst(other, &other.plain(&with(&other.p, &[(*i, x1)]))?)?;
                if y1 >= 0.0 {
                    fixed = Some(x1);
                    if y1 < 0.02 * (y1 - y0).abs().max(1e-300) {
                        break;
                    }
                }
                let next = x1 - y1 * (x1 - x0) / (y1 - y0);
                if !next.is_finite() || (next - x1).abs() < 1e-3 * (x1 - now).abs() {
                    break;
                }
                (x0, y0) = (x1, y1);
                x1 = (next + (next - now).signum() * 1e-3 * (next - now).abs()).clamp(q.lo, q.hi);
            }
            if let Some(v) = fixed {
                let unit = q.unit.clone().unwrap_or_else(crate::units::Unit::none);
                // Advice is an answer too, so it gets the same treatment, one level further on.
                let level = if Arc::ptr_eq(&self.m, &other.m) { "with steps shorter still" } else { "on cells a third of the size" };
                tip = match self.further(other, goals, &with(&self.p, &[(*i, v)]))? {
                    None => format!(" {} = {} would meet it there. That advice has not been checked any further, which would have cost too much.", q.name, unit.say(v)),
                    Some((short, _)) if short <= 1e-3 * gone_most => format!(" {} = {} would meet it there, and still does {level}.", q.name, unit.say(v)),
                    Some((short, seen)) => {
                        lost = short > 0.05 * gone_most;
                        format!(" {} = {} would meet it there, but {level} it no longer does: {seen}. {}", q.name, unit.say(v), if lost { "The answer keeps moving, so don't rely on any of these values." } else { "Leave more room than that." })
                    }
                };
            }
        }
        Ok(Some(if miss <= 0.05 && !lost {
            Second { fate: Fate::Close, text: format!("{said}, just short: {}% of the way it had to go.{tip}", num(miss * 100.0)) }
        } else {
            Second { fate: Fate::Broke, text: format!("{said}, which misses by {}% of the way it had to go.{tip}", num(miss * 100.0)) }
        }))
    }

    /// Tries parameters one level further on than `other` went: smaller cells or shorter steps still.
    /// Says by how much the goals are missed and what they read, or nothing if that costs too much.
    fn further(&self, other: &Asker, goals: &[Goal], p: &[f64]) -> Res<Option<(f64, String)>> {
        let next = if Arc::ptr_eq(&self.m, &other.m) {
            let mut n = self.at(p.to_vec());
            n.fine = 2.0 * other.fine.max(1.0);
            Some(n)
        } else {
            other.on_cells(1.5).map(|mut n| {
                n.p[..self.m.c.prog.params.len()].copy_from_slice(&p[..self.m.c.prog.params.len()]);
                n
            })
        };
        let Some(next) = next else { return Ok(None) };
        self.step("Checking its own advice", 0.7)?;
        let got = next.run(&next.p, Opts { cap: other.spare, ..Default::default() });
        other.owe(&next);
        let Ok(r) = got else { return Ok(None) };
        let (mut short, mut said) = (0.0f64, vec![]);
        for g in goals {
            let Goal::Cmp { a, .. } = g else { continue };
            short = short.max(-next.margin(g, &r, &next.p)?.0);
            let t = format!("{} is {}", self.said(a), self.unit_of(a).say(next.number(a, &r)?));
            if !said.contains(&t) {
                said.push(t);
            }
        }
        Ok(Some((short, said.join(" and "))))
    }

    #[allow(clippy::too_many_arguments)]
    fn again_where(&self, field: &str, value: &Expr, objective: Option<&Objective>, goals: &[Goal], a: &Answer, other: &Asker, how: &str) -> Res<Option<Second>> {
        let Some(place) = a.place.as_ref().filter(|p| !p.cells.is_empty()) else { return Ok(None) };
        let m = &self.m;
        let f = m.c.prog.fields.iter().position(|f| f.name == field).unwrap();
        let slot = m.l.slots.iter().position(|s| s.field == f && !s.velocity).unwrap();
        let Some(to) = crate::check::constant(value, &m.c.syms, &m.c.prog.lets, &self.p) else { return Ok(None) };
        let run = |cells: &[u32]| other.run(&other.p, Opts { place: Some(self.carried(other, slot, to, cells)), ..Default::default() });
        let r = run(&place.cells)?;
        if let Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) = objective {
            let u = self.unit_of(e);
            let s = if matches!(objective, Some(Objective::Minimize(..))) { 1.0 } else { -1.0 };
            let ours = other.number(e, &r)?;
            let none = other.number(e, &other.plain(&other.p)?)?;
            let mut text = format!("The same shape {} gives {}; nothing at all gives {}", how.to_lowercase(), u.say(ours), u.say(none));
            let mut ok = s * ours < s * none;
            if let Some((name, cells)) = a.designs.first().filter(|d| d.1 != place.cells) {
                let plain = other.number(e, &run(cells)?)?;
                text += &format!(", and {name} {}", u.say(plain));
                ok &= s * ours <= s * plain;
            }
            return Ok(Some(Second { fate: if ok { Fate::Held } else { Fate::Broke }, text: format!("{text}. {}", if ok { "It still wins." } else { "It no longer wins." }) }));
        }
        let mut worst = f64::INFINITY;
        let mut said = vec![];
        for g in goals {
            let Goal::Cmp { a, .. } = g else { continue };
            let gone = (other.number(a, &r)? - self.number(a, &self.plain(&self.p)?)?).abs().max(1e-300);
            worst = worst.min(other.margin(g, &r, &other.p)?.0 / gone);
            said.push(format!("{} is {}", self.said(a), self.unit_of(a).say(other.number(a, &r)?)));
        }
        let holds = worst >= 0.0;
        let text = format!("{how}, {}", said.join(" and "));
        Ok(Some(match (a.ok == Some(true), holds) {
            (true, true) => Second { fate: Fate::Held, text: format!("{text}, so it still works.") },
            (true, false) if worst > -0.05 => Second { fate: Fate::Close, text: format!("{text}, just short: {}% of the way it had to go. Allow a little more to be safe.", num(-worst * 100.0)) },
            (true, false) => Second { fate: Fate::Broke, text: format!("{text}, which misses. Ask for more than you need, or use smaller cells.") },
            (false, true) => Second { fate: Fate::Broke, text: format!("{text}, which does reach the goal.") },
            (false, false) => Second { fate: Fate::Held, text: format!("{text}, which still falls short.") },
        }))
    }

    /// Three grids, each twice as fine as the last: how fast the error shrinks, and a bound on
    /// what is left of it (Roache's grid convergence index).
    fn order(&self, q: &Question) -> Res<Option<Check>> {
        let e = match &q.ask {
            Ask::Why { q } | Ask::HowSure { q } => q,
            Ask::WhyNot { goal: Goal::Cmp { a, .. } } => a,
            Ask::Expect { goals } => match goals.first() {
                Some(Goal::Cmp { a, .. }) => a,
                _ => return Ok(None),
            },
            _ => return Ok(None),
        };
        let (Some(c), Some(f)) = (self.on_cells(0.5), self.on_cells(2.0)) else { return Ok(None) };
        let value = |k: &Asker| k.plain(&k.p).and_then(|r| k.number(e, &r));
        let (Ok(v3), Ok(v2), Ok(v1)) = (value(&c), value(self), value(&f)) else { return Ok(None) };
        self.owe(&c);
        self.owe(&f);
        let u = self.unit_of(e);
        let (d1, d2) = (v2 - v1, v3 - v2);
        let shown = format!("From coarse to fine cells it reads {}, {} and {}.", num(u.show(v3)), num(u.show(v2)), u.say(v1));
        if d1 == 0.0 || d1.abs() < 1e-12 * v1.abs() {
            return Ok(Some(Check { name: "How fast the error shrinks", fate: Fate::Held, text: format!("{shown} The cells make no difference.") }));
        }
        let p = (d2 / d1).abs().log2();
        Ok(Some(if d2 * d1 < 0.0 {
            Check { name: "How fast the error shrinks", fate: Fate::Open, text: format!("{shown} That goes back and forth, so no error bound can be drawn from it.") }
        } else if p < 0.5 {
            Check { name: "How fast the error shrinks", fate: Fate::Broke, text: format!("{shown} The steps are not getting clearly smaller, so finer cells may keep moving it.") }
        } else {
            let p2 = p.min(2.0);
            let left = 1.25 * d1.abs() / (2f64.powf(p2) - 1.0) * 2f64.powf(p2);
            Check { name: "How fast the error shrinks", fate: Fate::Held, text: format!("{shown} The error shrinks with order {}, and the cells of this world account for at most about {}.", num((p * 10.0).round() / 10.0), self.show_diff(left, &u)) }
        }))
    }
}

fn changed(was: &str, is: &str) -> String {
    if was == is { format!("still {is}") } else { format!("{is} instead of {was}") }
}

fn times(n: usize) -> String {
    match n {
        0 => "never".into(),
        1 => "once".into(),
        n => format!("{n} times"),
    }
}

/// Runs a second look takes, roughly.
fn runs_needed(q: &Question) -> f64 {
    match &q.ask {
        Ask::Why { .. } => 5.0,
        Ask::Find { .. } => 4.0,
        Ask::FindWhere { .. } => 3.0,
        _ => 1.0,
    }
}

impl Answer {
    /// The verdict in one sentence.
    pub fn verdict(&self) -> Option<(Fate, String)> {
        if self.trial.is_empty() {
            return None;
        }
        let count = |f: Fate| self.trial.iter().filter(|c| c.fate == f).count();
        let tried = self.trial.len() - count(Fate::Open);
        let ways = plural(tried, "way");
        let still = self.ok == Some(false) && (self.found.is_some() || self.place.is_some());
        Some(if self.undecided {
            (Fate::Open, "This is not a no. I had nothing to go by, so I can't tell.".into())
        } else if count(Fate::Broke) > 0 {
            (Fate::Broke, "I tried to break this answer, and it broke.".into())
        } else if tried == 0 {
            (Fate::Open, "I could not put this answer to the test.".into())
        } else if still {
            (Fate::Held, format!("I looked again in {ways} and still found no way. That is a search, not a proof."))
        } else if count(Fate::Close) > 0 {
            let n = count(Fate::Close);
            (Fate::Close, format!("I tried to break this answer in {ways}. {} came close, so leave some room.", if n == 1 && tried == 1 { "It".into() } else if n == 1 { "One".to_string() } else { format!("{n} of them") }))
        } else if count(Fate::Mended) > 0 {
            (Fate::Mended, "My first answer broke. This is the one that replaced it.".into())
        } else {
            (Fate::Held, format!("I tried to break this answer in {ways}, and it held."))
        })
    }
}
