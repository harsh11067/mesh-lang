//! The `mesh` command.

mod build;
mod lsp;
mod mcp;
mod repl;
mod session;

use mesh_core::ast::Ask;
use mesh_core::report::num;
use mesh_native::picture::{self, Scale};
use session::{fail, Session};
use std::io::{IsTerminal, Write};
use std::path::Path;

const HELP: &str = "\
MESH: describe a world, run it, and ask it questions.

  mesh new NAME              write a first program to start from
  mesh run FILE              run it, show it, and answer its questions
  mesh ask FILE \"QUESTION\"   ask one more question, such as \"why desk\"
  mesh challenge FILE \"QUESTION\"
                             ask it, and do everything to break the answer
  mesh repl FILE             keep a world open and talk to it
  mesh check FILE...         look for mistakes without running
  mesh test FILE...          check every \"expect\" line
  mesh build FILE [-o OUT]   make one file that runs this world anywhere
  mesh emit KIND FILE        print what the compiler makes of it:
                             ast, ir, adjoint, clif, llvm, wasm
  mesh lsp                   talk to an editor (language server)
  mesh mcp                   talk to an assistant (MCP server)

Options for run and ask:
  --set NAME=VALUE           change a parameter, in its own unit
  --scenario NAME            start from a scenario in the program
  --save FILE                write .csv (what was watched), .png (a picture),
                             .vtk (all fields) or .json (everything asked)
  --frames N                 with --save .png or .vtk: write N moments
  --quiet                    no picture, no curves; answers only
  --no-ask                   leave the program's questions alone
  --trust                    don't try to break the answers
  --challenge                try everything to break them, whatever it costs
  --backend NAME             jit (default), llvm (slower to start, faster to
                             run) or interp (slow and simple)
";

fn main() {
    // A closed pipe (as in \"mesh run x | head\") is no reason to panic.
    std::panic::set_hook(Box::new(|p| {
        let s = p.to_string();
        if !s.contains("Broken pipe") {
            eprintln!("This is a bug in MESH itself, not in your program:\n{s}\nPlease report it, with the program that caused it.");
        }
    }));
    if let Some(p) = build::carried() {
        return build::run(p);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or(&[]).to_vec();
    match args.first().map(String::as_str) {
        Some("run") => run(rest, None),
        Some("ask") => ask(rest),
        Some("challenge") => ask(rest.into_iter().chain(["--challenge".to_string()]).collect()),
        Some("check") => check(rest),
        Some("test") => test(rest),
        Some("emit") => emit(rest),
        Some("repl") => repl::start(Opts::read(rest)),
        Some("lsp") => lsp::serve(),
        Some("mcp") => mcp::serve(),
        Some("new") => new(rest),
        Some("build") => build::make(rest),
        Some("version" | "--version" | "-V") => println!("mesh {}", mesh_core::VERSION),
        None | Some("help" | "--help" | "-h") => print!("{HELP}"),
        Some(f) if f.ends_with(".mesh") || f.ends_with(".world") => run(args, None),
        Some(c) => fail(&format!("I don't know the command \"{c}\".\n\n{HELP}")),
    }
}

#[derive(Default, Clone)]
pub struct Opts {
    pub files: Vec<String>,
    pub set: Vec<(String, String)>,
    pub scenario: Option<String>,
    pub save: Vec<String>,
    pub frames: usize,
    pub quiet: bool,
    pub no_ask: bool,
    pub backend: String,
    pub out: Option<String>,
    pub effort: Option<f64>,
}

impl Opts {
    pub fn read(args: Vec<String>) -> Opts {
        let mut o = Opts { backend: "jit".into(), ..Default::default() };
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            let (name, given) = match a.split_once('=') {
                Some((n, v)) if a.starts_with("--") => (n.to_string(), Some(v.to_string())),
                _ => (a.clone(), None),
            };
            let mut next = || given.clone().or_else(|| it.next()).unwrap_or_else(|| fail(&format!("{name} needs something after it. Run \"mesh help\".")));
            match name.as_str() {
                "--set" | "-s" => {
                    let v = next();
                    let Some((n, v)) = v.split_once('=') else { fail(&format!("Write --set name=value, such as --set heater=20 (I got \"{v}\").")) };
                    o.set.push((n.trim().into(), v.trim().into()));
                }
                "--scenario" => o.scenario = Some(next()),
                "--save" => o.save.push(next()),
                "--frames" => o.frames = next().parse().unwrap_or_else(|_| fail("--frames needs a whole number.")),
                "--quiet" | "-q" => o.quiet = true,
                "--no-ask" => o.no_ask = true,
                "--trust" => o.effort = Some(0.0),
                "--challenge" => o.effort = Some(mesh_core::challenge::ALL),
                "--backend" => o.backend = next(),
                "--llvm" => o.backend = "llvm".into(),
                "-o" | "--out" => o.out = Some(next()),
                f if f.starts_with('-') && f.len() > 1 => fail(&format!("I don't know the option {f}. Run \"mesh help\".")),
                _ => o.files.push(a),
            }
        }
        o
    }
    fn one(&self) -> &str {
        match self.files.as_slice() {
            [f] => f,
            [] => fail("Which program? For example: mesh run room.mesh"),
            _ => fail("One program at a time, please."),
        }
    }
}

