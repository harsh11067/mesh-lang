//! `mesh repl`: a world kept open, to be questioned and changed.

use crate::{show_run, terminal_width, Opts, Session};
use mesh_core::report::num;
use std::io::{BufRead, IsTerminal, Write};

const HELP: &str = "\
Ask anything a program can ask:
  why desk                      what made it so, line by line
  find heater so desk > 19      what would change it
  when desk > 19                and: why not, budget, how sure, compare, expect

Or change things:
  heater = 20                   set a parameter
  apply                         take over what the last \"find\" suggested
  params                        list the parameters
  scenario NAME                 switch to a scenario
  reset                         back to the program's own values
  run                           run it again and show it
  quit";

pub fn start(o: Opts) {
    let mut s = Session::open(o.one(), None, &o);
    let tty = std::io::stdin().is_terminal();
    let mut quiet = o.clone();
    quiet.no_ask = true;
    if tty {
        show_run(&s, &quiet);
        println!("\nAsk a question, or type \"help\".");
    }
    let mut last: Vec<(String, f64, String)> = vec![];
    loop {
        if tty {
            print!("> ");
            let _ = std::io::stdout().flush();
        }
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let line = line.trim();
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            [] => continue,
            ["quit" | "exit" | "q"] => break,
            ["help" | "?"] => println!("{HELP}"),
            ["run"] => show_run(&s, &quiet),
            ["reset"] => {
                s.p = s.m.params();
                println!("Every parameter is back to what the program says.");
            }
            ["params"] => {
                for (i, p) in s.prog().params.iter().enumerate() {
                    let v = |v: f64| p.unit.as_ref().map_or(num(v), |u| u.say(v));
                    println!("  {} = {}   (from {} to {})", p.name, v(s.p[i]), v(p.lo), v(p.hi));
                }
            }
            ["scenario", n] => match s.prog().scenarios.iter().any(|q| q.name == *n) {
                true => {
                    s.p = mesh_core::ask::Asker::new(s.m.clone(), s.m.params(), &|_, _| false).scenario(n);
                    println!("Now in {n}.");
                }
                false => println!("There is no scenario called \"{n}\"."),
            },
            ["apply"] if last.is_empty() => println!("There is nothing to apply. Ask a \"find\" first."),
            ["apply"] => {
                for (n, v, _) in std::mem::take(&mut last) {
                    println!("{}", s.set(&n, &format!("{v}")).unwrap_or_else(|e| e));
                }
            }
            [n, "=", v, ..] | ["set", n, v, ..] => println!("{}", s.set(n, v).unwrap_or_else(|e| e)),
            _ => match s.questions(line) {
                Err(e) => println!("{e}"),
                Ok(qs) => {
                    for q in qs {
                        match s.try_ask(&q) {
                            Ok(a) => {
                                println!("{}", a.text(terminal_width().min(96)));
                                if !a.changes.is_empty() {
                                    last = a.changes;
                                    if tty {
                                        println!("\nType \"apply\" to use it.");
                                    }
                                }
                            }
                            Err(e) => println!("{}", e.render(&s.prog().sources)),
                        }
                    }
                }
            },
        }
        println!();
    }
}
