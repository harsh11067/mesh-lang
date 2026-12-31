//! `mesh lsp`: the language server. Any editor that speaks the protocol gets mistakes as you
//! type, meanings on hover, completions, an outline, go-to-definition, renaming and, on each
//! question in a program, a lens that asks it.

use crate::session;
use mesh_core::diag::Span;
use mesh_core::{ide, tidy};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, Write};

/// Bytes on our side; lines and UTF-16 units on the editor's.
fn place(text: &str, at: usize) -> Value {
    let at = (0..=at.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    json!({"line": text[..start].matches('\n').count(), "character": text[start..at].encode_utf16().count()})
}
fn range(text: &str, a: usize, b: usize) -> Value {
    json!({"start": place(text, a), "end": place(text, b.max(a))})
}
fn spot(text: &str, s: Span) -> Value {
    range(text, s.start as usize, s.end as usize)
}
fn offset(text: &str, p: &Value) -> usize {
    let (line, ch) = (p["line"].as_u64().unwrap_or(0) as usize, p["character"].as_u64().unwrap_or(0) as usize);
    let mut start = 0;
    for _ in 0..line {
        start = text[start..].find('\n').map_or(text.len(), |i| start + i + 1);
    }
    let mut units = 0;
    for (i, c) in text[start..].char_indices() {
        if units >= ch || c == '\n' {
            return start + i;
        }
        units += c.len_utf16();
    }
    text.len()
}

fn path(uri: &str) -> String {
    let raw = uri.strip_prefix("file://").unwrap_or(uri);
    let mut out = vec![];
    let b = raw.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match (b[i], raw.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn send(v: Value) {
    let s = v.to_string();
    let mut o = std::io::stdout().lock();
    let _ = write!(o, "Content-Length: {}\r\n\r\n{s}", s.len());
    let _ = o.flush();
}

fn receive(i: &mut impl BufRead) -> Option<Value> {
    let mut n = 0;
    loop {
        let mut l = String::new();
        if i.read_line(&mut l).ok()? == 0 {
            return None;
        }
        let l = l.trim();
        if l.is_empty() {
            break;
        }
        if let Some(v) = l.to_ascii_lowercase().strip_prefix("content-length:") {
            n = v.trim().parse().ok()?;
        }
    }
    let mut b = vec![0; n];
    i.read_exact(&mut b).ok()?;
    serde_json::from_slice(&b).ok()
}

pub fn serve() {
    let mut input = std::io::stdin().lock();
    let mut docs: HashMap<String, String> = HashMap::new();
    let mut leaving = false;
    while let Some(m) = receive(&mut input) {
        let method = m["method"].as_str().unwrap_or("");
        let p = &m["params"];
        let uri = p["textDocument"]["uri"].as_str().unwrap_or("").to_string();
        let file = path(&uri);
        let look = session::loader(&file);
        match method {
            "textDocument/didOpen" | "textDocument/didChange" => {
                let text = p["textDocument"]["text"].as_str().or_else(|| p["contentChanges"].as_array()?.last()?["text"].as_str()).unwrap_or("").to_string();
                publish(&uri, &file, &text, m["params"]["textDocument"]["version"].clone());
                docs.insert(uri, text);
                continue;
            }
            "textDocument/didClose" => {
                docs.remove(&uri);
                send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": {"uri": uri, "diagnostics": []}}));
                continue;
            }
            "exit" => std::process::exit(if leaving { 0 } else { 1 }),
            _ => {}
        }
        if m.get("id").is_none() {
            continue;
        }
        let text = docs.get(&uri).cloned().unwrap_or_default();
        let at = offset(&text, &p["position"]);
        let parse = || mesh_core::parser::parse(&file, &text, &look).and_then(mesh_core::check::check).ok();
        let result = match method {
            "initialize" => json!({
                "serverInfo": {"name": "mesh", "version": mesh_core::VERSION},
                "capabilities": {
                    "textDocumentSync": 1, "hoverProvider": true, "definitionProvider": true, "documentHighlightProvider": true,
                    "renameProvider": true, "documentSymbolProvider": true, "codeLensProvider": {"resolveProvider": false},
                    "completionProvider": {"triggerCharacters": ["[", " "]},
                    "executeCommandProvider": {"commands": ["mesh.answer"]},
                },
            }),
            "shutdown" => {
                leaving = true;
                Value::Null
            }
            "textDocument/hover" => ide::hover(parse().as_ref(), &text, at as u32).map_or(Value::Null, |(s, a, b)| json!({"range": spot(&text, s), "contents": {"kind": "markdown", "value": format!("```mesh\n{a}\n```\n{b}")}})),
            "textDocument/completion" => json!(ide::complete(&file, &text, at, &look).into_iter().map(|c| {
                let kind = match c.1 { "keyword" => 14, "function" => 3, "field" => 5, "param" | "let" => 6, "watch" => 10, "unit" => 11, "shape" => 7, "material" | "library" => 9, "palette" => 16, _ => 14 };
                json!({"label": c.0, "kind": kind, "detail": c.2})
            }).collect::<Vec<_>>()),
            "textDocument/definition" => parse().and_then(|c| {
                let s = ide::definition(&c, &text, at as u32)?;
                let src = &c.prog.sources[s.file as usize];
                // Built-in libraries have no file to go to.
                let to = if s.file == 0 { uri.clone() } else {
                    let f = std::path::Path::new(&file).parent()?.join(&src.name);
                    format!("file://{}", [f.clone(), f.with_extension("mesh")].into_iter().find(|f| f.exists())?.display())
                };
                Some(json!({"uri": to, "range": spot(&src.text, s)}))
            }).unwrap_or(Value::Null),
            "textDocument/documentHighlight" => json!(ide::uses(&text, at as u32).iter().map(|s| json!({"range": spot(&text, *s)})).collect::<Vec<_>>()),
            "textDocument/rename" => {
                let to = p["newName"].as_str().unwrap_or("");
                // Only names declared in this file: built-in words can't be renamed.
                let own = parse().and_then(|c| ide::definition(&c, &text, at as u32)).is_some_and(|s| s.file == 0);
                if own && to.chars().enumerate().all(|(i, c)| c == '_' || c.is_alphabetic() || i > 0 && c.is_alphanumeric()) && !to.is_empty() {
                    json!({"changes": {uri.clone(): ide::uses(&text, at as u32).iter().map(|s| json!({"range": spot(&text, *s), "newText": to})).collect::<Vec<_>>()}})
                } else {
                    Value::Null
                }
            }
            "textDocument/documentSymbol" => json!(parse().map_or(vec![], |c| ide::symbols(&c)).iter().map(|s| {
                let r = range(&text, s["at"]["from"].as_u64().unwrap_or(0) as usize, s["at"]["to"].as_u64().unwrap_or(0) as usize);
                let kind = match s["kind"].as_str().unwrap_or("") { "field" => 8, "param" => 14, "let" => 13, "rule" => 12, "watch" => 7, "scenario" => 3, _ => 24 };
                json!({"name": s["name"], "kind": kind, "range": r, "selectionRange": r})
            }).collect::<Vec<_>>()),
            "textDocument/codeLens" => json!(parse().map_or(vec![], |c| c.prog.questions.iter().filter(|q| q.span.file == 0).map(|q| json!({"range": spot(&text, q.span), "command": {"title": "Ask", "command": "mesh.ask", "arguments": [uri, tidy(&q.text)]}})).collect::<Vec<_>>())),
            "workspace/executeCommand" => {
                let a = &p["arguments"];
                let (u, q) = (a[0].as_str().unwrap_or(""), a[1].as_str().unwrap_or(""));
                json!(answer(&path(u), docs.get(u).cloned(), q))
            }
            _ => {
                send(json!({"jsonrpc": "2.0", "id": m["id"], "error": {"code": -32601, "message": format!("mesh does not do {method}")}}));
                continue;
            }
        };
        send(json!({"jsonrpc": "2.0", "id": m["id"], "result": result}));
    }
}

fn answer(file: &str, text: Option<String>, q: &str) -> String {
    let m = match session::compile(file, text, session::backend("jit")) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let s = session::Session::with(m, &Default::default());
    match s.questions(q) {
        Err(e) => e,
        Ok(qs) => qs.iter().map(|q| s.try_ask(q).map_or_else(|e| e.render(&s.prog().sources), |a| format!("> {}\n{}", q.text, a.text(92)))).collect::<Vec<_>>().join("\n\n"),
    }
}

fn publish(uri: &str, file: &str, text: &str, version: Value) {
    let (found, _) = ide::problems(file, text, &session::loader(file));
    let list: Vec<Value> = found
        .iter()
        .map(|d| {
            let here = d["file"].as_u64() == Some(0);
            let r = if here { range(text, d["from"].as_u64().unwrap_or(0) as usize, d["to"].as_u64().unwrap_or(0) as usize) } else { range(text, 0, 0) };
            let msg = d["hint"].as_str().map_or(d["message"].as_str().unwrap_or("").to_string(), |h| format!("{}\n{h}", d["message"].as_str().unwrap_or("")));
            json!({"range": r, "severity": if d["severity"] == "error" { 1 } else { 2 }, "source": "mesh", "message": msg})
        })
        .collect();
    let mut p = json!({"uri": uri, "diagnostics": list});
    if !version.is_null() {
        p["version"] = version;
    }
    send(json!({"jsonrpc": "2.0", "method": "textDocument/publishDiagnostics", "params": p}));
}