fn run(args: Vec<String>, text: Option<String>) {
    let o = Opts::read(args);
    let s = Session::open(o.one(), text, &o);
    show_run(&s, &o);
}

pub fn show_run(s: &Session, o: &Opts) {
    let tty = std::io::stdout().is_terminal();
    let started = std::time::Instant::now();
    let mut r = s.start();
    let mut scale = Scale::default();
    let n = o.frames.max(1);
    let mut written = 0;
    let marks: Vec<f64> = (1..=n).map(|k| k as f64 / n as f64).collect();
    loop {
        let go = r.advance().unwrap_or_else(|e| s.die(e));
        while written < n && (r.t >= marks[written] * r.end * (1.0 - 1e-9) || !go) {
            written += 1;
            for f in o.save.iter().filter(|f| !f.ends_with(".json") && !f.ends_with(".csv")) {
                save(s, f, &mut r, &mut scale, (o.frames > 1).then_some(written));
            }
            if !go {
                break;
            }
        }
        if !go {
            break;
        }
    }
    let took = started.elapsed();
    if !o.quiet {
        if tty {
            let cols = terminal_width().min(100);
            let pic = picture::draw(&mut r, &mut scale, cols).unwrap_or_else(|e| s.die(e));
            print!("{}", pic.terminal());
        }
        let g = &s.m.l.grid;
        let c = &s.m.c;
        let unit = |v: f64, u: &mesh_core::units::Unit| u.say(v);
        let t = c.prog.run.unit.as_ref().map_or(num(r.t), |u| unit(r.t, u));
        println!("{}: {} cells, {} {t} in {} steps, {:.2} s.", c.prog.name, g.count(), if r.steady { "settled after" } else { "ran for" }, r.steps(), took.as_secs_f64());
        for w in &c.warnings {
            println!("\n{}", w.render(&c.prog.sources));
        }
        if !c.prog.watches.is_empty() {
            println!();
        }
        let wide = c.prog.watches.iter().map(|w| w.name.len()).max().unwrap_or(0);
        for (i, w) in c.prog.watches.iter().enumerate() {
            let v = r.series(i);
            let u = &c.watch_units[i];
            println!("  {:<wide$}  {}  {} to {}", w.name, spark(&v), unit(v[0], u), unit(*v.last().unwrap(), u));
        }
    }
    for f in o.save.iter().filter(|f| f.ends_with(".csv")) {
        write(f, picture::csv(&r).as_bytes());
    }
    let mut answers = vec![];
    if !o.no_ask {
        for q in s.m.c.prog.questions.iter() {
            println!("\n> {}", q.text);
            let a = s.ask(q);
            println!("{}", a.text(terminal_width().min(96)));
            answers.push(a.json());
        }
    }
    for f in o.save.iter().filter(|f| f.ends_with(".json")) {
        let c = &s.m.c;
        let watches: Vec<_> = c.prog.watches.iter().enumerate().map(|(i, w)| serde_json::json!({"name": w.name, "unit": c.watch_units[i].label, "values": r.series(i).iter().map(|v| c.watch_units[i].show(*v)).collect::<Vec<_>>()})).collect();
        let v = serde_json::json!({"world": c.prog.name, "times": r.times, "watches": watches, "answers": answers});
        write(f, serde_json::to_string_pretty(&v).unwrap().as_bytes());
    }
}

