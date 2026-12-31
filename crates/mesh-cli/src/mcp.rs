//! `mesh mcp`: a small server for assistants, over the Model Context Protocol. An assistant
//! can write a world, ask it questions and have the answers challenged. What comes back is
//! computed here; the assistant only decides what to describe and what to ask.
//!
//! Worlds live in memory and can use the standard library, but no files.

use crate::session::{self, Session};
use mesh_core::ask::Asker;
use mesh_core::challenge::{ALL, USUAL};
use mesh_core::report::num;
use mesh_core::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const REFERENCE: &str = include_str!("../../../docs/reference.md");
const EXAMPLES: [(&str, &str); 4] = [
    ("room", include_str!("../../../examples/room.mesh")),
    ("roof", include_str!("../../../examples/roof.mesh")),
    ("heatsink", include_str!("../../../examples/heatsink.mesh")),
    ("coffee", include_str!("../../../examples/coffee.mesh")),
];
const HOW: &str = "MESH describes physical worlds on a grid and answers questions about them by running them. \
Read the resource mesh://reference before writing a first world, and mesh://examples/room for the shape of one. \
Use write_world, fix what it complains about, then ask. Every answer comes with the attempts that were made to break it: \
pass on what they say, including when an answer broke or wasn't decided. Use challenge before anyone relies on a number. \
The answers are about the world as written; whether that world resembles the real one is for you and the person to judge, \
so say what it leaves out.";

type Worlds = Arc<Mutex<HashMap<String, Arc<Model>>>>;

