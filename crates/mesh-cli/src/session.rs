//! A compiled program with its current parameters.

use crate::Opts;
use mesh_core::ask::{Answer, Asker};
use mesh_core::ast::{Program, Question};
use mesh_core::*;
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub fn fail(msg: &str) -> ! {
    eprintln!("{msg}");
    std::process::exit(1)
}

pub fn backend(name: &str) -> Arc<dyn Backend> {
    match name {
        "jit" => Arc::new(mesh_native::jit::Jit),
        "interp" => Arc::new(Interpreter),
        "llvm" => Arc::new(mesh_native::llvm::Llvm),
        b => fail(&format!("I don't know the backend \"{b}\". There is jit, llvm and interp.")),
    }
}

/// Finds `use "..."` and data files next to the program that names them.
pub fn loader(file: &str) -> impl Fn(&str) -> Option<String> {
    let dir: PathBuf = Path::new(file).parent().unwrap_or(Path::new("")).into();
    move |n: &str| {
        let p = dir.join(n);
        std::fs::read_to_string(&p).or_else(|_| std::fs::read_to_string(p.with_extension("mesh"))).ok()
    }
}

pub fn compile(file: &str, text: Option<String>, b: Arc<dyn Backend>) -> Result<Arc<Model>, String> {
    let text = match text {
        Some(t) => t,
        None => std::fs::read_to_string(file).map_err(|e| format!("I can't read {file}: {e}."))?,
    };
    let show = |(d, s): (Diag, Vec<Source>)| d.render(&s);
    let c = check::check(parser::parse(file, &text, &loader(file)).map_err(show)?).map_err(show)?;
    let sources = c.prog.sources.clone();
    Model::new(c, b).map_err(|d| d.render(&sources))
}

pub struct Session {
    pub m: Arc<Model>,
    pub p: Vec<f64>,
    /// How hard to try to break each answer: 0 for not at all.
    pub effort: f64,
}

impl Session {
    pub fn open(file: &str, text: Option<String>, o: &Opts) -> Session {
        Session::with(compile(file, text, backend(&o.backend)).unwrap_or_else(|e| fail(&e)), o)
    }

    pub fn with(m: Arc<Model>, o: &Opts) -> Session {
        let mut s = Session { p: m.params(), m, effort: o.effort.unwrap_or(mesh_core::challenge::USUAL) };
        if let Some(n) = &o.scenario {
            let Some(_) = s.prog().scenarios.iter().find(|q| &q.name == n) else {
                fail(&format!("There is no scenario called \"{n}\".{}", if s.prog().scenarios.is_empty() { " This program has none.".into() } else { format!(" There is {}.", s.prog().scenarios.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")) }))
            };
            s.p = Asker::new(s.m.clone(), s.p.clone(), &|_, _| false).scenario(n);
        }
        for (n, v) in &o.set {
            s.set(n, v).unwrap_or_else(|e| fail(&e));
        }
        s
    }

    pub fn prog(&self) -> &Program {
        &self.m.c.prog
    }

    /// Sets a parameter from text in its own unit, and says what it became.
    pub fn set(&mut self, n: &str, v: &str) -> Result<String, String> {
        let prog = self.m.c.prog.clone();
        let Some(i) = prog.params.iter().position(|p| p.name == n) else {
            let names = prog.params.iter().map(|p| p.name.as_str());
            return Err(format!("There is no parameter called \"{n}\". {}", diag::did_you_mean(n, names.clone()).unwrap_or_else(|| format!("There is {}.", names.collect::<Vec<_>>().join(", ")))));
        };
        let q = &prog.params[i];
        let word = v.split_whitespace().next().unwrap_or("");
        let x: f64 = word.parse().map_err(|_| format!("\"{v}\" is not a number."))?;
        let x = q.unit.as_ref().map_or(x, |u| u.si(x));
        let show = |v: f64| q.unit.as_ref().map_or(report::num(v), |u| u.say(v));
        let slack = 1e-9 * (q.hi - q.lo);
        if !(q.lo - slack..=q.hi + slack).contains(&x) {
            return Err(format!("{n} goes from {} to {}, so {} is outside its range.", show(q.lo), show(q.hi), show(x)));
        }
        self.p[i] = x;
        Ok(format!("{n} = {}", show(x)))
    }

    pub fn die(&self, d: Diag) -> ! {
        fail(&d.render(&self.prog().sources))
    }

    pub fn start(&self) -> Run {
        Run::new(&self.m, &self.p, Default::default()).unwrap_or_else(|e| self.die(e))
    }

    pub fn questions(&self, text: &str) -> Result<Vec<Question>, String> {
        let mut q = parser::parse_questions(self.prog(), text).map_err(|(d, s)| d.render(&s))?;
        if q.is_empty() {
            return Err("That is not a question. Try \"why desk\", \"find heater so desk > 19\" or \"when desk > 19\".".into());
        }
        let mut sources = self.prog().sources.clone();
        sources.push(Source { name: "question".into(), text: text.into() });
        check::check_questions(&self.m.c, &mut q).map_err(|d| d.render(&sources))?;
        Ok(q)
    }

    pub fn try_ask(&self, q: &Question) -> Result<Answer, Diag> {
        let live = std::io::stderr().is_terminal();
        let started = std::time::Instant::now();
        let last = std::sync::Mutex::new(std::time::Instant::now());
        let tell = |note: &str, done: f64| {
            if live && started.elapsed().as_millis() > 400 {
                if let Ok(mut l) = last.try_lock() {
                    if l.elapsed().as_millis() > 80 {
                        eprint!("\r\x1b[2K{note}, {:.0}%", done * 100.0);
                        let _ = std::io::stderr().flush();
                        *l = std::time::Instant::now();
                    }
                }
            }
            false
        };
        let k = Asker::new(self.m.clone(), self.p.clone(), &tell);
        let a = if self.effort > 0.0 { k.ask_hard(q, self.effort) } else { k.ask(q) };
        if live {
            eprint!("\r\x1b[2K");
        }
        a
    }

    pub fn ask(&self, q: &Question) -> Answer {
        self.try_ask(q).unwrap_or_else(|e| self.die(e))
    }
}