fn save(s: &Session, f: &str, r: &mut mesh_core::Run, scale: &mut Scale, k: Option<usize>) {
    let name = match (k, f.rsplit_once('.')) {
        (Some(k), Some((a, b))) => format!("{a}-{k:04}.{b}"),
        _ => f.to_string(),
    };
    if f.ends_with(".png") {
        let p = picture::draw(r, scale, 0).unwrap_or_else(|e| s.die(e));
        write(&name, &p.png((720 / p.w.max(1)).max(1)));
    } else if f.ends_with(".vtk") {
        write(&name, &picture::vtk(r));
    } else {
        fail(&format!("I can save .csv, .png, .vtk and .json, but not \"{f}\"."));
    }
}

fn write(f: &str, d: &[u8]) {
    if let Err(e) = std::fs::write(f, d) {
        fail(&format!("I couldn't write {f}: {e}."));
    }
}

/// A row of small bars.
fn spark(v: &[f64]) -> String {
    let (lo, hi) = v.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| (a.min(*v), b.max(*v)));
    let n = 32.min(v.len());
    (0..n).map(|i| {
        let x = v[i * (v.len() - 1) / (n - 1).max(1)];
        let k = if hi > lo { ((x - lo) / (hi - lo) * 7.0).round() as usize } else { 0 };
        ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][k.min(7)]
    }).collect()
}

pub fn terminal_width() -> usize {
    std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok()).or_else(|| {
        let o = std::process::Command::new("stty").arg("size").stdin(std::process::Stdio::inherit()).output().ok()?;
        String::from_utf8(o.stdout).ok()?.split_whitespace().nth(1)?.parse().ok()
    }).filter(|c| *c >= 40).unwrap_or(92)
}

fn ask(args: Vec<String>) {
    let mut o = Opts::read(args);
    if o.files.len() < 2 {
        fail("Say what to ask, for example: mesh ask room.mesh \"why desk\"");
    }
    let question = o.files.split_off(1).join(" ");
    let s = Session::open(o.one(), None, &o);
    let mut bad = false;
    for q in s.questions(&question).unwrap_or_else(|e| fail(&e)) {
        let a = s.ask(&q);
        bad |= a.ok == Some(false) && matches!(q.ask, Ask::Expect { .. });
        println!("{}\n", a.text(terminal_width().min(96)));
        for f in o.save.iter().filter(|f| f.ends_with(".json")) {
            write(f, serde_json::to_string_pretty(&a.json()).unwrap().as_bytes());
        }
    }
    if bad {
        std::process::exit(1);
    }
}

fn check(args: Vec<String>) {
    let o = Opts::read(args);
    if o.files.is_empty() {
        fail("Which programs? For example: mesh check room.mesh");
    }
    let mut bad = 0;
    for f in &o.files {
        match session::compile(f, None, session::backend("interp")) {
            Ok(m) => {
                m.c.warnings.iter().for_each(|w| println!("{}\n", w.render(&m.c.prog.sources)));
                println!("{f}: no mistakes found");
            }
            Err(e) => {
                bad += 1;
                eprintln!("{e}\n");
            }
        }
    }
    if bad > 0 {
        std::process::exit(1);
    }
}

