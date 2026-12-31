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
    assert!(ask(f, "find heater so desk > 19 degC").contains("46.8"));
    // The found value must hold up in a run of its own.
    let o = mesh(&["ask", f, "expect desk = 19 degC +- 0.05 K", "--quiet", "--set", "heater=46.8"]);
    assert!(o.status.success(), "{}", text(&o));
    for q in ["why not desk > 19 degC", "budget warm", "when desk < 11 degC", "find where heater on 5% maximize desk", "how sure desk", "find leak minimize leak so desk > 9.8 degC"] {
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
    let mut all = vec![];
    for f in ["README.md", "docs/guide.md", "docs/reference.md", "docs/roof.md"] {
        let s = std::fs::read_to_string(root().join(f)).unwrap();
        for b in s.split("```mesh\n").skip(1) {
            let p = d.join(format!("d{}.mesh", all.len()));
            std::fs::write(&p, b.split("```").next().unwrap()).unwrap();
            all.push((f, p));
        }
    }
    let n = all.len();
    for few in all.chunks(3) {
        let went: Vec<_> = few.iter().map(|(f, p)| {
            // Whether answers survive a challenge has tests of its own.
            let c = Command::new(env!("CARGO_BIN_EXE_mesh")).args(["run", "--quiet", "--trust"]).arg(p).current_dir(root()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().unwrap();
            (f, c)
        }).collect();
        for (f, c) in went {
            let o = c.wait_with_output().unwrap();
            assert!(o.status.success(), "in {f}:\n{}", text(&o));
        }
    }
    assert!(n > 7);
}

// ---- answers that used to be wrong -------------------------------------------------------------
// Each of these was found by a reviewer in version 0.6.

fn world(name: &str, text: &str) -> String {
    let p = dir(&format!("answers-{name}")).join(name);
    std::fs::write(&p, text).unwrap();
    p.display().to_string()
}
fn json(args: &[&str], name: &str) -> serde_json::Value {
    let p = dir(&format!("answers-{name}")).join(name).display().to_string();
    let o = mesh(&[args, &["--quiet", "--save", &p]].concat());
    println!("{}", text(&o));
    serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap()
}
fn fates(a: &serde_json::Value) -> Vec<(String, String)> {
    a["trial"]["checks"].as_array().unwrap().iter().map(|c| (c["name"].as_str().unwrap().into(), c["fate"].as_str().unwrap().into())).collect()
}

/// Steps sized for stability, not accuracy, used to leak into fitted constants: k came out as
/// 0.195 with an error bar that said otherwise. The data here is exact, for k = 0.2, room = 21.
#[test]
fn fits_without_a_bias_of_its_own() {
    let exact: Vec<String> = [0, 5, 10, 15, 20, 30, 40, 50].iter().map(|t| format!("{t}: {:.6}", 21.0 + 67.0 * (-0.2 * *t as f64).exp())).collect();
    let f = world("fit.mesh", &format!("world Fit\nspace grid 12 x 5\nfield temp = 88\nparam k = 0.10 from 0 to 1\nparam room = 20 from 10 to 35\ntemp' = -k * (temp - room)\nwatch cup = average temp\ndata cup = {}\nrun 50\n", exact.join(", ")));
    let a = json(&["ask", &f, "find k, room so cup fits data"], "fit.json");
    assert!((a["changes"][0]["value"].as_f64().unwrap() - 0.2).abs() < 1e-5, "{}", a["changes"]);
    assert_eq!(a["trial"]["fate"], "held");
}

/// Two causes that cover for each other were both reported as making no difference.
#[test]
fn names_causes_that_cover_for_each_other() {
    let f = world("alarm.mesh", "world Alarm\nspace grid 8 x 8\nfield smoke = 0\nfield heat = 0\nfield alarm = 0\nparam s = 5 from 0 to 10\nparam h = 5 from 0 to 10\nsmoke' = s - smoke\nheat' = h - heat\nalarm' = max(1 when smoke > 1 else 0, 1 when heat > 1 else 0) - alarm\nwatch loud = average alarm\nrun 10\n");
    let a = json(&["ask", &f, "why loud"], "alarm.json");
    let head = a["headline"].as_str().unwrap();
    assert!(head.contains("cover for each other"), "{head}");
    assert!(fates(&a).contains(&("Causes taken away together".into(), "mended".into())), "{}", a["trial"]);
}

/// A goal that can be reached, though only in a small corner, was called out of reach.
#[test]
fn looks_twice_before_giving_up() {
    let f = world("narrow.mesh", "world Narrow\nspace grid 8 x 8\nfield u = 0\nparam a = 0.5 from 0 to 1\nparam b = 0.5 from 0 to 1\nparam c = 0.5 from 0 to 1\nu' = exp(-((a-0.93)^2 + (b-0.07)^2 + (c-0.91)^2) / 0.004) - u\nwatch w = average u\nrun 20\n");
    let a = json(&["ask", &f, "find a, b, c so w > 0.9"], "narrow.json");
    assert_eq!(a["ok"], true, "{}", a["headline"]);
    // And when it really isn't there, the answer says what was tried, not that it can't be.
    let a = json(&["ask", &f, "find a so w > 0.9"], "nowhere.json");
    let head = a["headline"].as_str().unwrap();
    assert!(a["ok"] == false && head.contains("I found no way") && head.contains("tries"), "{head}");
}

/// The heat sink came out at 145.8 K, worse than straight fins. It has to beat the best plain
/// shape, and still beat it on cells half the size.
#[test]
fn a_design_beats_plain_shapes() {
    let a = json(&["ask", "examples/heatsink.mesh", "find where copper = 1 on 15% minimize typical"], "sink.json");
    let row = |name: &str| -> f64 {
        let t = a["parts"].as_array().unwrap().iter().filter(|p| p["kind"] == "table").flat_map(|p| p["rows"].as_array().unwrap()).find(|r| r[0].as_str().unwrap().starts_with(name)).unwrap();
        t[1].as_str().unwrap().split(' ').next().unwrap().parse().unwrap()
    };
    let (found, plain) = (row("this design"), row("best plain shape"));
    assert!(found < 0.98 * plain && (found - 88.0).abs() < 1.5, "found {found}, plain {plain}");
    let f = fates(&a);
    assert!(f.contains(&("Smaller cells".into(), "held".into())) && a["trial"]["fate"] == "held", "{f:?}");
}

#[test]
fn says_when_an_answer_breaks() {
    // 19 degrees to within 0.05 is true on this grid and false on a finer one.
    let q = "expect desk = 19 degC +- 0.05 K";
    let a = json(&["ask", "examples/room.mesh", q, "--set", "heater=46.8"], "broke.json");
    assert_eq!(a["trial"]["fate"], "broke");
    let a = json(&["ask", "examples/room.mesh", q, "--set", "heater=46.8", "--trust"], "trust.json");
    assert!(a["trial"].is_null());
    let a = json(&["challenge", "examples/coffee.mesh", "why cup"], "hard.json");
    assert!(fates(&a).len() >= 2, "{}", a["trial"]);
}

#[test]
fn serves_assistants() {
    use std::io::Write;
    let mut c = Command::new(env!("CARGO_BIN_EXE_mesh")).arg("mcp").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let room = std::fs::read_to_string(root().join("examples/room.mesh")).unwrap();
    let tool = |id: u32, name: &str, a: serde_json::Value| serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": a}});
    let mut i = c.stdin.take().unwrap();
    let mut say = |v: serde_json::Value| writeln!(i, "{v}").unwrap();
    say(serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}));
    say(serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    say(serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    say(tool(3, "write_world", serde_json::json!({"source": room.replace("heater *", "heatr *")})));
    say(tool(4, "write_world", serde_json::json!({"source": "use \"/etc/hostname\"\nworld A\nspace grid 8\nfield a = 1\nrun 1"})));
    say(tool(5, "write_world", serde_json::json!({"source": room})));
    // Calls run side by side, so wait for the world before asking about it.
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(c.stdout.take().unwrap())).map(|l| serde_json::from_str::<serde_json::Value>(&l.unwrap()).unwrap());
    let got: Vec<_> = lines.by_ref().take(5).collect();
    let find = |all: &[serde_json::Value], id: u32| all.iter().find(|v| v["id"] == id).unwrap()["result"].clone();
    assert_eq!(find(&got, 1)["protocolVersion"], "2025-06-18");
    assert_eq!(find(&got, 2)["tools"].as_array().unwrap().len(), 3);
    assert!(find(&got, 3)["isError"] == true && find(&got, 3)["content"][0]["text"].as_str().unwrap().contains("heater"));
    assert!(find(&got, 4)["isError"] == true, "worlds from an assistant must not read files");
    assert_eq!(find(&got, 5)["structuredContent"]["world"], "Room");
    say(tool(6, "ask", serde_json::json!({"world": "Room", "question": "why desk", "set": {"heater": 20}})));
    let a = find(&[lines.next().unwrap()], 6);
    assert!(!a["structuredContent"]["answers"][0]["trial"].is_null(), "{a}");
    drop(i);
    assert!(c.wait().unwrap().success());
}