fn send(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn tools() -> Value {
    let change = |hint: &str| json!({"type": "object", "additionalProperties": {"type": ["number", "string"]}, "description": hint});
    let question = json!({"type": "string", "description": "In MESH, such as: why desk | find heater so desk > 19 degC | find where copper = 1 on 15% minimize hottest | when desk > 19 degC | how sure desk | why not desk > 19 degC | budget warm"});
    let asks = json!({"type": "object", "required": ["world", "question"], "properties": {
        "world": {"type": "string", "description": "The name write_world gave"},
        "question": question,
        "set": change("Parameters to change first, each in its own unit, such as {\"heater\": 20}")}});
    json!([
        {"name": "write_world", "title": "Write a world",
         "description": "Compiles a MESH program and runs it once. Returns its parameters, what it watches and how that went, or the mistakes with their lines. Writing a world again under the same name replaces it.",
         "inputSchema": {"type": "object", "required": ["source"], "properties": {"source": {"type": "string", "description": "The whole program, beginning with \"world NAME\""}}},
         "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}},
        {"name": "ask", "title": "Ask a question",
         "description": "Answers a question about a world by running it again and again, then tries to break the answer with shorter steps, finer cells and rival designs, as far as that is quick.",
         "inputSchema": asks, "annotations": {"readOnlyHint": true, "openWorldHint": false}},
        {"name": "challenge", "title": "Challenge an answer",
         "description": "Asks a question and does everything there is to break the answer, including a measurement of how fast the error shrinks. Can take minutes.",
         "inputSchema": asks, "annotations": {"readOnlyHint": true, "openWorldHint": false}},
    ])
}

fn write_world(a: &Value, worlds: &Worlds, tell: Tell) -> Result<(String, Value), String> {
    let text = a["source"].as_str().ok_or("write_world needs the program, as \"source\".")?;
    let show = |(d, s): (Diag, Vec<Source>)| d.render(&s);
    let only = |n: &str| format!("\"{n}\" is a file, and worlds written here can only use the standard library.");
    let parsed = parser::parse("world.mesh", text, &|_: &str| None).map_err(|e| {
        let s = show(e);
        // Say why a file can't be found, instead of leaving it a mystery.
        match text.lines().find_map(|l| l.trim().strip_prefix("use \"")?.split('"').next()) {
            Some(n) if stdlib(n).is_none() => format!("{s}\n{}", only(n)),
            _ => s,
        }
    })?;
    let c = check::check(parsed).map_err(show)?;
    let sources = c.prog.sources.clone();
    let m = Model::new(c, session::backend("jit")).map_err(|d| d.render(&sources))?;
    let mut r = Run::new(&m, &m.params(), Default::default()).map_err(|d| d.render(&sources))?;
    while r.advance().map_err(|d| d.render(&sources))? {
        if tell("Running it", r.t / r.end) {
            return Err("Stopped.".into());
        }
    }
    let c = &m.c;
    let name = c.prog.name.clone();
    let mut out = format!("{name} compiles and runs: {} cells, {} steps.", m.l.grid.count(), r.steps());
    let mut watches = vec![];
    for (w, u) in c.prog.watches.iter().zip(&c.watch_units) {
        let v = r.series(watches.len());
        let (a, b) = (v[0], *v.last().unwrap());
        out += &format!("\n  {} went from {} to {}", w.name, u.say(a), u.say(b));
        watches.push(json!({"name": w.name, "start": u.show(a), "end": u.show(b), "unit": u.label}));
    }
    let mut params = vec![];
    for p in &c.prog.params {
        let v = |v: f64| p.unit.as_ref().map_or(v, |u| u.show(v));
        let label = p.unit.as_ref().map_or("", |u| u.label.as_str());
        out += &format!("\n  parameter {} = {} {label} (from {} to {})", p.name, num(v(p.value)), num(v(p.lo)), num(v(p.hi)));
        params.push(json!({"name": p.name, "value": v(p.value), "from": v(p.lo), "to": v(p.hi), "unit": label}));
    }
    let questions: Vec<String> = c.prog.questions.iter().map(|q| tidy(&q.text)).collect();
    questions.iter().for_each(|q| out += &format!("\n  asks: {q}"));
    for w in &c.warnings {
        out += &format!("\n\n{}", w.render(&sources));
    }
    worlds.lock().unwrap().insert(name.clone(), m.clone());
    Ok((out, json!({"world": name, "watches": watches, "parameters": params, "questions": questions})))
}

fn ask(a: &Value, worlds: &Worlds, effort: f64, tell: Tell) -> Result<(String, Value), String> {
    let name = a["world"].as_str().unwrap_or("");
    let m = {
        let w = worlds.lock().unwrap();
        w.get(name).cloned().ok_or_else(|| {
            let have = w.keys().cloned().collect::<Vec<_>>().join(", ");
            format!("There is no world called \"{name}\". {}", if have.is_empty() { "Use write_world first.".into() } else { format!("There is {have}.") })
        })?
    };
    let mut s = Session::with(m, &Default::default());
    for (k, v) in a["set"].as_object().into_iter().flatten() {
        s.set(k, &v.as_str().map_or_else(|| v.to_string(), String::from))?;
    }
    let (mut text, mut all) = (vec![], vec![]);
    for q in s.questions(a["question"].as_str().ok_or("Which question?")?)? {
        let a = Asker::new(s.m.clone(), s.p.clone(), tell).ask_hard(&q, effort).map_err(|d| d.render(&s.prog().sources))?;
        text.push(a.text(100));
        let v = a.json();
        all.push(json!({"question": tidy(&q.text), "headline": v["headline"], "holds": v["ok"], "changes": v["changes"], "trial": v["trial"], "runs": v["runs"]}));
    }
    Ok((text.join("\n\n"), json!({"answers": all})))
}

type Tell<'a> = &'a (dyn Fn(&str, f64) -> bool + Sync);

fn call(m: &Value, worlds: &Worlds, stop: &AtomicBool) -> Value {
    let p = &m["params"];
    let token = &p["_meta"]["progressToken"];
    let last = Mutex::new((std::time::Instant::now(), 0.0f64));
    let tell = |note: &str, done: f64| {
        if !token.is_null() {
            if let Ok(mut l) = last.try_lock() {
                // Progress has to go up, and an editor needn't hear of it all the time.
                if l.0.elapsed().as_millis() > 200 && done > l.1 {
                    *l = (std::time::Instant::now(), done);
                    send(json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": {"progressToken": token, "progress": done, "total": 1, "message": note}}));
                }
            }
        }
        stop.load(Ordering::Relaxed)
    };
    let a = &p["arguments"];
    let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match p["name"].as_str().unwrap_or("") {
        "write_world" => Some(write_world(a, worlds, &tell)),
        "ask" => Some(ask(a, worlds, USUAL, &tell)),
        "challenge" => Some(ask(a, worlds, ALL, &tell)),
        _ => None,
    }));
    match got {
        Ok(None) => json!({"error": {"code": -32602, "message": format!("There is no tool called {}", p["name"])}}),
        Ok(Some(Ok((text, data)))) => json!({"result": {"content": [{"type": "text", "text": text}], "structuredContent": data}}),
        Ok(Some(Err(e))) => json!({"result": {"content": [{"type": "text", "text": e}], "isError": true}}),
        Err(_) => json!({"result": {"content": [{"type": "text", "text": "MESH itself broke on this. That is a bug in MESH, not in the world."}], "isError": true}}),
    }
}

fn read(uri: &str) -> Option<&'static str> {
    if uri == "mesh://reference" {
        return Some(REFERENCE);
    }
    let n = uri.strip_prefix("mesh://examples/")?;
    EXAMPLES.iter().find(|e| e.0 == n).map(|e| e.1)
}

