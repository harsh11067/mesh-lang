//! Questions about a world, answered with numbers that can be checked.
//!
//! One rule holds throughout: slopes propose, reruns decide. The backward pass says where to
//! look and how far to go, but every figure in an answer comes from running the world again
//! with that one thing changed.

use crate::maths;
use crate::ast::*;
use crate::check::Sym;
use crate::design::Site;
use crate::diag::{Diag, Res, Span};
use crate::kir::{eval_bin, eval_un, Bi, Un};
use crate::lower::TermKind;
use crate::model::*;
use crate::report::{num, sig};
use crate::units::Unit;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct Bar {
    pub label: String,
    /// Which cause this is, among the terms of the program.
    pub term: usize,
    pub line: usize,
    pub span: Option<Span>,
    /// What the reading would be, and how far that is from what it is.
    pub value: f64,
    pub change: f64,
    /// Length to draw, from -1 to 1.
    pub share: f64,
}

#[derive(Clone, Debug)]
pub struct Series {
    pub name: String,
    pub points: Vec<(f64, f64)>,
    pub dots: bool,
}

#[derive(Clone, Debug)]
pub enum Part {
    Text(String),
    Warning(String),
    /// Values against a base line.
    Bars { title: String, base: f64, unit: String, bars: Vec<Bar> },
    Table { title: String, head: Vec<String>, rows: Vec<Vec<String>> },
    Curve { title: String, x: String, y: String, series: Vec<Series>, limit: Option<f64> },
}

#[derive(Clone, Debug, Default)]
pub struct Answer {
    pub question: String,
    pub headline: String,
    pub parts: Vec<Part>,
    /// Params to change to get what was asked for.
    pub changes: Vec<(String, f64, String)>,
    pub place: Option<Place2>,
    /// Where influence on the reading was, at each sample.
    pub trail: Option<Vec<Vec<f32>>>,
    /// Whether what was asked for holds.
    pub ok: Option<bool>,
    pub runs: usize,
    /// What was done to break this answer, and what came of it.
    pub trial: Vec<Check>,
    /// The parameters found, in SI units, kept so that the answer can be put to the test.
    pub(crate) found: Option<Vec<(usize, f64)>>,
    pub(crate) errors: Vec<f64>,
    pub(crate) designs: Vec<(String, Vec<u32>)>,
    /// The search had nothing to go by, so not finding anything means little.
    pub undecided: bool,
}

/// One attempt to break an answer.
#[derive(Clone, Debug)]
pub struct Check {
    pub name: &'static str,
    pub fate: Fate,
    pub text: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Held,
    /// The first answer broke, and the one given here is what replaced it.
    Mended,
    /// It missed, but only by a little: true at one resolution and just untrue at another.
    Close,
    Broke,
    /// It could not be decided, or would have cost too much.
    Open,
}
impl Fate {
    pub fn word(self) -> &'static str {
        match self {
            Fate::Held => "held",
            Fate::Mended => "mended",
            Fate::Close => "close",
            Fate::Broke => "broke",
            Fate::Open => "open",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Place2 {
    pub field: String,
    pub value: String,
    pub cells: Vec<u32>,
    pub placed: Arc<Vec<(usize, f64)>>,
}

pub type Watcher<'a> = &'a (dyn Fn(&str, f64) -> bool + Sync);

pub struct Asker<'a> {
    pub m: Arc<Model>,
    /// The parameters as they stand now.
    pub p: Vec<f64>,
    pub progress: Watcher<'a>,
    pub(crate) runs: AtomicUsize,
    /// Steps taken by the world as it is: a measure of what a run should cost.
    usual: AtomicUsize,
    /// What all runs so far have cost (see [`Run::work`]).
    pub(crate) work: AtomicU64,
    /// Passed on to every run: shorter steps, looser steps, something put in place, and the
    /// most steps to take.
    pub(crate) fine: f64,
    pub(crate) loose: f64,
    pub(crate) place: Option<Arc<Placed>>,
    pub(crate) most: usize,
    /// How much work a check may still take to look at its own advice.
    pub(crate) spare: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Leaf {
    Read(usize, How),
    Param(usize),
}

pub(crate) type Dual = (f64, Vec<(Leaf, f64)>);

pub(crate) fn join(a: &[(Leaf, f64)], ka: f64, b: &[(Leaf, f64)], kb: f64) -> Vec<(Leaf, f64)> {
    let mut v: Vec<(Leaf, f64)> = a.iter().map(|(l, g)| (l.clone(), g * ka)).collect();
    for (l, g) in b {
        match v.iter_mut().find(|q| &q.0 == l) {
            Some(q) => q.1 += g * kb,
            None => v.push((l.clone(), g * kb)),
        }
    }
    v
}

/// Works through a list, on several threads where there are any.
pub(crate) fn each<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync + Send) -> Vec<R> {
    #[cfg(feature = "parallel")]
    {
        use rayon::prelude::*;
        items.par_iter().with_max_len(1).map(f).collect()
    }
    #[cfg(not(feature = "parallel"))]
    items.iter().map(f).collect()
}

pub(crate) fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}
pub(crate) fn cap(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}

/// What a search came back with.
pub(crate) struct Searched {
    pub best: Tried,
    /// For one parameter, everything tried across its range.
    pub scan: Vec<Tried>,
    pub start: Tried,
    /// Nothing worked, and nothing pointed anywhere either.
    pub flat: bool,
}

/// Whether tries tell a search nothing: they all miss by as good as the same amount. The world
/// as it is misses by 1.
fn flat(tries: &[Tried]) -> bool {
    let mut w: Vec<f64> = tries.iter().map(Tried::worst).filter(|w| w.is_finite()).collect();
    w.sort_by(f64::total_cmp);
    let (Some(lo), Some(hi)) = (w.first(), w.last()) else { return true };
    let mid = w[w.len() / 2];
    let same = w.iter().filter(|x| (**x - mid).abs() <= 1e-3).count();
    *hi < 0.0 && (hi - lo <= 0.02 || same * 10 >= w.len() * 8)
}

/// One evaluation of a design.
#[derive(Clone)]
pub(crate) struct Tried {
    pub x: Vec<f64>,
    pub f: f64,
    /// Each goal's margin, scaled; the goal holds if it is not negative.
    pub c: Vec<f64>,
}
impl Tried {
    pub fn worst(&self) -> f64 {
        self.c.iter().copied().fold(f64::INFINITY, f64::min)
    }
    pub fn ok(&self) -> bool {
        self.worst() >= 0.0
    }
    pub fn merit(&self) -> f64 {
        self.f + 1e3 * self.c.iter().map(|c| (-c).max(0.0)).sum::<f64>()
    }
}

pub(crate) struct Problem<'q> {
    pub params: Vec<usize>,
    pub goals: &'q [Goal],
    pub objective: Option<&'q Objective>,
    pub x0: Vec<f64>,
    pub scale: Vec<f64>,
    pub fscale: f64,
}