fn test(args: Vec<String>) {
    let o = Opts::read(args);
    if o.files.is_empty() {
        fail("Which programs? For example: mesh test validation/*.mesh");
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out = std::sync::Mutex::new((0, 0));
    std::thread::scope(|sc| {
        for _ in 0..o.files.len().min(std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 6)) {
            sc.spawn(|| loop {
                let Some(f) = o.files.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) else { break };
                let t = std::time::Instant::now();
                let (mut held, mut broke, mut said) = (0, 0, String::new());
                match session::compile(f, None, session::backend(&o.backend)) {
                    Err(e) => {
                        broke = 1;
                        said = format!("{e}\n");
                    }
                    Ok(m) => {
                        let mut s = Session::with(m, &o);
                        s.effort = o.effort.unwrap_or(0.0);
                        for q in s.m.c.prog.questions.iter().filter(|q| matches!(q.ask, Ask::Expect { .. })) {
                            match s.try_ask(q) {
                                Ok(a) if a.ok == Some(true) => held += 1,
                                Ok(a) => {
                                    broke += 1;
                                    said += &format!("  line {}: {}\n    {}\n", s.m.c.prog.line(q.span), q.text, a.text(90).replace('\n', "\n    "));
                                }
                                Err(e) => {
                                    broke += 1;
                                    said += &format!("  {}\n", e.render(&s.m.c.prog.sources));
                                }
                            }
                        }
                    }
                }
                let mut g = out.lock().unwrap();
                g.0 += held;
                g.1 += broke;
                println!("{} {f}  ({} held{}, {:.1} s)\n{said}", if broke == 0 { "ok    " } else { "FAILED" }, held, if broke > 0 { format!(", {broke} did not") } else { String::new() }, t.elapsed().as_secs_f64());
                let _ = std::io::stdout().flush();
            });
        }
    });
    let (held, broke) = out.into_inner().unwrap();
    println!("{held} expectations held, {broke} did not.");
    if broke > 0 {
        std::process::exit(1);
    }
}

fn emit(args: Vec<String>) {
    let o = Opts::read(args);
    let [kind, file] = o.files.as_slice() else { fail("For example: mesh emit ir room.mesh (or ast, adjoint, clif, llvm, wasm)") };
    let m = session::compile(file, None, session::backend("interp")).unwrap_or_else(|e| fail(&e));
    let l = &m.l;
    let n = l.bufs.len();
    let buf = |b: u16| if (b as usize) < n { l.bufs[b as usize].0.clone() } else { format!("d[{}]", l.bufs[b as usize - n].0) };
    let par = |p: u16| l.names[p as usize].clone();
    let mut kernels: Vec<_> = l.kernels.iter().filter(|k| !k.ops.is_empty()).cloned().collect();
    let print = |k: &[mesh_core::kir::Kernel]| k.iter().filter(|k| !k.ops.is_empty()).for_each(|k| println!("{}", k.show(&buf, &par)));
    match kind.as_str() {
        "ast" => println!("{:#?}", m.c.prog),
        "ir" => print(&kernels),
        "adjoint" => print(&m.reverse_kernels()),
        "clif" => print!("{}", mesh_native::jit::listing(&kernels, &l.grid).unwrap_or_else(|e| fail(&e))),
        "llvm" | "wasm" => {
            kernels.extend(m.reverse_kernels().into_iter().filter(|k| !k.ops.is_empty()));
            if kind == "llvm" {
                return print!("{}", mesh_core::llvm::module(&kernels, &l.grid, false));
            }
            let Some(out) = &o.out else { fail("WebAssembly is not text. Say where to write it: mesh emit wasm room.mesh -o room.wasm") };
            write(out, &mesh_core::wasm::module(&kernels, &l.grid, false));
        }
        k => fail(&format!("I can emit ast, ir, adjoint, clif, llvm and wasm, but not \"{k}\".")),
    }
}

fn new(args: Vec<String>) {
    let Some(name) = args.first() else { fail("What should it be called? For example: mesh new kitchen") };
    let file = if name.ends_with(".mesh") { name.clone() } else { format!("{name}.mesh") };
    if Path::new(&file).exists() {
        fail(&format!("{file} already exists, so I left it alone."));
    }
    let base = Path::new(&file).file_stem().and_then(|s| s.to_str()).unwrap_or("World");
    let title: String = base.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w[..1].to_uppercase() + &w[1..]).collect();
    write(&file, include_str!("start.mesh").replace("Kitchen", &title).as_bytes());
    println!("Wrote {file}. Now try:\n\n  mesh run {file}\n  mesh ask {file} \"why table\"");
}
