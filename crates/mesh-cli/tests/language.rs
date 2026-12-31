//! What a person sees: messages, answers, files, and the published solutions.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn mesh(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mesh")).args(args).env("NO_COLOR", "1").current_dir(root()).output().unwrap()
}
fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)
}
fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn published_solutions() {
    let mut a = vec!["test".to_string()];
    for f in std::fs::read_dir(root().join("validation")).unwrap() {
        a.push(f.unwrap().path().display().to_string());
    }
    let o = mesh(&a.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    assert!(o.status.success(), "{}", text(&o));
}

#[test]
fn every_example_checks() {
    for f in std::fs::read_dir(root().join("examples")).unwrap() {
        let f = f.unwrap().path();
        let o = mesh(&["check", f.to_str().unwrap()]);
        assert!(o.status.success(), "{}", text(&o));
    }
}

/// A mistake, the line it is on, and words the message must contain.
const MISTAKES: &[(&str, usize, &str)] = &[
    ("world A\nspace grid 8 x 8\nfield heat = 1\nheet' = 0.1 * lap(heat)\nrun 1\n", 4, "heat"),
    ("world A\nspace grid 8 x 8\nfield heat [K] = 1 K\nparam d [m] = 1 m\nheat' = d * lap(heat)\nrun 1\n", 5, "m"),
    ("world A\nspace grid 8 x 8\nfield h = 1\nh' = 0.1 * lap(h\nrun 1\n", 4, "("),
    ("world A\nspace grid 8 x 8\nfield h = 1\nh' = 0.1 * lapp(h)\nrun 1\n", 4, "lap"),
    ("world A\nspace grid 8 x 8\nfield h = 1\nh' = 0.1 * lap(h)\nwatch a = h\nrun 1\n", 5, "measured"),
    ("world A\nspace grid 8 x 8\nfield h = 1\nh' = 0.1 * lap(h)\nwatch a = average h\nrun 1\nwhy b\n", 7, "a"),
    ("world A\nspace grid 8 x 8\nfield h = 1\nparam q = 5 from 0 to 2\nh' = q * lap(h)\nrun 1\n", 4, "q"),
    ("world A\nspace grid 8 x 8\nfield h = 1\nh' = h . h\nrun 1\n", 4, ""),
];

#[test]
fn mistakes_are_explained_where_they_are() {
    let d = dir("mistakes");
    for (i, (src, line, words)) in MISTAKES.iter().enumerate() {
        let f = d.join(format!("m{i}.mesh"));
        std::fs::write(&f, src).unwrap();
        let o = mesh(&["check", f.to_str().unwrap()]);
        let t = text(&o);
        println!("{t}");
        assert!(!o.status.success(), "accepted:\n{src}");
        assert!(t.contains(&format!("m{i}.mesh:{line}")), "wrong line, wanted {line}:\n{t}");
        assert!(t.contains(words), "should mention {words:?}:\n{t}");
        assert!(!t.contains("panicked"), "{t}");
    }
}

/// Rubbish must give a message, never a crash.
#[test]
fn damaged_programs_do_not_crash_it() {
    let d = dir("damaged");
    let mut seed = 7u64;
    let mut rnd = |n: usize| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as usize % n };
    let mut files = vec![];
    for f in std::fs::read_dir(root().join("examples")).unwrap() {
        let s = std::fs::read_to_string(f.unwrap().path()).unwrap();
        for _ in 0..25 {
            let mut c: Vec<char> = s.chars().collect();
            for _ in 0..1 + rnd(3) {
                let (a, n) = (rnd(c.len()), 1 + rnd(9));
                match rnd(3) {
                    0 => { c.drain(a..(a + n).min(c.len())); }
                    1 => { let x = c[rnd(c.len())]; c.insert(a, x); }
                    _ => { let b = rnd(c.len()); c.swap(a, b); }
                }
            }
            let p = d.join(format!("d{}.mesh", files.len()));
            std::fs::write(&p, c.into_iter().collect::<String>()).unwrap();
            files.push(p.display().to_string());
        }
    }
    for part in files.chunks(40) {
        let mut a = vec!["check"];
        a.extend(part.iter().map(|s| s.as_str()));
        let t = text(&mesh(&a));
        assert!(!t.contains("panicked"), "{}", t.split("panicked").nth(1).unwrap().chars().take(400).collect::<String>());
    }
}