impl<'a> Asker<'a> {
    pub fn new(m: Arc<Model>, p: Vec<f64>, progress: Watcher<'a>) -> Asker<'a> {
        Asker { m, p, progress, runs: AtomicUsize::new(0), usual: AtomicUsize::new(0), work: AtomicU64::new(0), fine: 0.0, loose: 0.0, place: None, most: 0, spare: 0.0 }
    }

    pub(crate) fn at(&self, p: Vec<f64>) -> Asker<'a> {
        Asker { fine: self.fine, loose: self.loose, place: self.place.clone(), most: self.most, spare: self.spare, ..Asker::new(self.m.clone(), p, self.progress) }
    }
    /// The same question on cells `by` times smaller.
    pub(crate) fn on_cells(&self, by: f64) -> Option<Asker<'a>> {
        let m = self.m.refined(by)?.ok()?;
        let mut p = m.params();
        let k = self.m.c.prog.params.len();
        p[..k].copy_from_slice(&self.p[..k]);
        Some(Asker::new(m, p, self.progress))
    }
    /// Counts the runs another asker made on this one's behalf.
    pub(crate) fn owe(&self, other: &Asker) {
        self.runs.fetch_add(other.runs.load(Ordering::Relaxed), Ordering::Relaxed);
        self.work.fetch_add(other.work.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    pub(crate) fn step(&self, note: &str, done: f64) -> Res<()> {
        if (self.progress)(note, done.clamp(0.0, 1.0)) {
            return Err(Diag::plain("Stopped."));
        }
        Ok(())
    }

    pub(crate) fn run(&self, p: &[f64], mut opts: Opts) -> Res<Run> {
        self.runs.fetch_add(1, Ordering::Relaxed);
        let usual = self.usual.load(Ordering::Relaxed);
        if usual > 0 {
            opts.most = usual * 40 + 25_000;
        }
        if self.most > 0 {
            opts.most = self.most;
        }
        (opts.fine, opts.loose) = (self.fine, self.loose);
        if opts.place.is_none() {
            opts.place = self.place.clone();
        }
        let r = self.m.run(p, opts)?;
        self.work.fetch_add(r.work() as u64, Ordering::Relaxed);
        self.usual.fetch_max(if usual == 0 { r.steps() } else { 0 }, Ordering::Relaxed);
        Ok(r)
    }
    pub(crate) fn plain(&self, p: &[f64]) -> Res<Run> {
        self.run(p, Opts::default())
    }
    pub(crate) fn tape(&self, p: &[f64]) -> Res<Run> {
        self.run(p, Opts { tape: true, ..Default::default() })
    }

    pub fn ask(&self, q: &Question) -> Res<Answer> {
        self.runs.store(0, Ordering::Relaxed);
        self.work.store(0, Ordering::Relaxed);
        let mut a = match &q.ask {
            Ask::Why { q } => self.why(q)?,
            Ask::WhyNot { goal } => self.why_not(goal)?,
            Ask::When { goal } => self.when(goal)?,
            Ask::Expect { goals } => self.expect(goals)?,
            Ask::Budget { field, .. } => self.budget(field)?,
            Ask::HowSure { q } => self.how_sure(q)?,
            Ask::Find { params, objective, goals } => {
                let ids: Vec<usize> = params.iter().map(|(n, _)| self.param(n)).collect();
                if goals.iter().any(|g| matches!(g, Goal::Fits { .. })) {
                    self.fit(&ids, goals, q.span)?
                } else {
                    self.find(&ids, objective.as_ref(), goals)?
                }
            }
            Ask::FindWhere { field, value, within, budget, objective, goals, .. } => self.find_where(field, value, within.as_ref(), *budget, objective.as_ref(), goals)?,
            Ask::CompareParam { param, sweep, then, .. } => self.compare_param(self.param(param), sweep, then.as_deref())?,
            Ask::CompareScenarios { names, then } => self.compare_scenarios(names, then.as_deref())?,
        };
        a.question = q.text.clone();
        a.runs = self.runs.load(Ordering::Relaxed).max(a.runs);
        Ok(a)
    }

    // ---- names, values and units -------------------------------------------------

    pub(crate) fn param(&self, n: &str) -> usize {
        self.m.c.prog.params.iter().position(|p| p.name == n).expect("checked")
    }
    pub(crate) fn unit_of(&self, e: &Expr) -> Unit {
        let c = &self.m.c;
        match &e.k {
            EK::Name(n, 0) | EK::Reading(n, _) => match c.syms.get(n) {
                Some(Sym::Watch(i)) => c.watch_units[*i].clone(),
                Some(Sym::Param(i)) => c.prog.params[*i].unit.clone().unwrap_or_else(Unit::none),
                Some(Sym::Let(i)) => self.unit_of(&c.prog.lets[*i].e),
                _ => Unit::none(),
            },
            _ => Unit::none(),
        }
    }
    pub(crate) fn show(&self, v: f64, u: &Unit) -> String {
        u.say(v)
    }
    pub(crate) fn show_param(&self, i: usize, v: f64) -> String {
        self.show(v, &self.m.c.prog.params[i].unit.clone().unwrap_or_else(Unit::none))
    }
    /// The name of a reading as part of a sentence.
    pub(crate) fn said(&self, e: &Expr) -> String {
        match &e.k {
            EK::Name(n, 0) if matches!(self.m.c.syms.get(n), Some(Sym::Watch(_))) => {
                if self.m.c.prog.run.steady {
                    n.clone()
                } else if self.m.c.prog.watches.iter().any(|w| &w.name == n && w.tally) {
                    format!("{n} over the whole run")
                } else {
                    format!("{n} at the end")
                }
            }
            EK::Reading(n, How::Highest) => format!("the highest {n}"),
            EK::Reading(n, How::Lowest) => format!("the lowest {n}"),
            EK::Reading(n, How::Mean) => format!("the average {n}"),
            EK::Reading(n, How::At(t)) => format!("{n} at {}", self.time(*t)),
            _ => crate::tidy(self.m.c.prog.text(e.span)).to_string().chars().collect(),
        }
    }
    fn time_unit(&self) -> Unit {
        self.m.c.prog.run.unit.clone().unwrap_or(Unit { label: String::new(), ..Unit::none() })
    }
    pub(crate) fn time(&self, t: f64) -> String {
        let u = self.time_unit();
        if u.label.is_empty() {
            format!("t = {}", num(t))
        } else {
            self.show(t, &u)
        }
    }

    pub(crate) fn value(&self, e: &Expr, r: &Run, p: &[f64]) -> Res<Dual> {
        let c = &self.m.c;
        let bad = || Diag::new("I can't use this inside a question.", e.span);
        Ok(match &e.k {
            EK::Num(v, u) => (u.as_ref().map_or(*v, |u| u.si(*v)), vec![]),
            EK::Neg(a) => {
                let a = self.value(a, r, p)?;
                (-a.0, join(&a.1, -1.0, &[], 0.0))
            }
            EK::Name(n, 0) => match c.syms.get(n) {
                Some(Sym::Watch(i)) => (r.pick(*i, &How::End).value, vec![(Leaf::Read(*i, How::End), 1.0)]),
                Some(Sym::Param(i)) => (p[*i], vec![(Leaf::Param(*i), 1.0)]),
                Some(Sym::Let(i)) => self.value(&c.prog.lets[*i].e, r, p)?,
                Some(Sym::Pi) => (std::f64::consts::PI, vec![]),
                _ => return Err(bad()),
            },
            EK::Reading(n, how) => match c.syms.get(n) {
                Some(Sym::Watch(i)) => (r.pick(*i, how).value, vec![(Leaf::Read(*i, how.clone()), 1.0)]),
                _ => return Err(bad()),
            },
            EK::Bin(o, a, b) => {
                let (a, b) = (self.value(a, r, p)?, self.value(b, r, p)?);
                let (x, y) = (a.0, b.0);
                let (v, dx, dy) = match o {
                    BinOp::Add => (x + y, 1.0, 1.0),
                    BinOp::Sub => (x - y, 1.0, -1.0),
                    BinOp::Mul => (x * y, y, x),
                    BinOp::Div => (x / y, 1.0 / y, -x / (y * y)),
                    BinOp::Pow => (maths::pow(x, y), y * maths::pow(x, y - 1.0), if b.1.is_empty() { 0.0 } else { maths::pow(x, y) * maths::log(x) }),
                };
                (v, join(&a.1, dx, &b.1, dy))
            }
            EK::Call(f, args) => {
                let v: Vec<Dual> = args.iter().map(|a| self.value(a, r, p)).collect::<Res<_>>()?;
                let un = match f.as_str() {
                    "sqrt" => Some(Un::Sqrt),
                    "abs" => Some(Un::Abs),
                    "exp" => Some(Un::Exp),
                    "log" => Some(Un::Log),
                    "sin" => Some(Un::Sin),
                    "cos" => Some(Un::Cos),
                    "tan" => Some(Un::Tan),
                    "tanh" => Some(Un::Tanh),
                    _ => None,
                };
                if let Some(u) = un {
                    let x = v[0].0;
                    let h = 1e-6 * x.abs().max(1e-6);
                    return Ok((eval_un(u, x), join(&v[0].1, (eval_un(u, x + h) - eval_un(u, x - h)) / (2.0 * h), &[], 0.0)));
                }
                match f.as_str() {
                    "min" | "max" => {
                        let o = if f == "min" { Bi::Min } else { Bi::Max };
                        let best = v.iter().fold(v[0].0, |a, b| eval_bin(o, a, b.0));
                        v.into_iter().find(|d| d.0 == best).unwrap()
                    }
                    _ => return Err(bad()),
                }
            }
            _ => return Err(bad()),
        })
    }

    pub(crate) fn number(&self, e: &Expr, r: &Run) -> Res<f64> {
        self.value(e, r, r.p()).map(|v| v.0)
    }

    /// The slope of an expression with respect to every parameter slot, by one pass backwards.
    fn slopes(&self, e: &Expr, r: &mut Run, trail: bool) -> Res<Back> {
        let p = r.p().to_vec();
        let (_, leaves) = self.value(e, r, &p)?;
        self.slopes_of(&leaves, r, trail)
    }
    pub(crate) fn slopes_of(&self, leaves: &[(Leaf, f64)], r: &mut Run, trail: bool) -> Res<Back> {
        let mut seeds = vec![];
        let mut direct = vec![];
        for (l, g) in leaves {
            match l {
                Leaf::Read(w, how) => seeds.extend(r.pick(*w, how).weights.iter().map(|(k, v)| (*w, *k, v * g))),
                Leaf::Param(i) => direct.push((*i, *g)),
            }
        }
        let before = r.work();
        let mut b = r.back(&seeds, trail)?;
        // Going back redoes the forward steps between snapshots, and undoes each one.
        self.work.fetch_add((r.work() - before + 3.0 * r.steps() as f64 * self.m.per_step()) as u64, Ordering::Relaxed);
        direct.into_iter().for_each(|(i, g)| b.params[i] += g);
        Ok(b)
    }

    /// Says so if a reading at the end had not settled yet.
    fn restless(&self, e: &Expr, r: &Run) -> Option<String> {
        let EK::Name(n, 0) = &e.k else { return None };
        let Some(Sym::Watch(i)) = self.m.c.syms.get(n) else { return None };
        if self.m.l.watches[*i].tally || self.m.c.prog.run.steady {
            return None;
        }
        let s = r.series(*i);
        let k = s.len() - 1;
        let (lo, hi) = s.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
        let late = s[k] - s[k - k / 10];
        // A wave keeps moving for ever; only a steady drift is worth a remark.
        let drifting = s[k - k / 5..].windows(2).all(|w| (w[1] - w[0]) * late >= 0.0);
        (drifting && late.abs() > 0.03 * (hi - lo)).then(|| format!("{n} was still {} when the run ended, so this is a snapshot and not where it settles. A longer run would tell.", if late > 0.0 { "rising" } else { "falling" }))
    }

    /// Would the answer hold for longer, or does it only buy time?
    fn slipping(&self, goals: &[Goal], r: &Run) -> Option<String> {
        for g in goals {
            let Goal::Cmp { a, ge, b, .. } = g else { continue };
            let EK::Name(n, 0) = &a.k else { continue };
            let Some(Sym::Watch(i)) = self.m.c.syms.get(n) else { continue };
            if self.m.l.watches[*i].tally || self.m.c.prog.run.steady {
                continue;
            }
            let s = r.series(*i);
            let k = s.len() - 1;
            let drop = (s[k] - s[k - k / 20]) * if *ge { -1.0 } else { 1.0 };
            let Ok(to) = self.number(b, r) else { continue };
            if drop > 0.0 && drop * 6.0 > (s[k] - to).abs() && drop > 0.004 * s[k].abs().max(to.abs()) {
                return Some(format!("{n} was still slipping when the run ended, so this may only delay it. Ask again with a longer run to be sure."));
            }
        }
        None
    }

    fn answer(&self, headline: String, parts: Vec<Part>) -> Answer {
        Answer { headline, parts, ..Default::default() }
    }

    // ---- why ---------------------------------------------------------------------------

    fn why(&self, q: &Expr) -> Res<Answer> {
        let m = &self.m;
        let unit = self.unit_of(q);
        self.step("Running the world", 0.02)?;
        let mut base = self.tape(&self.p)?;
        let v = self.number(q, &base)?;
        let warn = self.restless(q, &base);
        self.step("Following influence back through time", 0.15)?;
        let back = self.slopes(q, &mut base, true)?;
        drop(base);
        let mut tries: Vec<(Vec<f64>, usize, usize)> = vec![]; // params, which, kind
        for (i, t) in m.l.terms.iter().enumerate() {
            let mut p = self.p.clone();
            p[t.sw] = 0.0;
            tries.push((p, i, 0));
        }
        let prog = &m.c.prog;
        for (i, q) in prog.params.iter().enumerate() {
            for (k, f) in [(1, -0.2), (2, 0.2)] {
                let mut p = self.p.clone();
                let size = if self.p[i] == 0.0 { (q.hi - q.lo) / 2.0 } else { self.p[i].abs() };
                // A temperature in degrees has no meaningful percentage, so its range sets the scale.
                let size = if q.unit.as_ref().is_some_and(|u| u.offset != 0.0) { (q.hi - q.lo) / 2.0 } else { size };
                p[i] += f * size;
                tries.push((p, i, k));
            }
        }
        let done = AtomicUsize::new(0);
        let n = tries.len();
        let got = each(&tries, |(p, ..)| {
            let r = self.plain(p).ok().and_then(|r| self.number(q, &r).ok());
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            let _ = self.step("Running it again without each cause", 0.2 + 0.8 * d as f64 / n as f64);
            r
        });
        self.step("Writing it down", 1.0)?;
        let mut bars = vec![];
        let mut idle = vec![];
        let mut wild = vec![];
        let away = |i: &f64| (i - v).abs();
        let mut sizes: Vec<f64> = tries.iter().zip(&got).filter(|(t, _)| t.2 == 0).filter_map(|(_, g)| g.as_ref().map(away)).collect();
        sizes.sort_by(|a, b| b.total_cmp(a));
        // One cause that keeps everything from exploding must not make the others look like nothing.
        let full = sizes.iter().copied().find(|s| *s < 1e3 * v.abs().max(1e-300)).or(sizes.first().copied()).unwrap_or(0.0).max(1e-300);
        for ((_, i, _), g) in tries.iter().zip(&got).filter(|(t, _)| t.2 == 0) {
            let t = &m.l.terms[*i];
            let label = match t.kind {
                TermKind::Term => {
                    let l = t.label.strip_prefix("+ ").unwrap_or(&t.label);
                    if m.c.prog.fields.len() > 1 { format!("{l}  (in {})", t.field) } else { l.to_string() }
                }
                _ => t.label.clone(),
            };
            match g {
                None => wild.push((label, prog.line(t.span))),
                Some(g) if away(g) > 0.02 * full && away(g) > 1e-4 * v.abs() => bars.push(Bar { label, term: *i, line: prog.line(t.span), span: Some(t.span), value: unit.show(*g), change: (g - v) / unit.factor, share: ((g - v) / full).clamp(-1.0, 1.0) }),
                Some(_) => idle.push((label, prog.line(t.span), *i)),
            }
        }
        bars.sort_by(|a, b| b.change.abs().total_cmp(&a.change.abs()));
        let mut head = format!("{} is {}.", cap(&self.said(q)), self.show(v, &unit));
        let named = |b: &Bar| format!("\"{}\" (line {})", b.label, b.line);
        if let Some(b) = bars.iter().find(|b| b.change < 0.0) {
            head += &format!(" What raises it most is {}: without it, it would be {}.", named(b), num(b.value));
        }
        if let Some(b) = bars.iter().find(|b| b.change > 0.0) {
            head += &format!(" What lowers it most is {}: without it, it would be {}.", named(b), num(b.value));
        }
        let mut parts = vec![];
        let mut trial = vec![];
        if let Some((set, g)) = self.together(q, v, full, &idle.iter().map(|i| i.2).collect::<Vec<_>>(), &mut trial)? {
            // Each of these covers for the others, so removing one at a time shows nothing.
            let names = set.iter().map(|i| idle.iter().find(|x| x.2 == *i).map(|x| format!("\"{}\" (line {})", x.0, x.1)).unwrap()).collect::<Vec<_>>();
            let list = names.join(" and ");
            let what = format!("{list} cover for each other: without any one of them nothing changes, but without {} it would be {}.", if set.len() == 2 { "both".to_string() } else { format!("all {}", set.len()) }, num(unit.show(g)));
            head += &format!(" {}", cap(&what));
            idle.retain(|i| !set.contains(&i.2));
        }
        if !bars.is_empty() {
            parts.push(Part::Bars { title: "What it would be without each of these".into(), base: unit.show(v), unit: unit.label.clone(), bars });
        }
        for (l, line) in wild {
            parts.push(Part::Text(format!("Without \"{l}\" (line {line}), the numbers grow without limit or change too fast to follow, so it is what keeps this world in check.")));
        }
        if !idle.is_empty() {
            parts.push(Part::Text(format!("Made no real difference: {}.", idle.iter().map(|(l, n, _)| format!("\"{l}\" (line {n})")).collect::<Vec<_>>().join(", "))));
        }
        if !prog.params.is_empty() {
            let mut rows: Vec<(f64, Vec<String>)> = vec![];
            for (i, q) in prog.params.iter().enumerate() {
                let g = |k: usize| tries.iter().zip(&got).find(|(t, _)| t.1 == i && t.2 == k).and_then(|(_, g)| *g);
                let (a, b) = (g(1), g(2));
                let s = |v: Option<f64>| v.map_or("runs away".to_string(), |v| num(unit.show(v)));
                let power = a.map_or(0.0, |a| (a - v).abs()).max(b.map_or(0.0, |b| (b - v).abs()));
                let small = q.unit.clone().unwrap_or_else(Unit::none);
                let slope = if m.is_rough(i) { "in jumps".into() } else { num(back.params[i] * small.factor / unit.factor) };
                // Where a percentage means nothing, say what was done instead.
                let by = if small.offset != 0.0 { format!("{} (by {} K)", q.name, num(0.1 * (q.hi - q.lo))) } else if self.p[i] == 0.0 { format!("{} (by {})", q.name, Unit { offset: 0.0, ..small.clone() }.say(0.1 * (q.hi - q.lo))) } else { q.name.clone() };
                rows.push((power, vec![by, self.show_param(i, self.p[i]), s(a), s(b), slope]));
            }
            rows.sort_by(|a, b| b.0.total_cmp(&a.0));
            parts.push(Part::Table { title: "Turning each parameter down or up by 20%".into(), head: vec!["parameter".into(), "now".into(), "turned down".into(), "turned up".into(), "change per unit".into()], rows: rows.into_iter().map(|r| r.1).collect() });
        }
        if let Some(w) = warn {
            parts.push(Part::Warning(w));
        }
        let mut a = self.answer(head, parts);
        a.trail = Some(back.trail);
        a.trial = trial;
        Ok(a)
    }

    /// Looks for causes that seem idle only because others stand in for them: takes them all
    /// away at once and, if that matters, keeps the smallest set that does.
    fn together(&self, q: &Expr, v: f64, full: f64, idle: &[usize], trial: &mut Vec<Check>) -> Res<Option<(Vec<usize>, f64)>> {
        if idle.len() < 2 {
            return Ok(None);
        }
        let without = |set: &[usize]| {
            let mut p = self.p.clone();
            set.iter().for_each(|i| p[self.m.l.terms[*i].sw] = 0.0);
            self.plain(&p).ok().and_then(|r| self.number(q, &r).ok())
        };
        let matters = |g: &Option<f64>| g.is_some_and(|g| (g - v).abs() > 0.1 * full.min(1e3 * v.abs().max(1e-300)) && (g - v).abs() > 1e-2 * v.abs());
        self.step("Taking the idle causes away together", 0.97)?;
        let all = without(idle);
        let unit = self.unit_of(q);
        if !matters(&all) {
            trial.push(match all {
                Some(g) => Check { name: "Causes taken away together", fate: Fate::Held, text: format!("The {} causes that seemed idle change it by {} even when all of them go at once.", idle.len(), self.show_diff((g - v).abs(), &unit)) },
                None => Check { name: "Causes taken away together", fate: Fate::Open, text: "Without all the idle causes at once the world blows up, so I can't tell whether they cover for each other.".into() },
            });
            return Ok(None);
        }
        let (mut set, mut got) = (idle.to_vec(), all.unwrap());
        for i in idle {
            let fewer: Vec<usize> = set.iter().copied().filter(|x| x != i).collect();
            let g = without(&fewer);
            if matters(&g) && (g.unwrap() - v).abs() > 0.5 * (got - v).abs() {
                (set, got) = (fewer, g.unwrap());
            }
        }
        trial.push(Check { name: "Causes taken away together", fate: Fate::Mended, text: format!("One at a time, {} causes seemed to do nothing. Together they do, because each covers for the others, so the answer now names them.", set.len()) });
        Ok(Some((set, got)))
    }

    pub(crate) fn goal_text(&self, g: &Goal) -> String {
        match g {
            Goal::Cmp { text, .. } => text.clone(),
            Goal::Fits { watch, .. } => format!("{watch} fits data"),
        }
    }

    /// Positive if the goal holds, and by how much, in the units of what is compared.
    pub(crate) fn margin(&self, g: &Goal, r: &Run, p: &[f64]) -> Res<Dual> {
        let Goal::Cmp { a, ge, b, .. } = g else { return Err(Diag::plain("Fitting data can't be combined with other goals.")) };
        let (a, b) = (self.value(a, r, p)?, self.value(b, r, p)?);
        let s = if *ge { 1.0 } else { -1.0 };
        Ok((s * (a.0 - b.0), join(&a.1, s, &b.1, -s)))
    }

    fn why_not(&self, goal: &Goal) -> Res<Answer> {
        let Goal::Cmp { a, .. } = goal else { unreachable!() };
        let base = self.plain(&self.p)?;
        let (gap, v) = (self.margin(goal, &base, &self.p)?.0, self.number(a, &base)?);
        let u = self.unit_of(a);
        if gap >= 0.0 {
            let mut x = self.answer(format!("But it is: {} is {}.", self.said(a), self.show(v, &u)), vec![]);
            x.ok = Some(true);
            return Ok(x);
        }
        let prog = &self.m.c.prog;
        let mut rows = vec![];
        let mut ways = 0;
        for i in 0..prog.params.len() {
            self.step(&format!("Trying {} on its own", prog.params[i].name), i as f64 / prog.params.len() as f64)?;
            let sub = self.at(self.p.clone());
            let found = sub.solve(&[i], None, std::slice::from_ref(goal))?;
            let (t, flat) = (found.best, found.flat);
            self.owe(&sub);
            let to = prog.params[i].lo + t.x[0] * (prog.params[i].hi - prog.params[i].lo);
            let mut p = self.p.clone();
            p[i] = to;
            let got = self.plain(&p).ok().and_then(|r| self.number(a, &r).ok()).map_or("-".into(), |v| self.show(v, &u));
            ways += usize::from(t.ok());
            rows.push(vec![prog.params[i].name.clone(), self.show_param(i, self.p[i]), if t.ok() { format!("{} would do it", self.show_param(i, to)) } else if flat { "makes no difference I could see".into() } else { "not enough on its own".into() }, got]);
        }
        rows.sort_by_key(|r| !r[2].ends_with("do it"));
        let mut x = self.answer(
            format!("{} is {}, which misses by {}. {}", cap(&self.said(a)), self.show(v, &u), num(-gap / u.factor), match ways {
                0 => "I found no single parameter that fixes that within its range.".into(),
                1 => "One parameter could fix that on its own.".into(),
                n => format!("Any of {n} parameters could fix that on its own."),
            }),
            vec![Part::Table { title: "What each parameter could do alone".into(), head: vec!["parameter".into(), "now".into(), "needed".into(), "best it gives".into()], rows }],
        );
        x.ok = Some(false);
        Ok(x)
    }

    // ---- when, expect, budget -----------------------------------------------------------

    /// Replaces plain names of watches by their value at one moment.
    pub(crate) fn moment(&self, e: &Expr, t: f64) -> Expr {
        rewrite(e, &|x| match &x.k {
            EK::Name(n, 0) if matches!(self.m.c.syms.get(n), Some(Sym::Watch(_))) => Some(Expr { k: EK::Reading(n.clone(), How::At(t)), span: x.span }),
            _ => None,
        })
    }

    /// The stretches of time over which a goal holds.
    pub(crate) fn spans(&self, goal: &Goal, r: &Run) -> Res<Vec<(f64, f64)>> {
        let Goal::Cmp { a, ge, b, span, .. } = goal else { unreachable!() };
        let at = |t: f64| -> Res<f64> { Ok(self.margin(&Goal::Cmp { a: self.moment(a, t), ge: *ge, b: self.moment(b, t), span: *span, text: String::new() }, r, &self.p)?.0) };
        let mut spans: Vec<(f64, f64)> = vec![];
        let mut from = None;
        let mut before: Option<(f64, f64)> = None;
        for t in &r.times {
            let v = at(*t)?;
            let cross = |(t0, v0): (f64, f64)| t0 + (t - t0) * v0 / (v0 - v);
            match (v >= 0.0, from) {
                (true, None) => from = Some(before.map_or(*t, cross)),
                (false, Some(f)) => {
                    spans.push((f, cross(before.unwrap())));
                    from = None;
                }
                _ => {}
            }
            before = Some((*t, v));
        }
        let end = *r.times.last().unwrap();
        if let Some(f) = from {
            spans.push((f, end));
        }
        Ok(spans)
    }

    fn when(&self, goal: &Goal) -> Res<Answer> {
        let Goal::Cmp { a, b, text, .. } = goal else { unreachable!() };
        let r = self.plain(&self.p)?;
        let spans = self.spans(goal, &r)?;
        let end = *r.times.last().unwrap();
        let head = match spans.as_slice() {
            [] => format!("Never, in this run of {}.", self.time(end).trim_start_matches("t = ")),
            [(a, b)] if *a <= 0.0 && *b >= end => "All the time.".to_string(),
            [(a, b)] if *b >= end => format!("From {} on.", self.time(*a)),
            [(a, b)] => format!("From {} to {}.", self.time(*a), self.time(*b)),
            [(a, b), ..] => format!("{} times. The first is from {} to {}.", spans.len(), self.time(*a), self.time(*b)),
        };
        let mut parts = vec![];
        if spans.len() > 1 {
            parts.push(Part::Table { title: format!("When {text}"), head: vec!["from".into(), "to".into()], rows: spans.iter().take(20).map(|(a, b)| vec![self.time(*a), self.time(*b)]).collect() });
        }
        if let (EK::Name(n, 0), Ok(limit)) = (&a.k, self.number(b, &r)) {
            if let Some(Sym::Watch(i)) = self.m.c.syms.get(n) {
                let u = &self.m.c.watch_units[*i];
                parts.push(self.curve_of(*i, &r, Some(u.show(limit))));
            }
        }
        let mut x = self.answer(head, parts);
        x.ok = Some(!spans.is_empty());
        Ok(x)
    }

    fn curve_of(&self, w: usize, r: &Run, limit: Option<f64>) -> Part {
        let (u, t) = (&self.m.c.watch_units[w], self.time_unit());
        let name = &self.m.c.prog.watches[w].name;
        let y = if u.label.is_empty() { name.clone() } else { format!("{name} ({})", u.label) };
        let x = if t.label.is_empty() { "time".into() } else { format!("time ({})", t.label) };
        Part::Curve { title: format!("{name} over time"), x, y, series: vec![Series { name: name.clone(), points: r.times.iter().zip(r.series(w)).map(|(t0, v)| (t.show(*t0), u.show(v))).collect(), dots: false }], limit }
    }

    fn expect(&self, goals: &[Goal]) -> Res<Answer> {
        let r = self.plain(&self.p)?;
        let mut rows = vec![];
        let mut ok = true;
        let mut seen = String::new();
        for g in goals {
            let Goal::Cmp { a, text, .. } = g else { return Err(Diag::plain("Use \"find ... so ... fits data\" to fit data.")) };
            let m = self.margin(g, &r, &self.p)?.0;
            ok &= m >= 0.0;
            // An "= x +- y" goal is two comparisons with one text.
            if *text == seen {
                if m < 0.0 {
                    if let Some(l) = rows.last_mut() {
                        let l: &mut Vec<String> = l;
                        l[2] = "no".into();
                    }
                }
                continue;
            }
            seen = text.clone();
            rows.push(vec![text.clone(), self.show(self.number(a, &r)?, &self.unit_of(a)), if m >= 0.0 { "yes" } else { "no" }.into()]);
        }
        let head = if rows.len() == 1 { format!("{}: {} is {}.", if ok { "Holds" } else { "Does not hold" }, rows[0][0].split([' ', '>', '<', '=']).next().unwrap_or(""), rows[0][1]) } else if ok { "All of it holds.".into() } else { "Not all of it holds.".into() };
        let mut x = self.answer(head, if rows.len() > 1 { vec![Part::Table { title: String::new(), head: vec!["expected".into(), "found".into(), "holds".into()], rows }] } else { vec![] });
        x.ok = Some(ok);
        Ok(x)
    }

    fn budget(&self, field: &str) -> Res<Answer> {
        let m = &self.m;
        let r = self.run(&self.p, Opts { budget: true, ..Default::default() })?;
        let f = m.c.prog.fields.iter().position(|f| f.name == field).unwrap();
        let k = m.l.budgets.iter().position(|b| b.0 == f).unwrap();
        let (start, end, sums) = &r.budgets[k];
        let change = end - start;
        let found: f64 = sums.iter().sum();
        let mut rows: Vec<(f64, Vec<String>)> = m.l.budgets[k]
            .2
            .iter()
            .zip(sums)
            .map(|(sw, v)| {
                let t = m.l.terms.iter().find(|t| t.sw == *sw).unwrap();
                (v.abs(), vec![t.label.clone(), format!("{}", m.c.prog.line(t.span)), num(*v)])
            })
            .collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut rows: Vec<Vec<String>> = rows.into_iter().map(|r| r.1).collect();
        let rest = change - found;
        let size: f64 = sums.iter().map(|s| s.abs()).sum::<f64>().max(change.abs()).max(1e-300);
        if rest.abs() > 1e-6 * size {
            let why = if m.c.prog.holds.iter().any(|h| h.field == field) { "held places, and time stepping" } else { "time stepping" };
            rows.push(vec![why.into(), "".into(), num(rest)]);
        }
        let where_ = ["length", "area (a 2D world is a slice 1 m deep)", "volume"][m.l.grid.dims - 1];
        Ok(self.answer(
            format!("All of {field} together went from {} to {}, a change of {}.", num(*start), num(*end), num(change)),
            vec![Part::Table { title: "Where it came from and went".into(), head: vec!["cause".into(), "line".into(), "total".into()], rows }, Part::Text(format!("Totals are {field} times {where_}, in SI units, added up over the whole run."))],
        ))
    }

    // ---- how sure ----------------------------------------------------------------------------

    fn how_sure(&self, q: &Expr) -> Res<Answer> {
        let prog = &self.m.c.prog;
        let vague: Vec<usize> = (0..prog.params.len()).filter(|i| prog.params[*i].sigma.is_some_and(|s| s > 0.0)).collect();
        if vague.is_empty() {
            return Err(Diag::new("Nothing here is marked as uncertain.", q.span).hint("Say how well you know a parameter with +-, as in \"param leak = 0.03 +- 0.01 from 0 to 0.2\"."));
        }
        let unit = self.unit_of(q);
        self.step("Running the world", 0.05)?;
        let mut base = self.tape(&self.p)?;
        let v = self.number(q, &base)?;
        let back = self.slopes(q, &mut base, false)?;
        drop(base);
        const N: usize = 64;
        // Spread evenly over the likely range rather than thrown at random, so 64 go a long way.
        let draws: Vec<Vec<f64>> = (0..N)
            .map(|k| {
                let mut p = self.p.clone();
                for (d, i) in vague.iter().enumerate() {
                    let q = &prog.params[*i];
                    p[*i] = (p[*i] + q.sigma.unwrap() * bell(halton(k + 1, d))).clamp(q.lo, q.hi);
                }
                p
            })
            .collect();
        let done = AtomicUsize::new(0);
        let mut got: Vec<f64> = each(&draws, |p| {
            let r = self.plain(p).ok().and_then(|r| self.number(q, &r).ok());
            let _ = self.step("Trying other plausible worlds", 0.2 + 0.8 * done.fetch_add(1, Ordering::Relaxed) as f64 / N as f64);
            r
        })
        .into_iter()
        .flatten()
        .collect();
        self.step("Writing it down", 1.0)?;
        if got.len() < N / 2 {
            return Err(Diag::plain("Most of the plausible worlds blew up, so I can't say how sure this is.").hint("Narrow the uncertainty of the parameters, or their ranges."));
        }
        got.sort_by(f64::total_cmp);
        let mean = got.iter().sum::<f64>() / got.len() as f64;
        let sd = (got.iter().map(|g| (g - mean).powi(2)).sum::<f64>() / (got.len() - 1) as f64).sqrt();
        let pct = |f: f64| got[((got.len() - 1) as f64 * f).round() as usize];
        let var: f64 = vague.iter().map(|i| (back.params[*i] * prog.params[*i].sigma.unwrap()).powi(2)).sum();
        let mut rows: Vec<(f64, Vec<String>)> = vague
            .iter()
            .map(|i| {
                let q = &prog.params[*i];
                let part = (back.params[*i] * q.sigma.unwrap()).powi(2) / var.max(1e-300);
                let f = q.unit.as_ref().map_or(1.0, |u| u.factor);
                (part, vec![q.name.clone(), format!("{} +- {}", self.show_param(*i, self.p[*i]), num(q.sigma.unwrap() / f)), format!("{:.0}%", part * 100.0)])
            })
            .collect();
        rows.sort_by(|a, b| b.0.total_cmp(&a.0));
        let first = rows[0].1[0].clone();
        let bins = 16;
        let (lo, hi) = (got[0], got[got.len() - 1]);
        let mut hist = vec![0.0; bins];
        got.iter().for_each(|g| hist[(((g - lo) / (hi - lo).max(1e-300) * bins as f64) as usize).min(bins - 1)] += 1.0);
        let curve = Part::Curve { title: "How the plausible worlds are spread".into(), x: self.said(q), y: "worlds".into(), series: vec![Series { name: "worlds".into(), points: hist.iter().enumerate().map(|(i, h)| (unit.show(lo + (hi - lo) * (i as f64 + 0.5) / bins as f64), *h)).collect(), dots: false }], limit: None };
        let mut a = self.answer(
            format!("{} is {} +- {}. Nine in ten plausible worlds give between {} and {}. {}", cap(&self.said(q)), num(unit.show(v)), self.show_diff(sd, &unit), num(unit.show(pct(0.05))), self.show(pct(0.95), &unit), if rows.len() > 1 { format!("Pinning down {first} would help most.") } else { String::new() }).trim().to_string(),
            vec![Part::Table { title: "Where the doubt comes from".into(), head: vec!["parameter".into(), "known to".into(), "share of the doubt".into()], rows: rows.into_iter().map(|r| r.1).collect() }, curve],
        );
        a.errors = vec![sd];
        Ok(a)
    }

    pub(crate) fn show_diff(&self, v: f64, u: &Unit) -> String {
        let n = sig(v / u.factor, 2);
        let l = if u.offset != 0.0 { "K" } else { &u.label };
        if l.is_empty() {
            n
        } else {
            format!("{n} {l}")
        }
    }

    // ---- find ----------------------------------------------------------------------------------

    pub(crate) fn set(&self, pb: &Problem, x: &[f64]) -> Vec<f64> {
        let mut p = self.p.clone();
        for (i, x) in pb.params.iter().zip(x) {
            let q = &self.m.c.prog.params[*i];
            p[*i] = q.lo + x * (q.hi - q.lo);
        }
        p
    }

    pub(crate) fn measure(&self, pb: &Problem, x: &[f64], r: &Run) -> Res<Tried> {
        let c = pb.goals.iter().zip(&pb.scale).map(|(g, s)| self.margin(g, r, r.p()).map(|m| m.0 / s)).collect::<Res<Vec<f64>>>()?;
        let f = match pb.objective {
            None => x.iter().zip(&pb.x0).map(|(a, b)| (a - b).powi(2)).sum(),
            Some(Objective::Minimize(e, _)) => self.number(e, r)? / pb.fscale,
            Some(Objective::Maximize(e, _)) => -self.number(e, r)? / pb.fscale,
        };
        Ok(Tried { x: x.to_vec(), f, c })
    }

    pub(crate) fn attempt(&self, pb: &Problem, x: &[f64]) -> Option<Tried> {
        let r = self.plain(&self.set(pb, x)).ok()?;
        self.measure(pb, x, &r).ok()
    }

    /// Finds parameters.
    fn solve(&self, params: &[usize], objective: Option<&Objective>, goals: &[Goal]) -> Res<Searched> {
        let prog = &self.m.c.prog;
        let base = self.plain(&self.p)?;
        let x0: Vec<f64> = params.iter().map(|i| ((self.p[*i] - prog.params[*i].lo) / (prog.params[*i].hi - prog.params[*i].lo)).clamp(0.0, 1.0)).collect();
        let mut scale = vec![];
        for g in goals {
            let Goal::Cmp { a, .. } = g else { return Err(Diag::plain("Fitting data can't be combined with other goals.")) };
            let (gap, v) = (self.margin(g, &base, &self.p)?.0, self.number(a, &base)?);
            scale.push(gap.abs().max(v.abs() * 1e-2).max(1e-12));
        }
        let fscale = match objective {
            None => 1.0,
            Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) => self.number(e, &base)?.abs().max(1e-9),
        };
        let pb = Problem { params: params.to_vec(), goals, objective, x0: x0.clone(), scale, fscale };
        let start = self.measure(&pb, &x0, &base)?;
        if objective.is_none() && start.ok() {
            return Ok(Searched { best: start.clone(), scan: vec![], start, flat: false });
        }
        if params.len() == 1 {
            let (t, scan) = self.solve_one(&pb, &start)?;
            return Ok(Searched { flat: !t.ok() && flat(&scan), best: t, scan, start });
        }
        let (best, tries) = self.solve_many(&pb, &start)?;
        Ok(Searched { flat: !best.ok() && flat(&tries), best, scan: vec![], start })
    }

    fn solve_one(&self, pb: &Problem, start: &Tried) -> Res<(Tried, Vec<Tried>)> {
        const N: usize = 16;
        let xs: Vec<f64> = (0..=N).map(|i| i as f64 / N as f64).collect();
        let done = AtomicUsize::new(0);
        let mut all: Vec<Tried> = each(&xs, |x| {
            let t = self.attempt(pb, &[*x]);
            let _ = self.step("Trying values across the whole range", 0.05 + 0.6 * done.fetch_add(1, Ordering::Relaxed) as f64 / N as f64);
            t
        })
        .into_iter()
        .flatten()
        .collect();
        all.push(start.clone());
        all.sort_by(|a, b| a.x[0].total_cmp(&b.x[0]));
        all.dedup_by(|a, b| a.x[0] == b.x[0]);
        self.step("Closing in", 0.7)?;
        // The edge between working and not working, held between two tries.
        let edge = |bad: &Tried, good: &Tried| -> Tried {
            let (mut a, mut b) = (bad.clone(), good.clone());
            let (mut fa, mut fb) = (a.worst(), b.worst());
            for k in 0..24 {
                let w = (b.x[0] - a.x[0]).abs();
                if w < 1e-6 || (fb < 1e-5 && fb >= 0.0) || w < 1e-4 && k > 8 {
                    break;
                }
                // False position, falling back on halving when it crawls.
                let mut f = if k % 3 == 2 { 0.5 } else { (-fa / (fb - fa)).clamp(0.02, 0.98) };
                if !f.is_finite() {
                    f = 0.5;
                }
                let x = a.x[0] + (b.x[0] - a.x[0]) * f;
                match self.attempt(pb, &[x]) {
                    Some(t) if t.ok() => {
                        fb = t.worst();
                        b = t;
                        fa *= 0.7;
                    }
                    Some(t) => {
                        fa = t.worst();
                        a = t;
                        fb *= 0.7;
                    }
                    None => {
                        a.x[0] = x;
                        fa = -1.0;
                    }
                }
            }
            b
        };
        if !all.iter().any(Tried::ok) {
            // Nothing works on a coarse look. Before saying so, look between.
            let more: Vec<f64> = (0..4 * N).filter(|i| i % 4 != 0).map(|i| i as f64 / (4 * N) as f64).collect();
            self.step("Looking between the tries", 0.68)?;
            all.extend(each(&more, |x| self.attempt(pb, &[*x])).into_iter().flatten());
            all.sort_by(|a, b| a.x[0].total_cmp(&b.x[0]));
            all.dedup_by(|a, b| a.x[0] == b.x[0]);
        }
        let scan = all.clone();
        let good: Vec<usize> = (0..all.len()).filter(|i| all[*i].ok()).collect();
        if good.is_empty() {
            let best = all.iter().max_by(|a, b| a.worst().total_cmp(&b.worst())).unwrap().clone();
            // It may just miss between two tries: look closer around the best one.
            let i = all.iter().position(|t| t.x == best.x).unwrap();
            let peak = self.golden(pb, all[i.saturating_sub(1)].x[0], all[(i + 1).min(all.len() - 1)].x[0], &|t| -t.worst())?;
            let best = if peak.worst() > best.worst() { peak } else { best };
            return Ok((best, scan));
        }
        let better = |a: Tried, b: Tried| if a.f <= b.f { a } else { b };
        let mut best = all[*good.iter().min_by(|a, b| all[**a].f.total_cmp(&all[**b].f)).unwrap()].clone();
        for i in good {
            for j in [i.wrapping_sub(1), i + 1] {
                // Only edges that could beat the best so far are worth walking to.
                if let Some(n) = all.get(j).filter(|n| !n.ok() && n.f < best.f + 1e-12) {
                    best = better(edge(n, &all[i]), best);
                }
            }
        }
        if pb.objective.is_some() {
            let i = all.iter().position(|t| t.x[0] >= best.x[0]).unwrap_or(all.len() - 1);
            let (a, b) = (all[i.saturating_sub(1)].x[0], all[(i + 1).min(all.len() - 1)].x[0]);
            let g = self.golden(pb, a, b, &|t| if t.ok() { t.f } else { f64::INFINITY })?;
            if g.ok() {
                best = better(g, best);
            }
        }
        Ok((best, scan))
    }

    fn golden(&self, pb: &Problem, mut a: f64, mut b: f64, cost: &dyn Fn(&Tried) -> f64) -> Res<Tried> {
        let g = 0.618_033_988_75;
        let go = |x: f64| self.attempt(pb, &[x]).map(|t| (cost(&t), t));
        let (mut x1, mut x2) = (b - g * (b - a), a + g * (b - a));
        let (mut t1, mut t2) = (go(x1), go(x2));
        let mut best: Option<(f64, Tried)> = None;
        for k in 0..12 {
            for t in [&t1, &t2].into_iter().flatten() {
                if best.as_ref().is_none_or(|b| t.0 < b.0) {
                    best = Some(t.clone());
                }
            }
            self.step("Closing in", 0.75 + 0.02 * k as f64)?;
            if t1.as_ref().map_or(f64::INFINITY, |t| t.0) < t2.as_ref().map_or(f64::INFINITY, |t| t.0) {
                b = x2;
                (x2, t2) = (x1, t1);
                x1 = b - g * (b - a);
                t1 = go(x1);
            } else {
                a = x1;
                (x1, t1) = (x2, t2);
                x2 = a + g * (b - a);
                t2 = go(x2);
            }
        }
        best.map(|b| b.1).ok_or_else(|| Diag::plain("Every value I tried made the world blow up."))
    }

    /// Slopes of the objective and of each goal with respect to the scaled parameters.
    fn gradients(&self, pb: &Problem, t: &Tried) -> Res<(Vec<f64>, Vec<Vec<f64>>)> {
        let prog = &self.m.c.prog;
        let n = pb.params.len();
        let p = self.set(pb, &t.x);
        let span = |k: usize| prog.params[pb.params[k]].hi - prog.params[pb.params[k]].lo;
        let mut gf = vec![0.0; n];
        let mut gc = vec![vec![0.0; n]; pb.goals.len()];
        let smooth: Vec<usize> = (0..n).filter(|k| !self.m.is_rough(pb.params[*k])).collect();
        if !smooth.is_empty() {
            let mut r = self.tape(&p)?;
            if let Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) = pb.objective {
                let s = if matches!(pb.objective, Some(Objective::Maximize(..))) { -1.0 } else { 1.0 };
                let b = self.slopes(e, &mut r, false)?;
                smooth.iter().for_each(|k| gf[*k] = s * b.params[pb.params[*k]] * span(*k) / pb.fscale);
            }
            for (i, g) in pb.goals.iter().enumerate() {
                let l = self.margin(g, &r, &p)?.1;
                let b = self.slopes_of(&l, &mut r, false)?;
                smooth.iter().for_each(|k| gc[i][*k] = b.params[pb.params[*k]] * span(*k) / pb.scale[i]);
            }
        }
        // Walls and held regions move a cell at a time, so their slope is taken over a few cells.
        let rough: Vec<(usize, f64)> = (0..n).filter(|k| !smooth.contains(k)).flat_map(|k| [(k, (t.x[k] + 0.06).min(1.0)), (k, (t.x[k] - 0.06).max(0.0))]).collect();
        let got = each(&rough, |(k, v)| {
            let mut x = t.x.clone();
            x[*k] = *v;
            self.attempt(pb, &x)
        });
        for (q, g) in rough.chunks(2).zip(got.chunks(2)) {
            let k = q[0].0;
            let (hi, lo) = (g[0].as_ref().unwrap_or(t), g[1].as_ref().unwrap_or(t));
            let w = (hi.x[k] - lo.x[k]).max(1e-9);
            if pb.objective.is_some() {
                gf[k] = (hi.f - lo.f) / w;
            }
            for i in 0..gc.len() {
                gc[i][k] = (hi.c[i] - lo.c[i]) / w;
            }
        }
        if pb.objective.is_none() {
            gf = t.x.iter().zip(&pb.x0).map(|(a, b)| 2.0 * (a - b)).collect();
        }
        Ok((gf, gc))
    }

    /// Sequential quadratic programming inside a trust region, started from where things
    /// stand and from the most promising of a spread of other designs.
    fn solve_many(&self, pb: &Problem, start: &Tried) -> Res<(Tried, Vec<Tried>)> {
        let n = pb.params.len();
        let count = (10 * n).min(48);
        let done = AtomicUsize::new(0);
        let spread: Vec<Vec<f64>> = (0..count).map(|k| (0..n).map(|d| halton(k + 1, d)).collect()).collect();
        let mut others: Vec<Tried> = each(&spread, |x| {
            let t = self.attempt(pb, x);
            let _ = self.step("Looking around", 0.05 + 0.25 * done.fetch_add(1, Ordering::Relaxed) as f64 / count as f64);
            t
        })
        .into_iter()
        .flatten()
        .collect();
        others.sort_by(|a, b| a.merit().total_cmp(&b.merit()));
        let mut tries = others.clone();
        let rest = others.split_off(others.len().min(if pb.objective.is_some() { 2 } else { 1 }));
        let mut starts = vec![start.clone()];
        starts.extend(others);
        let mut best = self.downhill_from(pb, starts, (0.3, 1.0))?;
        if !best.ok() {
            // Before giving up: the corners, a second and denser spread, and a walk downhill
            // from each of the most promising.
            self.step("Not there yet, so looking further", 0.3)?;
            let mut far: Vec<Vec<f64>> = (0..1usize << n.min(5)).map(|c| (0..n).map(|d| if d < 5 { (c >> d & 1) as f64 } else { 0.5 }).collect()).collect();
            far.extend((count..3 * count).map(|k| (0..n).map(|d| halton(k + 1, d)).collect()));
            let mut far: Vec<Tried> = each(&far, |x| self.attempt(pb, x)).into_iter().flatten().collect();
            tries.extend(far.iter().cloned());
            far.extend(rest);
            far.sort_by(|a, b| a.merit().total_cmp(&b.merit()));
            far.truncate(5);
            let other = self.downhill_from(pb, far, (0.4, 1.0))?;
            if other.merit() < best.merit() {
                best = other;
            }
        }
        Ok((best, tries))
    }

    fn downhill_from(&self, pb: &Problem, starts: Vec<Tried>, (from, to): (f64, f64)) -> Res<Tried> {
        let total = starts.len();
        let mut best: Option<Tried> = None;
        for (s, start) in starts.into_iter().enumerate() {
            let t = self.downhill(pb, start, if s == 0 { "Improving the design" } else { "Improving it from another start" }, &|k| from + (to - from) * (s as f64 + k) / total as f64)?;
            if best.as_ref().is_none_or(|b| t.merit() < b.merit()) {
                best = Some(t);
            }
            if pb.objective.is_none() && best.as_ref().unwrap().ok() {
                break;
            }
        }
        best.ok_or_else(|| Diag::plain("Every design I tried made the world blow up."))
    }

    fn downhill(&self, pb: &Problem, start: Tried, note: &str, done: &dyn Fn(f64) -> f64) -> Res<Tried> {
        let n = pb.params.len();
        let mut t = start;
        let mut radius = 0.25;
        let mut b: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|j| if i == j { if pb.objective.is_none() { 2.0 } else { 1.0 } } else { 0.0 }).collect()).collect();
        let mut slopes = self.gradients(pb, &t)?;
        for k in 0..18 {
            self.step(note, done(k as f64 / 18.0))?;
            let lo: Vec<f64> = t.x.iter().map(|x| (-x).max(-radius)).collect();
            let hi: Vec<f64> = t.x.iter().map(|x| (1.0 - x).min(radius)).collect();
            // Aim a hair inside each goal, so rounding never tips it over.
            let need: Vec<f64> = t.c.iter().map(|c| 2e-4 - c).collect();
            let (d, mult) = small_qp(&b, &slopes.0, &slopes.1, &need, &lo, &hi);
            let size = d.iter().fold(0.0f64, |m, d| m.max(d.abs()));
            if size < 2e-5 {
                break;
            }
            let x: Vec<f64> = t.x.iter().zip(&d).map(|(x, d)| (x + d).clamp(0.0, 1.0)).collect();
            let Some(new) = self.attempt(pb, &x) else {
                radius *= 0.3;
                continue;
            };
            let gain = t.merit() - new.merit();
            if gain > 0.0 {
                let was = std::mem::replace(&mut t, new);
                let fresh = self.gradients(pb, &t)?;
                if pb.objective.is_some() {
                    update(&mut b, &was.x, &t.x, &slopes, &fresh, &mult);
                }
                slopes = fresh;
                if size > 0.8 * radius {
                    radius = (radius * 1.8).min(0.6);
                }
                if t.ok() && gain < 1e-6 * (1.0 + t.f.abs()) {
                    break;
                }
            } else {
                radius = size * 0.35;
            }
            if radius < 1e-5 {
                break;
            }
        }
        Ok(t)
    }

    fn find(&self, params: &[usize], objective: Option<&Objective>, goals: &[Goal]) -> Res<Answer> {
        let prog = &self.m.c.prog;
        self.step("Running the world as it is", 0.02)?;
        let Searched { best: t, scan, start, flat } = self.solve(params, objective, goals)?;
        let names = params.iter().map(|i| prog.params[*i].name.clone()).collect::<Vec<_>>().join(", ");
        let goal_said = |ok: bool| goals.iter().map(|g| self.goal_text(g)).fold(vec![], |mut v, g| {
            if !v.contains(&g) {
                v.push(g);
            }
            v
        }).join(if ok { " and " } else { " and " });
        let base = self.plain(&self.p)?;
        if objective.is_none() && start.ok() {
            let mut a = self.answer(format!("Nothing needs to change: {} already holds.", goal_said(true)), vec![]);
            a.ok = Some(true);
            return Ok(a);
        }
        // Give the answer in as few digits as still work.
        let mut p = self.p.clone();
        let full: Vec<f64> = params.iter().zip(&t.x).map(|(i, x)| prog.params[*i].lo + x * (prog.params[*i].hi - prog.params[*i].lo)).collect();
        let mut r = None;
        for digits in [3, 4, 6, 9] {
            for (i, v) in params.iter().zip(&full) {
                let q = &prog.params[*i];
                let u = q.unit.clone().unwrap_or_else(Unit::none);
                p[*i] = u.si(sig(u.show(*v), digits).parse::<f64>().unwrap_or(u.show(*v))).clamp(q.lo, q.hi);
            }
            if let Ok(run) = self.plain(&p) {
                let x: Vec<f64> = params.iter().map(|i| (p[*i] - prog.params[*i].lo) / (prog.params[*i].hi - prog.params[*i].lo)).collect();
                let pb = Problem { params: params.to_vec(), goals, objective, x0: start.x.clone(), scale: vec![1.0; goals.len()], fscale: 1.0 };
                let got = self.measure(&pb, &x, &run)?;
                let fine = got.ok() || !t.ok();
                r = Some(run);
                if fine {
                    break;
                }
            }
        }
        let r = r.ok_or_else(|| Diag::plain("Every design I tried made the world blow up."))?;
        let mut rows = vec![];
        let mut texts: Vec<&str> = vec![];
        for g in goals {
            let Goal::Cmp { a, text, .. } = g else { continue };
            if texts.contains(&text.as_str()) {
                continue;
            }
            texts.push(text);
            let u = self.unit_of(a);
            let tight = self.margin(g, &r, &p)?.0 < 0.01 * (self.number(a, &r)? - self.number(a, &base)?).abs().max(1e-12);
            let holds = goals.iter().filter(|q| self.goal_text(q) == *text).all(|q| self.margin(q, &r, &p).is_ok_and(|m| m.0 >= 0.0));
            rows.push(vec![text.clone(), self.show(self.number(a, &base)?, &u), self.show(self.number(a, &r)?, &u), if !holds { "missed" } else if tight { "just met" } else { "met with room" }.into()]);
        }
        if let Some(o) = objective {
            let (Objective::Minimize(e, text) | Objective::Maximize(e, text)) = o;
            let u = self.unit_of(e);
            rows.push(vec![format!("{} {text}", if matches!(o, Objective::Minimize(..)) { "minimize" } else { "maximize" }), self.show(self.number(e, &base)?, &u), self.show(self.number(e, &r)?, &u), String::new()]);
        }
        let changes: Vec<(String, f64, String)> = params.iter().map(|i| (prog.params[*i].name.clone(), prog.params[*i].unit.as_ref().map_or(p[*i], |u| u.show(p[*i])), self.show_param(*i, p[*i]))).collect();
        let edges: Vec<String> = params.iter().zip(&t.x).filter(|(_, x)| **x < 1e-6 || **x > 1.0 - 1e-6).map(|(i, x)| format!("{} is at the {} end of its range, so a wider range might do better.", prog.params[*i].name, if *x < 0.5 { "low" } else { "high" })).collect();
        let head = if t.ok() {
            format!("Set {}.", params.iter().zip(&changes).map(|(i, c)| format!("{} to {} (now {})", c.0, c.2, self.show_param(*i, self.p[*i]))).collect::<Vec<_>>().join(", "))
        } else if flat {
            let what: Vec<String> = goals.iter().filter_map(|g| if let Goal::Cmp { a, .. } = g { Some(self.said(a)) } else { None }).collect();
            format!("Not decided. None of {} tries reached {}, and {} hardly moved between them, so nothing showed me where to look. A value that works may be hidden in a narrow range I stepped over.", self.runs.load(Ordering::Relaxed), goal_said(false), what.first().map_or("the result".into(), |w| w.clone()))
        } else {
            format!("I found no way to reach {} by changing {names} within {} allowed range{}, in {} tries. The closest has {}.", goal_said(false), if params.len() == 1 { "its" } else { "their" }, if params.len() == 1 { "" } else { "s" }, self.runs.load(Ordering::Relaxed), changes.iter().map(|c| format!("{} = {}", c.0, c.2)).collect::<Vec<_>>().join(", "))
        };
        let mut parts = vec![Part::Table { title: "What that does".into(), head: vec!["".into(), "now".into(), "then".into(), "".into()], rows }];
        if !scan.is_empty() {
            if let Some(c) = self.scan_curve(params[0], objective, goals, &scan) {
                parts.push(c);
            }
        }
        if t.ok() {
            parts.extend(self.slipping(goals, &r).map(Part::Warning));
        }
        parts.extend(edges.into_iter().filter(|_| !t.ok() || objective.is_some()).map(Part::Text));
        let mut a = self.answer(head, parts);
        a.ok = Some(t.ok());
        if flat {
            a.ok = None;
            a.undecided = true;
            a.trial.push(Check { name: "A wider search", fate: Fate::Open, text: format!("{} missed too, all by nearly the same amount. With no slope to follow, more tries like these can't settle it. Give {} a narrower range around where you expect an effect, and ask again.", if params.len() == 1 { "Looking between the first tries" } else { "The corners of the ranges and a denser spread of designs" }, if params.len() == 1 { names.clone() } else { "the parameters".into() }) });
        } else if !t.ok() {
            a.trial.push(Check { name: "A wider search", fate: Fate::Held, text: format!("{} found nothing that works either. That is a search, not a proof that nothing would.", if params.len() == 1 { "Looking between the first tries, and closely around the best of them," } else { "The corners of the ranges, a denser spread of designs, and a walk downhill from the five most promising" }) });
        }
        a.found = Some(params.iter().map(|i| (*i, p[*i])).collect());
        a.changes = if t.ok() { changes } else { vec![] };
        Ok(a)
    }

    /// How the thing asked about follows a single parameter across its range.
    fn scan_curve(&self, i: usize, objective: Option<&Objective>, goals: &[Goal], scan: &[Tried]) -> Option<Part> {
        let q = &self.m.c.prog.params[i];
        let u = q.unit.clone().unwrap_or_else(Unit::none);
        let (e, limit) = match (goals.first(), objective) {
            (Some(Goal::Cmp { a, b, .. }), _) => (a, Some(b)),
            (_, Some(Objective::Minimize(e, _) | Objective::Maximize(e, _))) => (e, None),
            _ => return None,
        };
        let eu = self.unit_of(e);
        let xs: Vec<f64> = scan.iter().map(|t| q.lo + t.x[0] * (q.hi - q.lo)).collect();
        let points: Vec<(f64, f64)> = each(&xs, |v| {
            let mut p = self.p.clone();
            p[i] = *v;
            self.plain(&p).ok().and_then(|r| self.number(e, &r).ok()).map(|y| (u.show(*v), eu.show(y)))
        })
        .into_iter()
        .flatten()
        .collect();
        let base = self.plain(&self.p).ok()?;
        let label = |n: &str, u: &Unit| if u.label.is_empty() { n.to_string() } else { format!("{n} ({})", u.label) };
        Some(Part::Curve { title: format!("{} across the range of {}", cap(&self.said(e)), q.name), x: label(&q.name, &u), y: label(&self.said(e), &eu), series: vec![Series { name: self.said(e), points, dots: false }], limit: limit.and_then(|b| self.number(b, &base).ok()).map(|v| eu.show(v)) })
    }

    // ---- fitting data ------------------------------------------------------------------------------

    pub(crate) fn fit(&self, params: &[usize], goals: &[Goal], span: Span) -> Res<Answer> {
        let rough = self.fit_from(params, goals, span, None)?;
        let Some(found) = &rough.found else { return Ok(rough) };
        // The search tolerates errors in time that clean data would show. The last stretch
        // doesn't, or they would end up in the constants.
        let close: Vec<f64> = found.iter().map(|f| f.1).collect();
        let me = self.tight();
        let fine = me.fit_from(params, goals, span, Some(&close));
        self.owe(&me);
        fine
    }
    pub(crate) fn tight(&self) -> Asker<'a> {
        let mut me = self.at(self.p.clone());
        me.loose = 0.04;
        me
    }

    /// Fits from a spread of starts, or only from one that is known to be close.
    pub(crate) fn fit_from(&self, params: &[usize], goals: &[Goal], span: Span, close: Option<&[f64]>) -> Res<Answer> {
        let prog = &self.m.c.prog;
        if goals.iter().any(|g| !matches!(g, Goal::Fits { .. })) {
            return Err(Diag::new("Fitting data can't be combined with other goals.", span).hint("Ask two questions instead: fit first, then find."));
        }
        // (watch, time, measured, how much one unit of it counts)
        let mut data: Vec<(usize, f64, f64, f64)> = vec![];
        for g in goals {
            let Goal::Fits { watch, span } = g else { continue };
            let Some(Sym::Watch(w)) = self.m.c.syms.get(watch) else { continue };
            for d in prog.data.iter().filter(|d| &d.watch == watch) {
                let (lo, hi) = d.points.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.1), b.max(p.1)));
                let s = (hi - lo).max(hi.abs() * 1e-3).max(1e-12);
                if d.points.iter().any(|p| p.0 > prog.run.duration * (1.0 + 1e-9)) {
                    return Err(Diag::new(format!("Some of the data for {watch} is later than the end of the run."), *span).hint(format!("Make the run longer: run {}.", num(d.points.last().unwrap().0))));
                }
                data.extend(d.points.iter().map(|p| (*w, p.0, p.1, 1.0 / s)));
            }
        }
        let n = params.len();
        if data.len() < n {
            return Err(Diag::new(format!("There are {} measurements for {} unknowns, which is too few.", data.len(), n), span));
        }
        let span_of = |k: usize| prog.params[params[k]].hi - prog.params[params[k]].lo;
        let at = |x: &[f64]| -> Vec<f64> {
            let mut p = self.p.clone();
            params.iter().enumerate().for_each(|(k, i)| p[*i] = prog.params[*i].lo + x[k] * span_of(k));
            p
        };
        let miss = |x: &[f64]| -> Option<Vec<f64>> {
            let r = self.plain(&at(x)).ok()?;
            Some(data.iter().map(|(w, t, v, s)| (r.pick(*w, &How::At(*t)).value - v) * s).collect())
        };
        let cost = |r: &[f64]| r.iter().map(|r| r * r).sum::<f64>();
        let jac = |x: &[f64]| -> Option<Vec<Vec<f64>>> {
            let probes: Vec<(usize, f64)> = (0..n).flat_map(|k| [(k, (x[k] + 1e-3).min(1.0)), (k, (x[k] - 1e-3).max(0.0))]).collect();
            let got = each(&probes, |(k, v)| {
                let mut y = x.to_vec();
                y[*k] = *v;
                miss(&y)
            });
            (0..n).map(|k| {
                let (a, b) = (got[2 * k].as_ref()?, got[2 * k + 1].as_ref()?);
                let w = probes[2 * k].1 - probes[2 * k + 1].1;
                Some(a.iter().zip(b).map(|(a, b)| (a - b) / w).collect())
            }).collect()
        };
        // Starting from where things stand, and from a spread of other places, keeps it from
        // settling in a bad valley.
        self.step("Looking around", 0.05)?;
        let x0: Vec<f64> = params.iter().map(|i| ((self.p[*i] - prog.params[*i].lo) / (prog.params[*i].hi - prog.params[*i].lo)).clamp(0.0, 1.0)).collect();
        let mut starts = vec![x0];
        match close {
            Some(v) => starts = vec![v.iter().zip(params).map(|(v, i)| (v - prog.params[*i].lo) / (prog.params[*i].hi - prog.params[*i].lo)).collect()],
            None => starts.extend((0..12 * n).map(|k| (0..n).map(|d| halton(k + 1, d)).collect::<Vec<f64>>())),
        }
        let mut seen: Vec<(f64, Vec<f64>)> = each(&starts, |x| miss(x).map(|r| (cost(&r), x.clone()))).into_iter().flatten().collect();
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, mut x)) = seen.into_iter().next() else { return Err(Diag::plain("Every value I tried made the world blow up.")) };
        let mut r = miss(&x).unwrap();
        let mut damp = 1e-3;
        for k in 0..25 {
            self.step("Fitting", 0.2 + 0.03 * k as f64)?;
            let Some(j) = jac(&x) else { break };
            let mut moved = false;
            for _ in 0..8 {
                let mut a: Vec<Vec<f64>> = (0..n).map(|i| (0..n).map(|q| j[i].iter().zip(&j[q]).map(|(a, b)| a * b).sum()).collect()).collect();
                (0..n).for_each(|i| a[i][i] *= 1.0 + damp);
                let g: Vec<f64> = (0..n).map(|i| -j[i].iter().zip(&r).map(|(a, b)| a * b).sum::<f64>()).collect();
                let Some(inv) = invert(&a) else { break };
                let y: Vec<f64> = (0..n).map(|i| (x[i] + (0..n).map(|q| inv[i][q] * g[q]).sum::<f64>()).clamp(0.0, 1.0)).collect();
                match miss(&y) {
                    Some(s) if cost(&s) < cost(&r) => {
                        moved = cost(&r) - cost(&s) > 1e-10 * cost(&r) && x.iter().zip(&y).any(|(a, b)| (a - b).abs() > 1e-7);
                        x = y;
                        r = s;
                        damp = (damp * 0.2).max(1e-9);
                        break;
                    }
                    _ => damp *= 6.0,
                }
            }
            if !moved {
                break;
            }
        }
        let j = jac(&x).unwrap_or_default();
        let free = data.len().saturating_sub(n).max(1) as f64;
        let var = cost(&r) / free;
        let inv = if j.len() == n { invert(&(0..n).map(|i| (0..n).map(|q| j[i].iter().zip(&j[q]).map(|(a, b)| a * b).sum()).collect()).collect::<Vec<Vec<f64>>>()) } else { None };
        let p = at(&x);
        let mut rows = vec![];
        let mut changes = vec![];
        let mut parts = vec![];
        let mut errors = vec![];
        for (k, i) in params.iter().enumerate() {
            let q = &prog.params[*i];
            let u = q.unit.clone().unwrap_or_else(Unit::none);
            let se = inv.as_ref().map(|v| (v[k][k] * var).sqrt() * span_of(k) / u.factor);
            errors.push(se.unwrap_or(0.0) * u.factor);
            let shown = u.show(p[*i]);
            // As many digits as the error bar deserves.
            let digits = se.filter(|s| *s > 0.0).map_or(4, |s| ((shown.abs() / s).log10().floor() as i64 + 2).clamp(2, 8) as usize);
            rows.push(vec![q.name.clone(), self.show_param(*i, self.p[*i]), format!("{} +- {}{}", sig(shown, digits), se.map_or("unknown".into(), |s| sig(s, 2)), if u.label.is_empty() { String::new() } else { format!(" {}", u.label) })]);
            changes.push((q.name.clone(), sig(shown, digits).parse().unwrap_or(shown), self.show(u.si(sig(shown, digits).parse().unwrap_or(shown)), &u)));
            if x[k] < 1e-6 || x[k] > 1.0 - 1e-6 {
                parts.push(Part::Warning(format!("{} ended up at the edge of its range. Widen the range and try again.", q.name)));
            }
        }
        if let Some(v) = &inv {
            for a in 0..n {
                for b in 0..a {
                    let c = v[a][b] / (v[a][a] * v[b][b]).sqrt();
                    if c.abs() > 0.95 {
                        parts.push(Part::Warning(format!("This data can hardly tell {} and {} apart: {} is almost as good.", prog.params[params[b]].name, prog.params[params[a]].name, if c > 0.0 { "raising both together" } else { "raising one and lowering the other" })));
                    }
                }
            }
        }
        let run = self.plain(&p)?;
        let mut first = String::new();
        for g in goals {
            let Goal::Fits { watch, .. } = g else { continue };
            let Some(Sym::Watch(w)) = self.m.c.syms.get(watch) else { continue };
            let (u, tu) = (&self.m.c.watch_units[*w], self.time_unit());
            let pts: Vec<(f64, f64)> = data.iter().filter(|d| d.0 == *w).map(|d| (d.1, d.2)).collect();
            let mean = pts.iter().map(|p| p.1).sum::<f64>() / pts.len() as f64;
            let sse: f64 = pts.iter().map(|p| (run.pick(*w, &How::At(p.0)).value - p.1).powi(2)).sum();
            let sst: f64 = pts.iter().map(|p| (p.1 - mean).powi(2)).sum();
            let rms = (sse / pts.len() as f64).sqrt();
            if first.is_empty() {
                first = format!("The typical miss is {}, and it explains {:.2}% of the variation in {watch}.", self.show_diff(rms, u), 100.0 * (1.0 - sse / sst.max(1e-300)));
            }
            if let Part::Curve { title, x, y, mut series, .. } = self.curve_of(*w, &run, None) {
                series[0].name = "this world".into();
                series.push(Series { name: "measured".into(), points: pts.iter().map(|p| (tu.show(p.0), u.show(p.1))).collect(), dots: true });
                parts.push(Part::Curve { title: title.replace("over time", "against the data"), x, y, series, limit: None });
            }
        }
        let head = format!("The best fit has {}. {first}", rows.iter().map(|r| format!("{} = {}", r[0], r[2])).collect::<Vec<_>>().join(" and "));
        parts.insert(0, Part::Table { title: "Fitted values, with one standard error".into(), head: vec!["parameter".into(), "now".into(), "best fit".into()], rows });
        let mut a = self.answer(head, parts);
        a.changes = changes;
        a.ok = Some(true);
        a.found = Some(params.iter().map(|i| (*i, p[*i])).collect());
        a.errors = errors;
        Ok(a)
    }

    // ---- find where ------------------------------------------------------------------------------------

    /// Each round spends part of the budget on the cells whose change would help most
    /// according to the backward pass, reruns the world with them changed, and asks again.
    /// Once the goal is met, whatever it can do without is handed back.
    fn find_where(&self, field: &str, value: &Expr, within: Option<&Shape>, budget: f64, objective: Option<&Objective>, goals: &[Goal]) -> Res<Answer> {
        let m = &self.m;
        let (g, prog) = (&m.l.grid, &m.c.prog);
        let fi = prog.fields.iter().position(|f| f.name == field).unwrap();
        let slot = m.l.slots.iter().position(|s| s.field == fi && !s.velocity).unwrap();
        let to = crate::check::constant(value, &m.c.syms, &prog.lets, &self.p).ok_or_else(|| Diag::new("Here I can only place a plain number.", value.span))?;
        let walls = m.walls(&self.p);
        let n = g.count();
        let area = |i: usize| g.cells.as_ref().map_or(1.0, |c| c.area[i]);
        let land: f64 = (0..n).filter(|i| !walls[*i]).map(area).sum();
        self.step("Running the world as it is", 0.01)?;
        let base = self.tape(&self.p)?;
        let start = base.slot_start(slot);
        let inside = |s: &Shape, i: usize| crate::geometry::inside(&m.c, g, &self.p, s, i);
        // Unless told where, stay out of the places being measured: changing those is cheating.
        let mut zones: Vec<&Shape> = vec![];
        for gl in goals {
            if let Goal::Cmp { a, .. } = gl {
                walk(a, &mut |e| {
                    if let EK::Name(n, _) | EK::Reading(n, _) = &e.k {
                        if let Some(Sym::Watch(w)) = m.c.syms.get(n) {
                            zones.extend(prog.watches[*w].within.as_ref());
                        }
                    }
                });
            }
        }
        let free: Vec<bool> = (0..n).map(|i| !walls[i] && within.map_or_else(|| !zones.iter().any(|z| inside(z, i)), |w| inside(w, i)) && (start[i] - to).abs() > 1e-9 * to.abs().max(1.0)).collect();
        let sign = if matches!(objective, Some(Objective::Maximize(..))) { 1.0 } else { -1.0 };
        let score = |r: &Run| -> Res<(bool, f64)> {
            let mut worst = f64::INFINITY;
            for gl in goals {
                worst = worst.min(self.margin(gl, r, &self.p)?.0);
            }
            let f = match objective {
                Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) => sign * self.number(e, r)?,
                None => worst,
            };
            Ok((worst >= 0.0, if worst < 0.0 && objective.is_some() { worst - 1e6 } else { f }))
        };
        let go = |cells: &[u32]| -> Res<Run> {
            let mut share = vec![0.0; n];
            cells.iter().for_each(|i| share[*i as usize] = 1.0);
            self.run(&self.p, Opts { tape: true, place: Some(Arc::new(Placed { slot, share, value: vec![to; n] })), ..Default::default() })
        };
        let spent = |c: &[u32]| c.iter().map(|i| area(*i as usize)).sum::<f64>() / land;
        // Influence of each cell's start on what is wanted. Earlier moments are included,
        // because they still carry a signal once the end has saturated.
        let look = |r: &mut Run| -> Res<Vec<f64>> {
            let mut leaves = vec![];
            let short: Vec<&Goal> = goals.iter().filter(|g| objective.is_none() || self.margin(g, r, &self.p).is_ok_and(|m| m.0 < 0.0)).collect();
            for gl in short {
                leaves = join(&leaves, 1.0, &self.margin(gl, r, &self.p)?.1, 1.0);
            }
            if leaves.is_empty() {
                if let Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)) = objective {
                    leaves = join(&self.value(e, r, &self.p)?.1, sign, &[], 0.0);
                }
            }
            let more: Vec<(Leaf, f64)> = leaves.iter().filter_map(|(l, v)| if let Leaf::Read(w, How::End) = l { Some((5..10).map(|j| (Leaf::Read(*w, How::At(r.end * j as f64 / 10.0)), v * 0.3)).collect::<Vec<_>>()) } else { None }).flatten().collect();
            leaves.extend(more);
            let b = self.slopes_of(&leaves, r, false)?;
            Ok((0..n).map(|i| b.start[slot][i] * (to - start[i]) / area(i)).collect())
        };
        let near = |i: usize, f: &mut dyn FnMut(usize)| crate::geometry::beside(g, i, f);
        let (mut ok, before) = score(&base)?;
        let mut best: (Vec<u32>, f64, bool) = (vec![], before, ok);
        let mut r = base;
        let mut chosen: Vec<u32> = vec![];
        let mut designs: Vec<(String, Vec<u32>)> = vec![];
        let mut race: Vec<Vec<String>> = vec![];
        let mut beaten = None;
        let site = self.site(fi, slot, to, within, budget, objective, goals, &r)?;
        const ROUNDS: usize = 10;
        for round in 0..ROUNDS {
            if ok && objective.is_none() || objective.is_some() && goals.is_empty() {
                break;
            }
            self.step(&format!("Placing, round {}", round + 1), 0.03 + 0.5 * round as f64 / ROUNDS as f64)?;
            let mut touching = vec![1.0; n];
            chosen.iter().for_each(|i| near(*i as usize, &mut |a| near(a, &mut |b| {
                touching[a] = 3.0;
                touching[b] = 3.0;
            })));
            let gain = look(&mut r)?;
            let has: std::collections::HashSet<u32> = chosen.iter().copied().collect();
            let mut order: Vec<usize> = (0..n).filter(|i| free[*i] && !has.contains(&(*i as u32)) && gain[*i] > 0.0).collect();
            order.sort_by(|a, b| (gain[*b] * touching[*b]).total_cmp(&(gain[*a] * touching[*a])));
            let (mut used, cap) = (spent(&chosen), budget * (round + 1) as f64 / ROUNDS as f64);
            for i in order {
                if used >= cap || used + area(i) / land > budget + 1e-12 {
                    break;
                }
                chosen.push(i as u32);
                used += area(i) / land;
            }
            r = go(&chosen)?;
            let s = score(&r)?;
            ok = s.0;
            if s.1 > best.1 {
                best = (chosen.clone(), s.1, s.0);
            }
        }
        let split = |cells: &[u32], size: usize| -> Vec<Vec<u32>> {
            let mut left: std::collections::BTreeSet<u32> = cells.iter().copied().collect();
            let mut out = vec![];
            while let Some(first) = left.pop_first() {
                let (mut queue, mut c) = (std::collections::VecDeque::from([first]), vec![]);
                while let Some(i) = queue.pop_front() {
                    c.push(i);
                    if c.len() >= size {
                        break;
                    }
                    near(i as usize, &mut |a| {
                        if left.remove(&(a as u32)) {
                            queue.push_back(a as u32);
                        }
                        near(a, &mut |b| {
                            if left.remove(&(b as u32)) {
                                queue.push_back(b as u32);
                            }
                        });
                    });
                }
                left.extend(queue);
                out.push(c);
            }
            out.sort_by_key(|c| std::cmp::Reverse(c.len()));
            out
        };
        if objective.is_none() {
            // The slope can wander from one good idea to another and pay for both. Take each
            // piece it built, finish that one alone, and keep it if it does the job on less.
            for piece in split(&best.0, usize::MAX).into_iter().take(2) {
                if best.2 && piece.len() == best.0.len() {
                    break;
                }
                let step = (piece.len() as f64 * 0.12).ceil().max(3.0) as usize;
                let mut cells = piece;
                let mut r = go(&cells)?;
                for j in 0..16 {
                    self.step("Finishing one idea at a time", 0.55 + 0.01 * j as f64)?;
                    if score(&r)?.0 {
                        break;
                    }
                    let gain = look(&mut r)?;
                    let has: std::collections::HashSet<u32> = cells.iter().copied().collect();
                    let mut edge = std::collections::BTreeSet::new();
                    cells.iter().for_each(|i| near(*i as usize, &mut |a| near(a, &mut |b| [a, b].iter().for_each(|c| {
                        if free[*c] && !has.contains(&(*c as u32)) {
                            edge.insert(*c);
                        }
                    }))));
                    let mut edge: Vec<usize> = edge.into_iter().collect();
                    edge.sort_by(|a, b| gain[*b].total_cmp(&gain[*a]));
                    let mut more = cells.clone();
                    more.extend(edge.iter().take(step).map(|i| *i as u32));
                    if spent(&more) > if best.2 { spent(&best.0) } else { budget + 1e-9 } {
                        break;
                    }
                    cells = more;
                    r = go(&cells)?;
                }
                let s = score(&r)?;
                if if s.0 { !best.2 || spent(&cells) <= spent(&best.0) } else { !best.2 && s.1 > best.1 } {
                    best = (cells, s.1, s.0);
                }
            }
            if best.2 {
                // Hand back what isn't needed: whole pieces first, then ever smaller patches.
                for parts in [1usize, 6, 14, 24] {
                    let size = if parts == 1 { usize::MAX } else { best.0.len().div_ceil(parts).max(1) };
                    let pieces = split(&best.0, size);
                    if parts == 1 && pieces.len() < 2 {
                        continue;
                    }
                    let mut todo = pieces;
                    while !todo.is_empty() {
                        self.step("Handing back what isn't needed", 0.75 + 0.05 * (parts as f64).log2())?;
                        // Try dropping each of them from the present best, side by side.
                        let batch: Vec<Vec<u32>> = todo.drain(..todo.len().min(8)).collect();
                        let trials = each(&batch, |piece| {
                            let drop: std::collections::HashSet<u32> = piece.iter().copied().collect();
                            let c: Vec<u32> = best.0.iter().copied().filter(|i| !drop.contains(i)).collect();
                            go(&c).ok().and_then(|r| score(&r).ok()).filter(|s| s.0).map(|_| drop)
                        });
                        let mut gone: Vec<std::collections::HashSet<u32>> = trials.into_iter().flatten().collect();
                        // Pieces that can go one at a time may not all go together.
                        while !gone.is_empty() {
                            let c: Vec<u32> = best.0.iter().copied().filter(|i| !gone.iter().any(|g| g.contains(i))).collect();
                            if let Some(s) = go(&c).ok().and_then(|r| score(&r).ok()).filter(|s| s.0) {
                                best = (c, s.1, true);
                                break;
                            }
                            let keep = gone.len() / 2;
                            gone.truncate(keep);
                        }
                    }
                }
            }
        } else {
            // Plain shapes a person would try first, and a design grown from an even spread.
            // Whatever is best of all of them goes on to the last round.
            let mut plain: Vec<(String, Vec<u32>, f64, bool)> = self.plain_shapes(&site, 6, 0.55)?.into_iter().map(|(n, c, s)| (n, c, s.1, s.0)).collect();
            for (name, cells) in self.grow(&site, fi, within, budget, objective, goals, plain.first().map(|p| (p.1.as_slice(), p.2)))? {
                let s = score(&go(&cells)?)?;
                designs.push((name.into(), cells.clone()));
                if s.1 > best.1 {
                    best = (cells, s.1, s.0);
                }
            }
            plain.sort_by(|a, b| b.2.total_cmp(&a.2));
            if let Some(p) = plain.first() {
                if p.2 > best.1 {
                    best = (p.1.clone(), p.2, p.3);
                }
                designs = vec![(p.0.clone(), p.1.clone())];
            }
            // Trade the least useful placed cells for the most useful empty ones. Trades are
            // compared with longer steps, and the winner is run in full.
            let mut quick = self.at(self.p.clone());
            quick.loose = 10.0;
            let try_out = |cells: &[u32], tape: bool| -> Res<Run> {
                let mut share = vec![0.0; n];
                cells.iter().for_each(|i| share[*i as usize] = 1.0);
                quick.run(&self.p, Opts { tape, place: Some(Arc::new(Placed { slot, share, value: vec![to; n] })), ..Default::default() })
            };
            let mut now = best.0.clone();
            for k in 0..8 {
                self.step("Trading cells", 0.88 + 0.01 * k as f64)?;
                let mut r = try_out(&now, true)?;
                let here = score(&r)?.1;
                let gain = look(&mut r)?;
                let has: std::collections::HashSet<u32> = now.iter().copied().collect();
                let mut give: Vec<u32> = now.clone();
                give.sort_by(|a, b| gain[*a as usize].total_cmp(&gain[*b as usize]));
                let mut take: Vec<usize> = (0..n).filter(|i| free[*i] && !has.contains(&(*i as u32)) && gain[*i] > 0.0).collect();
                take.sort_by(|a, b| gain[*b].total_cmp(&gain[*a]));
                let trials = each(&[6usize, 16, 50], |part| {
                    let count = (now.len() / part).max(1);
                    let pairs: Vec<(u32, usize)> = give.iter().copied().zip(take.iter().copied()).take(count).filter(|(g, t)| gain[*g as usize] < gain[*t]).collect();
                    if pairs.is_empty() {
                        return None;
                    }
                    let out: std::collections::HashSet<u32> = pairs.iter().map(|p| p.0).collect();
                    let mut c: Vec<u32> = now.iter().copied().filter(|i| !out.contains(i)).collect();
                    c.extend(pairs.iter().map(|p| p.1 as u32));
                    // Irregular cells differ in size, so a trade may cost a little more.
                    while spent(&c) > budget + 1e-9 {
                        c.pop();
                    }
                    let s = try_out(&c, false).and_then(|r| score(&r)).ok()?;
                    Some((c, s.1))
                });
                let Some(top) = trials.into_iter().flatten().max_by(|a, b| a.1.total_cmp(&b.1)).filter(|t| t.1 > here) else { break };
                let slight = top.1 - here < 1e-4 * here.abs();
                now = top.0;
                if slight {
                    break;
                }
            }
            self.owe(&quick);
            let s = score(&go(&now)?)?;
            if s.1 > best.1 {
                best = (now, s.1, s.0);
            }
        }
        if objective.is_none() && !best.0.is_empty() {
            // Could something plain have done the same with less?
            let less = if best.2 { 0.95 * spent(&best.0) } else { budget };
            let lean = Site { budget: less, ..site.clone() };
            for (name, cells, s) in self.plain_shapes(&lean, 5, 0.92)? {
                designs.push((name.clone(), cells.clone()));
                if s.0 && beaten.is_none() {
                    beaten = Some(name);
                    best = (cells, s.1, true);
                }
            }
            designs.truncate(1);
        }
        let after = go(&best.0)?;
        let base = self.plain(&self.p)?;
        if let (Some(Objective::Minimize(e, _) | Objective::Maximize(e, _)), Some((name, cells))) = (objective, designs.first()) {
            let u = self.unit_of(e);
            race.push(vec!["this design".into(), self.show(self.number(e, &after)?, &u)]);
            race.push(vec![format!("best plain shape: {name}"), self.show(self.number(e, &go(cells)?)?, &u)]);
            race.push(vec!["nothing at all".into(), self.show(self.number(e, &base)?, &u)]);
            if best.0 == *cells {
                beaten = Some(name.clone());
            }
        }
        // Did anything say where to put it? If no place matters to first order, the search was blind.
        let blind = !best.2 && objective.is_none() && {
            let mut r = self.tape(&self.p)?;
            let gap = goals.iter().map(|g| self.margin(g, &r, &self.p).map(|m| (-m.0).max(0.0))).collect::<Res<Vec<f64>>>()?.into_iter().fold(0.0, f64::max);
            let pull: f64 = look(&mut r)?.iter().enumerate().filter(|(i, _)| free[*i]).map(|(i, g)| g.abs() * area(i)).sum();
            pull < 1e-3 * gap
        };
        let fu = prog.fields[fi].unit.clone().unwrap_or_else(Unit::none);
        let shown = self.show(to, &fu);
        let mut rows = vec![];
        let mut list: Vec<(String, &Expr)> = vec![];
        for gl in goals {
            if let Goal::Cmp { a, text, .. } = gl {
                if !list.iter().any(|l| &l.0 == text) {
                    list.push((text.clone(), a));
                }
            }
        }
        if let Some(Objective::Minimize(e, t) | Objective::Maximize(e, t)) = objective {
            list.push((format!("{} {t}", if sign > 0.0 { "maximize" } else { "minimize" }), e));
        }
        for (t, e) in list {
            let u = self.unit_of(e);
            rows.push(vec![t, self.show(self.number(e, &base)?, &u), self.show(self.number(e, &after)?, &u)]);
        }
        let goal_text = goals.iter().map(|g| self.goal_text(g)).collect::<Vec<_>>().join(" and ");
        let share = spent(&best.0) * 100.0;
        let head = if best.0.is_empty() && best.2 && objective.is_none() {
            format!("Nothing needs to change: {goal_text} already holds.")
        } else if best.2 {
            format!("Set {field} = {shown} on {:.1}% of the world ({}), as marked.", share, plural(best.0.len(), "cell"))
        } else if blind {
            format!("Not decided. None of {} tries reached {goal_text}, and no place seemed to matter more than any other, so nothing showed me where to put {field} = {shown}.", self.runs.load(Ordering::Relaxed))
        } else {
            format!("I found no way to reach {goal_text} using {:.1}% of the world, in {} tries. The best I found is marked.", budget * 100.0, self.runs.load(Ordering::Relaxed))
        };
        let mut parts = vec![Part::Table { title: "What that does".into(), head: vec!["".into(), "now".into(), "then".into()], rows }];
        let raced = !race.is_empty();
        if raced {
            parts.push(Part::Table { title: "Against what a person might try first, with the same amount".into(), head: vec!["".into(), String::new()], rows: race });
        }
        if best.2 {
            parts.extend(self.slipping(goals, &after).map(Part::Warning));
        }
        let mut a = self.answer(head, parts);
        a.ok = if blind { None } else { Some(best.2) };
        a.undecided = blind;
        if blind {
            a.trial.push(Check { name: "A race against plain shapes", fate: Fate::Open, text: "Bars, blocks, edges and rings all missed as well. With no slope to follow, that settles nothing.".into() });
        } else if !designs.is_empty() {
            a.trial.push(match beaten {
                Some(name) => Check { name: "A race against plain shapes", fate: Fate::Mended, text: format!("A plain shape did better than anything I grew, so it is the answer: {name}.") },
                None if raced => Check { name: "A race against plain shapes", fate: Fate::Held, text: format!("Bars, plates, blocks and edges of the same amount all do worse. The best of them was {}.", designs[0].0) },
                None if best.2 => Check { name: "A race against plain shapes", fate: Fate::Held, text: "No bar, block, edge or ring does the job with 5% less.".into() },
                None => Check { name: "A race against plain shapes", fate: Fate::Held, text: "No bar, block, edge or ring does the job with this much either. That is a search, not a proof.".into() },
            });
        }
        a.designs = designs;
        a.place = Some(Place2 { field: field.into(), value: shown, placed: Arc::new(best.0.iter().map(|i| (*i as usize, to)).collect()), cells: best.0 });
        Ok(a)
    }

    // ---- compare ---------------------------------------------------------------------------------------------

    fn compare(&self, cases: Vec<(String, Vec<f64>)>, first: &str, then: Option<&Question>) -> Res<(Vec<Vec<String>>, Vec<String>, Vec<Option<Run>>, Vec<Option<Answer>>)> {
        let prog = &self.m.c.prog;
        let done = AtomicUsize::new(0);
        let n = cases.len();
        if let Some(q) = then {
            let Ask::Find { params, objective, .. } = &q.ask else { return Err(Diag::new("After a comparison I can only do a \"find\" with params.", q.span)) };
            // Each find uses every core already, so they go one after another.
            let mut rows = vec![];
            let mut answers = vec![];
            for (k, (name, p)) in cases.iter().enumerate() {
                self.step(&format!("Solving for {name}"), k as f64 / n as f64)?;
                let sub = self.at(p.clone());
                let a = sub.ask(q);
                self.owe(&sub);
                let mut row = vec![name.clone()];
                match &a {
                    Ok(a) => {
                        for (pn, _) in params {
                            let now = self.param(pn);
                            row.push(match a.ok {
                                Some(true) => a.changes.iter().find(|c| &c.0 == pn).map_or_else(|| format!("{} (no change)", self.show_param(now, p[now])), |c| c.2.clone()),
                                _ => "not reachable".into(),
                            });
                        }
                        if let Some(Part::Table { rows, .. }) = a.parts.first() {
                            row.extend(rows.iter().map(|r| r[2].clone()));
                        }
                    }
                    Err(e) => row.push(e.msg.clone()),
                }
                rows.push(row);
                answers.push(a.ok());
            }
            let mut head = vec![first.to_string()];
            head.extend(params.iter().map(|p| p.0.clone()));
            if let Some(Part::Table { rows, .. }) = answers.iter().flatten().find_map(|a| a.parts.first()) {
                head.extend(rows.iter().map(|r| r[0].clone()));
            } else {
                let _ = objective;
            }
            rows.iter_mut().for_each(|r| r.resize(head.len(), "-".into()));
            return Ok((rows, head, vec![], answers));
        }
        let runs: Vec<Option<Run>> = each(&cases, |(_, p)| {
            let r = self.plain(p).ok();
            let _ = self.step("Running each of them", done.fetch_add(1, Ordering::Relaxed) as f64 / n as f64);
            r
        });
        self.step("Writing it down", 1.0)?;
        let rows = cases
            .iter()
            .zip(&runs)
            .map(|((name, _), r)| {
                std::iter::once(name.clone())
                    .chain((0..prog.watches.len()).map(|w| r.as_ref().map_or("runs away".into(), |r| self.show(r.pick(w, &How::End).value, &self.m.c.watch_units[w]))))
                    .collect()
            })
            .collect();
        let head = std::iter::once(first.to_string()).chain(prog.watches.iter().map(|w| w.name.clone())).collect();
        Ok((rows, head, runs, vec![]))
    }

    fn compare_param(&self, i: usize, sweep: &Sweep, then: Option<&Question>) -> Res<Answer> {
        let q = &self.m.c.prog.params[i];
        let u = q.unit.clone().unwrap_or_else(Unit::none);
        let values: Vec<f64> = match sweep {
            Sweep::Values(v) => v.clone(),
            Sweep::Range(a, b, n) => (0..*n).map(|k| a + (b - a) * k as f64 / (n - 1) as f64).collect(),
        };
        let cases: Vec<(String, Vec<f64>)> = values.iter().map(|v| {
            let mut p = self.p.clone();
            p[i] = *v;
            (self.show(*v, &u), p)
        }).collect();
        let (rows, head, runs, answers) = self.compare(cases, &q.name, then)?;
        let label = |n: &str, u: &Unit| if u.label.is_empty() { n.to_string() } else { format!("{n} ({})", u.label) };
        let mut parts = vec![Part::Table { title: String::new(), head, rows }];
        let mut curve = |name: &str, uy: &Unit, pts: Vec<(f64, f64)>| {
            if pts.len() > 2 {
                parts.push(Part::Curve { title: format!("{name} against {}", q.name), x: label(&q.name, &u), y: label(name, uy), series: vec![Series { name: name.into(), points: pts, dots: false }], limit: None });
            }
        };
        let head = if let Some(Ask::Find { params, .. }) = then.map(|t| &t.ask) {
            for (k, (pn, _)) in params.iter().enumerate() {
                let up = self.m.c.prog.params[self.param(pn)].unit.clone().unwrap_or_else(Unit::none);
                let _ = k;
                curve(pn, &up, values.iter().zip(&answers).filter_map(|(v, a)| a.as_ref()?.changes.iter().find(|c| &c.0 == pn).map(|c| (u.show(*v), c.1))).collect());
            }
            format!("How the best {} moves as {} changes.", params.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(" and "), q.name)
        } else {
            for (w, x) in self.m.c.prog.watches.iter().enumerate().take(4) {
                let uy = &self.m.c.watch_units[w];
                curve(&x.name, uy, values.iter().zip(&runs).filter_map(|(v, r)| r.as_ref().map(|r| (u.show(*v), uy.show(r.pick(w, &How::End).value)))).collect());
            }
            format!("{} at {} of {}.", if self.m.c.prog.run.steady { "Where things settle" } else { "How things end up" }, plural(values.len(), "value"), q.name)
        };
        Ok(self.answer(head, parts))
    }

    fn compare_scenarios(&self, names: &[(String, Span)], then: Option<&Question>) -> Res<Answer> {
        let mut cases = vec![];
        if !names.iter().any(|n| n.0 == "now") {
            cases.push(("now".to_string(), self.p.clone()));
        }
        for (n, _) in names {
            cases.push((n.clone(), self.scenario(n)));
        }
        let (rows, head, ..) = self.compare(cases, "scenario", then)?;
        Ok(self.answer(format!("{} against how things are now.", names.iter().filter(|n| n.0 != "now").map(|n| cap(&n.0)).collect::<Vec<_>>().join(", ")), vec![Part::Table { title: String::new(), head, rows }]))
    }

    /// The parameters under a named scenario.
    pub fn scenario(&self, name: &str) -> Vec<f64> {
        let mut p = self.p.clone();
        if let Some(s) = self.m.c.prog.scenarios.iter().find(|s| s.name == name) {
            for (n, v, _) in &s.sets {
                p[self.param(n)] = *v;
            }
        }
        p
    }
}

