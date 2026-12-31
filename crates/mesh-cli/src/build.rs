//! Programs that run on their own: a copy of `mesh` with the source tucked in at the end.

use crate::{fail, session, show_run, Opts, Session};
use std::io::{Read, Seek, SeekFrom};

const MARK: &[u8; 8] = b"MESHPRG1";

/// The program carried by this executable, if it carries one.
pub fn carried() -> Option<String> {
    let mut f = std::fs::File::open(std::env::current_exe().ok()?).ok()?;
    let mut tail = [0; 16];
    f.seek(SeekFrom::End(-16)).ok()?;
    f.read_exact(&mut tail).ok()?;
    if &tail[8..] != MARK {
        return None;
    }
    let n = u64::from_le_bytes(tail[..8].try_into().ok()?);
    f.seek(SeekFrom::End(-16 - i64::try_from(n).ok()?)).ok()?;
    let mut s = String::new();
    f.take(n).read_to_string(&mut s).ok()?;
    Some(s)
}

pub fn make(args: Vec<String>) {
    let o = Opts::read(args);
    let file = o.one();
    let m = session::compile(file, None, session::backend("interp")).unwrap_or_else(|e| fail(&e));
    let prog = &m.c.prog;
    if prog.sources.iter().skip(1).any(|s| mesh_core::stdlib(&s.name).is_none()) {
        fail("This program uses other files, and I can only pack a single file. Paste them in first.");
    }
    if !prog.data.is_empty() && prog.sources[0].text.contains("from \"") {
        fail("This program reads data from a file, and I can only pack a single file. Write the data in the program first.");
    }
    let out = o.out.clone().unwrap_or_else(|| {
        let n = file.trim_end_matches(".mesh").to_string();
        if cfg!(windows) { format!("{n}.exe") } else { n }
    });
    let me = std::env::current_exe().and_then(std::fs::read).unwrap_or_else(|e| fail(&format!("I can't read myself: {e}.")));
    let text = prog.sources[0].text.as_bytes();
    let all = [&me, text, &(text.len() as u64).to_le_bytes(), &MARK[..]].concat();
    let done = std::fs::write(&out, all).and_then(|()| {
        #[cfg(unix)]
        std::fs::set_permissions(&out, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        Ok(())
    });
    if let Err(e) = done {
        fail(&format!("I couldn't write {out}: {e}."));
    }
    println!("Wrote {out}. It takes its parameters as options; try --help.");
}

pub fn run(text: String) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let m = session::compile("program", Some(text.clone()), session::backend("jit")).unwrap_or_else(|e| fail(&e));
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{}, a world made with MESH.\n\nParameters:", m.c.prog.name);
        for p in &m.c.prog.params {
            let s = |v: f64| p.unit.as_ref().map_or(mesh_core::report::num(v), |u| u.say(v));
            println!("  --{} VALUE   {} (from {} to {})", p.name, s(p.value), s(p.lo), s(p.hi));
        }
        println!("\nAlso: --save FILE, --frames N, --quiet, --no-ask, --scenario NAME, --ask \"QUESTION\"");
        return;
    }
    let mut pass = vec![];
    let mut asks = vec![];
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let name = a.trim_start_matches("--");
        let (n, v) = name.split_once('=').map_or((name, None), |(n, v)| (n, Some(v.to_string())));
        if a.starts_with("--") && m.c.prog.params.iter().any(|p| p.name == n) {
            pass.push("--set".into());
            pass.push(format!("{n}={}", v.or_else(|| it.next()).unwrap_or_default()));
        } else if n == "ask" {
            asks.push(v.or_else(|| it.next()).unwrap_or_default());
        } else {
            pass.push(a.clone());
        }
    }
    let mut o = Opts::read(pass);
    let s = Session::with(m, &o);
    if !asks.is_empty() {
        for q in asks {
            for q in s.questions(&q).unwrap_or_else(|e| fail(&e)) {
                println!("{}\n", s.ask(&q).text(92));
            }
        }
        return;
    }
    o.files.clear();
    show_run(&s, &o);
}