fn ask(file: &str, q: &str) -> String {
    let o = mesh(&["ask", file, q, "--quiet"]);
    assert!(o.status.success(), "{q}:\n{}", text(&o));
    println!("{}", text(&o));
    text(&o)
}

#[test]
fn questions_about_the_room() {
    let f = "examples/room.mesh";
    let t = ask(f, "why desk");
    assert!(t.contains("9.447") && t.contains("8.042") && t.contains("12.5"), "{t}");
    assert!(ask(f, "find heater so desk > 19").contains("46.8"));
    // The found value must hold up in a run of its own.
    let o = mesh(&["ask", f, "expect desk = 19 K +- 0.05 K", "--quiet", "--set", "heater=46.8"]);
    assert!(o.status.success(), "{}", text(&o));
    for q in ["why not desk > 19", "budget warm", "when desk < 11", "find where heater on 5% maximize desk", "how sure desk", "find leak minimize leak so desk > 9.8"] {
        let o = mesh(&["ask", f, q, "--quiet"]);
        println!("$ {q}\n{}", text(&o));
        assert!(!text(&o).contains("panicked"), "{q}");
    }
}

#[test]
fn makes_files_and_programs() {
    let d = dir("files");
    let at = |n: &str| d.join(n).display().to_string();
    for (n, magic) in [("a.csv", &b"time"[..]), ("a.png", b"\x89PNG"), ("a.vtk", b"# vtk"), ("a.json", b"{")] {
        let o = mesh(&["run", "examples/room.mesh", "--quiet", "--no-ask", "--save", &at(n)]);
        assert!(o.status.success(), "{}", text(&o));
        let b = std::fs::read(d.join(n)).unwrap();
        assert!(b.starts_with(magic), "{n} starts with {:?}", String::from_utf8_lossy(&b[..20]));
    }
    let o = mesh(&["emit", "wasm", "examples/room.mesh", "-o", &at("a.wasm")]);
    assert!(o.status.success() && std::fs::read(d.join("a.wasm")).unwrap().starts_with(b"\0asm"), "{}", text(&o));
    for k in ["ast", "ir", "adjoint", "clif", "llvm"] {
        let o = mesh(&["emit", k, "examples/room.mesh"]);
        assert!(o.status.success() && o.stdout.len() > 500, "{k}: {}", text(&o));
    }
    let o = mesh(&["build", "examples/room.mesh", "-o", &at("room")]);
    assert!(o.status.success(), "{}", text(&o));
    let o = Command::new(d.join("room")).args(["--quiet", "--set", "heater=46.8"]).output().unwrap();
    println!("{}", text(&o));
    assert!(o.status.success() && text(&o).contains("19"), "{}", text(&o));
    let o = Command::new(env!("CARGO_BIN_EXE_mesh")).args(["new", "Pond"]).current_dir(&d).output().unwrap();
    assert!(o.status.success(), "{}", text(&o));
    let made = std::fs::read_dir(&d).unwrap().map(|f| f.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "mesh")).expect("a program");
    let o = mesh(&["run", made.to_str().unwrap(), "--quiet"]);
    assert!(o.status.success(), "{}", text(&o));
}

/// Every whole program in the documentation has to compile, and every question in it to parse.
#[test]
fn the_documentation_is_right() {
    let d = dir("docs");
    let mut n = 0;
    for f in ["README.md", "docs/guide.md", "docs/reference.md"] {
        let s = std::fs::read_to_string(root().join(f)).unwrap();
        for b in s.split("```mesh\n").skip(1) {
            let p = d.join(format!("d{n}.mesh"));
            std::fs::write(&p, b.split("```").next().unwrap()).unwrap();
            let o = mesh(&["run", "--quiet", p.to_str().unwrap()]);
            println!("{f}\n{}", text(&o));
            assert!(o.status.success(), "in {f}:\n{}", text(&o));
            n += 1;
        }
    }
    assert!(n > 7);
}