/// Evenly spread points between 0 and 1.
pub(crate) fn halton(mut i: usize, d: usize) -> f64 {
    let b = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37][d % 12];
    let (mut f, mut r) = (1.0, 0.0);
    while i > 0 {
        f /= b as f64;
        r += f * (i % b) as f64;
        i /= b;
    }
    r
}

/// From even to normally distributed (Acklam's approximation, good to 1e-9).
fn bell(u: f64) -> f64 {
    let a = [-3.969683028665376e1, 2.209460984245205e2, -2.759285104469687e2, 1.38357751867269e2, -3.066479806614716e1, 2.506628277459239];
    let b = [-5.447609879822406e1, 1.615858368580409e2, -1.556989798598866e2, 6.680131188771972e1, -1.328068155288572e1];
    let c = [-7.784894002430293e-3, -3.223964580411365e-1, -2.400758277161838, -2.549732539343734, 4.374664141464968, 2.938163982698783];
    let d = [7.784695709041462e-3, 3.224671290700398e-1, 2.445134137142996, 3.754408661907416];
    let tail = |q: f64| ((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5];
    let under = |q: f64| (((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1.0;
    if u < 0.02425 {
        let q = (-2.0 * u.max(1e-12).ln()).sqrt();
        tail(q) / under(q)
    } else if u > 1.0 - 0.02425 {
        let q = (-2.0 * (1.0 - u).max(1e-12).ln()).sqrt();
        -tail(q) / under(q)
    } else {
        let (q, r) = (u - 0.5, (u - 0.5).powi(2));
        (((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q / (((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1.0)
    }
}

/// Inverts a small matrix by elimination with pivoting.
fn invert(a: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = a.len();
    let mut m: Vec<Vec<f64>> = a.iter().enumerate().map(|(i, r)| r.iter().copied().chain((0..n).map(|j| f64::from(i == j))).collect()).collect();
    for c in 0..n {
        let p = (c..n).max_by(|x, y| m[*x][c].abs().total_cmp(&m[*y][c].abs()))?;
        if m[p][c].abs() < 1e-300 || !m[p][c].is_finite() {
            return None;
        }
        m.swap(c, p);
        let d = m[c][c];
        m[c].iter_mut().for_each(|v| *v /= d);
        for r in 0..n {
            if r != c {
                let f = m[r][c];
                let row = m[c].clone();
                m[r].iter_mut().zip(row).for_each(|(a, b)| *a -= f * b);
            }
        }
    }
    Some(m.into_iter().map(|r| r[n..].to_vec()).collect())
}

/// min 1/2 d'Bd + g'd with a_i d >= need_i and lo <= d <= hi, by the method of multipliers.
/// Goals that can't all be met at once are missed as little as possible: their pull is capped.
fn small_qp(b: &[Vec<f64>], g: &[f64], a: &[Vec<f64>], need: &[f64], lo: &[f64], hi: &[f64]) -> (Vec<f64>, Vec<f64>) {
    let n = g.len();
    let mut d = vec![0.0; n];
    let mut mult = vec![0.0; a.len()];
    let big = a.iter().flatten().fold(1e-9f64, |m, v| m.max(v.abs()));
    let mut rho = 10.0 / (big * big);
    const CAP: f64 = 1e3;
    for outer in 0..60 {
        for _ in 0..200 {
            let mut most: f64 = 0.0;
            for i in 0..n {
                let mut s = g[i] + (0..n).map(|j| b[i][j] * d[j]).sum::<f64>();
                let mut h = b[i][i].max(1e-9);
                for (k, row) in a.iter().enumerate() {
                    let pull = (mult[k] + rho * (need[k] - row.iter().zip(&d).map(|(a, d)| a * d).sum::<f64>())).max(0.0);
                    s -= pull.min(CAP) * row[i];
                    if pull > 0.0 && pull < CAP {
                        h += rho * row[i] * row[i];
                    }
                }
                let new = (d[i] - s / h).clamp(lo[i], hi[i]);
                most = most.max((new - d[i]).abs());
                d[i] = new;
            }
            if most < 1e-11 {
                break;
            }
        }
        let mut worst: f64 = 0.0;
        for (k, row) in a.iter().enumerate() {
            let gap = need[k] - row.iter().zip(&d).map(|(a, d)| a * d).sum::<f64>();
            worst = worst.max(if mult[k] > 0.0 { gap.abs() } else { gap });
            mult[k] = (mult[k] + rho * gap).clamp(0.0, CAP);
        }
        if worst < 1e-8 {
            break;
        }
        if outer % 10 == 9 {
            rho *= 4.0;
        }
    }
    (d, mult)
}

/// Powell's damped BFGS update of the curvature, which keeps it positive.
fn update(b: &mut [Vec<f64>], x0: &[f64], x1: &[f64], g0: &(Vec<f64>, Vec<Vec<f64>>), g1: &(Vec<f64>, Vec<Vec<f64>>), mult: &[f64]) {
    let n = x0.len();
    let lag = |g: &(Vec<f64>, Vec<Vec<f64>>), i: usize| g.0[i] - g.1.iter().zip(mult).map(|(r, m)| r[i] * m.min(50.0)).sum::<f64>();
    let s: Vec<f64> = (0..n).map(|i| x1[i] - x0[i]).collect();
    let mut y: Vec<f64> = (0..n).map(|i| lag(g1, i) - lag(g0, i)).collect();
    let bs: Vec<f64> = (0..n).map(|i| (0..n).map(|j| b[i][j] * s[j]).sum()).collect();
    let sbs: f64 = s.iter().zip(&bs).map(|(a, b)| a * b).sum();
    let sy: f64 = s.iter().zip(&y).map(|(a, b)| a * b).sum();
    if sbs <= 1e-14 {
        return;
    }
    if sy < 0.2 * sbs {
        let t = 0.8 * sbs / (sbs - sy);
        y.iter_mut().zip(&bs).for_each(|(y, b)| *y = t * *y + (1.0 - t) * b);
    }
    let sy: f64 = s.iter().zip(&y).map(|(a, b)| a * b).sum();
    if sy <= 1e-14 {
        return;
    }
    for i in 0..n {
        for j in 0..n {
            b[i][j] += y[i] * y[j] / sy - bs[i] * bs[j] / sbs;
        }
    }
}

// ---- giving the answer ------------------------------------------------------------------------------------

impl Answer {
    pub fn json(&self) -> Value {
        let parts: Vec<Value> = self
            .parts
            .iter()
            .map(|p| match p {
                Part::Text(t) => json!({"kind": "text", "text": t}),
                Part::Warning(t) => json!({"kind": "warning", "text": t}),
                Part::Bars { title, base, unit, bars } => json!({"kind": "bars", "title": title, "base": base, "unit": unit,
                    "bars": bars.iter().map(|b| json!({"label": b.label, "line": b.line, "file": b.span.map(|s| s.file), "from": b.span.map(|s| s.start), "to": b.span.map(|s| s.end), "value": b.value, "change": b.change, "share": b.share, "text": num(b.value)})).collect::<Vec<_>>()}),
                Part::Table { title, head, rows } => json!({"kind": "table", "title": title, "head": head, "rows": rows}),
                Part::Curve { title, x, y, series, limit } => json!({"kind": "curve", "title": title, "x": x, "y": y, "limit": limit,
                    "series": series.iter().map(|s| json!({"name": s.name, "dots": s.dots, "points": s.points})).collect::<Vec<_>>()}),
            })
            .collect();
        json!({
            "question": self.question, "headline": self.headline, "parts": parts, "ok": self.ok, "runs": self.runs,
            "changes": self.changes.iter().map(|c| json!({"name": c.0, "value": c.1, "text": c.2})).collect::<Vec<_>>(),
            "trial": self.verdict().map(|(f, t)| json!({"fate": f.word(), "text": t, "checks": self.trial.iter().map(|c| json!({"name": c.name, "fate": c.fate.word(), "text": c.text})).collect::<Vec<_>>()})),
            "place": self.place.as_ref().map(|p| json!({"field": p.field, "value": p.value, "to": p.placed.first().map_or(0.0, |c| c.1), "cells": p.cells})),
        })
    }

    /// The answer as plain text, for a terminal `width` characters wide.
    pub fn text(&self, width: usize) -> String {
        let mut out = wrap(&self.headline, width);
        for p in &self.parts {
            out += "\n\n";
            match p {
                Part::Text(t) => out += &wrap(t, width),
                Part::Warning(t) => out += &wrap(&format!("Note: {t}"), width),
                Part::Bars { title, base, unit, bars } => {
                    out += &format!("{title}{}:\n", if unit.is_empty() { String::new() } else { format!(" ({unit})") });
                    let numbers = bars.iter().map(|b| num(b.value).len()).max().unwrap_or(0).max(num(*base).len());
                    for b in bars {
                        let n = ((b.share.abs() * 10.0).round() as usize).max(1);
                        let bar = if b.change < 0.0 { format!("{:>10}|{:10}", "#".repeat(n), "") } else { format!("{:10}|{:<10}", "", "#".repeat(n)) };
                        out += &format!("  {:>numbers$}  {bar}  line {:<4} {}\n", num(b.value), b.line, b.label);
                    }
                    out += &format!("  {:>numbers$}  {:10}|{:10}  as it is", num(*base), "", "");
                }
                Part::Table { title, head, rows } => {
                    if !title.is_empty() {
                        out += &format!("{title}:\n");
                    }
                    let cols = head.len();
                    let w: Vec<usize> = (0..cols).map(|c| rows.iter().chain(std::iter::once(head)).map(|r| r.get(c).map_or(0, |s| s.chars().count())).max().unwrap_or(0)).collect();
                    let line = |r: &Vec<String>| r.iter().zip(&w).map(|(s, w)| format!("{s}{}", " ".repeat(w - s.chars().count()))).collect::<Vec<_>>().join("  ").trim_end().to_string();
                    let mut lines = vec![];
                    if head.iter().any(|h| !h.is_empty()) {
                        lines.push(format!("  {}", line(head)));
                    }
                    lines.extend(rows.iter().map(|r| format!("  {}", line(r))));
                    out += &lines.join("\n");
                }
                Part::Curve { title, x, y, series, limit } => out += &plot(title, x, y, series, *limit, width.min(76)),
            }
        }
        if let Some((_, t)) = self.verdict() {
            out += &format!("\n\n{}", wrap(&t, width));
            for c in &self.trial {
                let mut lines = wrap(&format!("{}. {}", c.name, c.text), width.saturating_sub(10).max(30)).lines().map(str::to_string).collect::<Vec<_>>();
                lines.iter_mut().skip(1).for_each(|l| *l = format!("          {l}"));
                out += &format!("\n  {:<6}  {}", c.fate.word(), lines.join("\n"));
            }
        }
        if self.runs > 1 {
            out += &format!("\n\nChecked with {}.", plural(self.runs, "run"));
        }
        out
    }
}

fn wrap(s: &str, width: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    for w in s.split_whitespace() {
        let n = w.chars().count();
        if col > 0 && col + 1 + n > width {
            out.push('\n');
            col = 0;
        }
        if col > 0 {
            out.push(' ');
            col += 1;
        }
        out += w;
        col += n;
    }
    out
}

/// A small chart made of characters.
pub fn plot(title: &str, x: &str, y: &str, series: &[Series], limit: Option<f64>, width: usize) -> String {
    let all: Vec<(f64, f64)> = series.iter().flat_map(|s| s.points.iter().copied()).collect();
    if all.is_empty() {
        return String::new();
    }
    let fold = |f: &dyn Fn(&(f64, f64)) -> f64| all.iter().map(f).fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(v), b.max(v)));
    let ((x0, x1), (mut y0, mut y1)) = (fold(&|p| p.0), fold(&|p| p.1));
    if let Some(l) = limit {
        y0 = y0.min(l);
        y1 = y1.max(l);
    }
    if y1 - y0 < 1e-12 * y1.abs().max(1e-300) {
        y1 = y0 + 1.0;
    }
    let (w, h) = (width.saturating_sub(14).max(20), 10);
    let mut g = vec![vec![' '; w]; h];
    let row = |v: f64| h - 1 - (((v - y0) / (y1 - y0) * (h - 1) as f64).round() as usize).min(h - 1);
    if let Some(l) = limit {
        g[row(l)].iter_mut().step_by(2).for_each(|c| *c = '-');
    }
    for s in series {
        for c in 0..w {
            let at = x0 + (x1 - x0) * c as f64 / (w - 1) as f64;
            if s.dots {
                let half = (x1 - x0) / (w - 1) as f64 / 2.0;
                s.points.iter().filter(|p| (p.0 - at).abs() <= half).for_each(|p| g[row(p.1)][c] = 'o');
            } else if let Some(k) = s.points.windows(2).position(|p| p[0].0 <= at && at <= p[1].0) {
                let (a, b) = (s.points[k], s.points[k + 1]);
                let v = a.1 + (b.1 - a.1) * if b.0 > a.0 { (at - a.0) / (b.0 - a.0) } else { 0.0 };
                g[row(v)][c] = '*';
            }
        }
    }
    let mut out = format!("{title}:\n");
    for (i, r) in g.iter().enumerate() {
        let l = if i == 0 { num(y1) } else if i == h - 1 { num(y0) } else { String::new() };
        out += &format!("  {l:>9} |{}\n", r.iter().collect::<String>().trim_end());
    }
    let (a, b) = (num(x0), num(x1));
    out += &format!("  {:>9} +{}\n  {:>9}  {a}{}{b}\n  {:>9}  {x}; {y} upwards", "", "-".repeat(w), "", " ".repeat(w.saturating_sub(a.len() + b.len())), "");
    out
}