pub fn serve() {
    let worlds: Worlds = Default::default();
    let running: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>> = Default::default();
    let mut threads = vec![];
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        let Ok(m) = serde_json::from_str::<Value>(&line) else {
            send(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "That is not JSON"}}));
            continue;
        };
        let (id, method) = (m["id"].clone(), m["method"].as_str().unwrap_or("").to_string());
        if method == "notifications/cancelled" {
            if let Some(s) = running.lock().unwrap().get(&m["params"]["requestId"].to_string()) {
                s.store(true, Ordering::Relaxed);
            }
        }
        if id.is_null() {
            continue;
        }
        let answer = match method.as_str() {
            "initialize" => {
                let want = m["params"]["protocolVersion"].as_str().unwrap_or("");
                json!({"result": {"protocolVersion": VERSIONS.iter().find(|v| **v == want).unwrap_or(&VERSIONS[0]),
                    "capabilities": {"tools": {}, "resources": {}}, "serverInfo": {"name": "mesh", "title": "MESH", "version": VERSION}, "instructions": HOW}})
            }
            "ping" => json!({"result": {}}),
            "tools/list" => json!({"result": {"tools": tools()}}),
            "resources/list" => {
                let mut all = vec![json!({"uri": "mesh://reference", "name": "reference", "title": "The MESH language", "mimeType": "text/markdown"})];
                all.extend(EXAMPLES.iter().map(|(n, t)| json!({"uri": format!("mesh://examples/{n}"), "name": n, "description": t.lines().take_while(|l| l.starts_with('#')).map(|l| l.trim_start_matches(['#', ' '])).collect::<Vec<_>>().join(" "), "mimeType": "text/plain"})));
                json!({"result": {"resources": all}})
            }
            "resources/templates/list" => json!({"result": {"resourceTemplates": []}}),
            "resources/read" => match read(m["params"]["uri"].as_str().unwrap_or("")) {
                Some(t) => json!({"result": {"contents": [{"uri": m["params"]["uri"], "mimeType": if t == REFERENCE { "text/markdown" } else { "text/plain" }, "text": t}]}}),
                None => json!({"error": {"code": -32002, "message": "There is no such resource"}}),
            },
            "tools/call" => {
                // Each call has a thread of its own, so that it can be cancelled.
                let (worlds, running, stop) = (worlds.clone(), running.clone(), Arc::new(AtomicBool::new(false)));
                running.lock().unwrap().insert(id.to_string(), stop.clone());
                threads.push(std::thread::spawn(move || {
                    let mut a = call(&m, &worlds, &stop);
                    running.lock().unwrap().remove(&id.to_string());
                    if !stop.load(Ordering::Relaxed) {
                        (a["jsonrpc"], a["id"]) = ("2.0".into(), id);
                        send(a);
                    }
                }));
                continue;
            }
            _ => json!({"error": {"code": -32601, "message": format!("mesh does not do {method}")}}),
        };
        let mut a = answer;
        (a["jsonrpc"], a["id"]) = ("2.0".into(), id);
        send(a);
    }
    // Finish what was asked before the other side stopped talking.
    threads.into_iter().for_each(|t| drop(t.join()));
}
