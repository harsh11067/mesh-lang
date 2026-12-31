//! What an editor needs: mistakes, meanings, completions and an outline. The language server
//! and the Studio both ask here, so they always agree with the compiler.

use crate::ast::*;
use crate::check::{self, Checked, Sym, FUNCTIONS};
use crate::diag::{Diag, Span};
use crate::lexer::{lex, T};
use crate::parser::{self, Loader, MODELS, PALETTES, STATEMENTS};
use crate::report::num;
use crate::units::{self, Unit};
use serde_json::{json, Value};

/// What each statement does, with an example.
pub const HELP: &[(&str, &str, &str)] = &[
    ("world", "Names the world.", "world Kitchen"),
    ("space", "How finely space is divided, and how big it is. \"wrap\" joins opposite sides; \"cells\" divides it irregularly.", "space grid 64 x 48 size 4 m x 3 m"),
    ("field", "A quantity that has a value everywhere, with what it starts as.", "field heat [degC] = 15"),
    ("vector", "A quantity with a direction everywhere.", "vector push [m/s] = (0, 0)"),
    ("flow", "A movement that never piles up, like air or water: pressure is worked out for you.", "flow air [m/s] = (0, 0)"),
    ("param", "A number you can turn. The range is where \"find\" may look; +- says how well you know it.", "param leak = 0.03 +- 0.01 from 0 to 0.2"),
    ("let", "A name for a formula or a shape. With arguments, it is a function.", "let heater = circle(0.2, 0.5, 0.08)"),
    ("table", "A curve given by points, read between them in straight lines.", "table supply = 0: 0, 6: 1, 24: 0"),
    ("material", "Something the world can be made of, with its properties.", "material cork: k = 0.04 W/m/K, rho = 120 kg/m^3, cp = 1800 J/kg/K"),
    ("fill", "Makes the world, or a part of it, out of a material. Later lines win.", "fill brick in rect(0.4, 0, 0.6, 1)"),
    ("start", "What a field is at the beginning, everywhere or in one place.", "start heat = 90 in circle(0.5, 0.5, 0.1)"),
    ("wall", "Nothing passes through here.", "wall rect(0.5, 0, 0.53, 0.65)"),
    ("hold", "Keeps a field at a value in a shape or along a side.", "hold heat = 5 at right"),
    ("open", "Lets a flow in and out along a side.", "open right"),
    ("slip", "Lets a flow slide along a side without friction.", "slip top, bottom"),
    ("watch", "A number to follow while the world runs. Rules can read it too.", "watch desk = average heat in circle(0.8, 0.3, 0.05)"),
    ("tally", "A number added up over time, like energy used.", "tally used = total power * heater"),
    ("data", "Measurements of something watched. \"find ... so x fits data\" matches them.", "data desk = 0: 12, 5: 14.1, 10: 15.8"),
    ("scenario", "A named set of parameter values.", "scenario winter: outside = -5, wind = 3"),
    ("show", "What to draw, and in which colours.", "show heat as warmth"),
    ("model", "What the world is a model of, for the Studio to draw. It changes only the picture, never a result.", "model room"),
    ("run", "For how long, or until nothing changes.", "run 40 min"),
    ("solver", "How time is stepped. \"auto\" is nearly always right.", "solver precise tolerance 1e-5"),
    ("unit", "Declares units of your own.", "unit people"),
    ("use", "Brings in a library or another file.", "use materials"),
    ("why", "Which causes make a reading what it is. Each one is switched off in turn and the world is run again.", "why desk"),
    ("find", "Looks for parameter values, or places, that give what you want.", "find heater minimize heater so desk > 19"),
    ("budget", "Where a quantity comes from and where it goes.", "budget heat"),
    ("when", "The moments at which something becomes true.", "when desk > 19"),
    ("how", "\"how sure\": how much the doubt in the parameters matters.", "how sure desk"),
    ("compare", "Runs the world with different values or scenarios side by side.", "compare insulation = 1, 2, 4"),
    ("expect", "Something that should hold. \"mesh test\" checks it.", "expect desk = 9.45 +- 0.1"),
];

const SHAPES: &[(&str, &str)] = &[
    ("circle", "circle(x, y, radius)"),
    ("rect", "rect(left, bottom, right, top)"),
    ("line", "line(x1, y1, x2, y2, width)"),
    ("box", "box(x1, y1, z1, x2, y2, z2), in three dimensions"),
    ("sphere", "sphere(x, y, z, radius), in three dimensions"),
];

const WORDS: &[(&str, &str)] = &[
    ("in", "Only inside a shape."),
    ("at", "At a point, a moment or a side."),
    ("so", "What must be true of the answer."),
    ("minimize", "Among all answers that work, prefer the lowest."),
    ("maximize", "Among all answers that work, prefer the highest."),
    ("average", "The mean over a region, weighted by area."),
    ("total", "Added up over a region: a value times its area."),
    ("highest", "The highest value in a region, or over time."),
    ("lowest", "The lowest value in a region, or over time."),
    ("outside", "Everything but a shape."),
    ("else", "The value where the condition does not hold."),
    ("up", "The direction up, as a vector."),
    ("down", "The direction down, as a vector."),
    ("left", "The left side, or the direction left."),
    ("right", "The right side, or the direction right."),
    ("top", "The top side."),
    ("bottom", "The bottom side."),
    ("front", "The near side, in three dimensions."),
    ("back", "The far side, in three dimensions."),
    ("x", "Position from left to right."),
    ("y", "Position from bottom to top (front to back in three dimensions)."),
    ("z", "Height, in three dimensions."),
    ("t", "Time since the start."),
    ("pi", "3.14159..."),
];

fn at(c: &Program, s: Span) -> Value {
    json!({"file": s.file, "from": s.start, "to": s.end, "line": c.line(s)})
}

pub fn diagnostic(d: &Diag, severity: &str) -> Value {
    json!({"message": d.msg, "hint": d.hint, "severity": severity, "file": d.span.map(|s| s.file), "from": d.span.map(|s| s.start), "to": d.span.map(|s| s.end)})
}

/// Everything the compiler has to say about a program, without running it.
pub fn problems(name: &str, text: &str, loader: Loader) -> (Vec<Value>, Option<Checked>) {
    let c = match parser::parse(name, text, loader).and_then(check::check) {
        Ok(c) => c,
        Err((d, _)) => return (vec![diagnostic(&d, "error")], None),
    };
    let mut out: Vec<Value> = c.warnings.iter().map(|w| diagnostic(w, "warning")).collect();
    match crate::lower::lower(&c) {
        Err(d) => out.push(diagnostic(&d, "error")),
        Ok(l) => {
            if let Err(d) = crate::geometry::Geometry::new(&c, &l.grid, &l.p0) {
                out.push(diagnostic(&d, "error"));
            }
        }
    }
    (out, Some(c))
}

/// The whole statement a name was declared in, as far as its first line goes.
fn statement(p: &Program, s: Span) -> String {
    let t = &p.sources[s.file as usize].text;
    let from = t[..s.start as usize].rfind('\n').map_or(0, |i| i + 1);
    crate::tidy(t[from..].lines().next().unwrap_or(""))
}

fn unit_note(u: &Option<Unit>) -> String {
    u.as_ref().map_or(String::new(), |u| format!(" [{}]", u.label))
}

/// What the name at a byte offset means, as (where it stands, heading, explanation).
pub fn hover(c: Option<&Checked>, text: &str, offset: u32) -> Option<(Span, String, String)> {
    let toks = lex(text, 0).ok()?;
    let k = toks.iter().position(|t| t.t == T::Name && t.span.start <= offset && offset <= t.span.end)?;
    let t = &toks[k];
    let n = t.s.as_str();
    let first = k == 0 || toks[k - 1].t == T::Nl;
    let some = |a: String, b: String| Some((t.span, a, b));
    if first {
        if let Some(h) = HELP.iter().find(|h| h.0 == n) {
            return some(h.2.into(), h.1.into());
        }
    }
    // After a number or inside brackets, a name is a unit.
    let unit = k > 0 && (matches!(toks[k - 1].t, T::Num(_)) || matches!(toks[k - 1].s.as_str(), "[" | "/" | "per"));
    if unit {
        if let Some((f, off, dim)) = units::lookup(n) {
            return some(n.into(), if off != 0.0 { "A temperature. Inside MESH it is kept in kelvin.".into() } else if dim.is_one() { format!("{} (a plain number)", num(f)) } else { format!("{} {dim}", num(f)) });
        }
    }
    if let Some(c) = c {
        let p = &c.prog;
        if let Some(s) = c.syms.get(n) {
            let line = |s: Span| if s.file == 0 { format!("line {}", p.line(s)) } else { p.sources[s.file as usize].name.clone() };
            return match s {
                Sym::Field(i) => {
                    let f = &p.fields[*i];
                    let kind = match f.kind { FieldKind::Scalar => "field", FieldKind::Vector => "vector", FieldKind::Flow => "flow" };
                    let rule = p.rules.iter().find(|r| r.field == f.name);
                    some(format!("{kind} {}{}", f.name, unit_note(&f.unit)), rule.map_or("Nothing changes it.".into(), |r| format!("Changes by the rule on {}: {}", line(r.span), crate::tidy(p.text(r.span)))))
                }
                Sym::Param(i) => {
                    let q = &p.params[*i];
                    let u = q.unit.clone().unwrap_or_else(Unit::none);
                    some(format!("param {} = {}", q.name, u.say(q.value)), format!("From {} to {}.{}", u.say(q.lo), u.say(q.hi), q.sigma.map_or(String::new(), |s| format!(" Known to +- {}.", num(s / u.factor)))))
                }
                Sym::Let(i) => {
                    let l = &p.lets[*i];
                    some(statement(p, l.span), check::describe(c, &l.e).unwrap_or_default())
                }
                Sym::Watch(i) => {
                    let w = &p.watches[*i];
                    some(statement(p, w.span), format!("Shown in {}.", if c.watch_units[*i].label.is_empty() { "plain numbers" } else { &c.watch_units[*i].label }))
                }
                Sym::Prop(i) => some(n.into(), format!("A property of the materials here: {}.", p.materials.iter().filter(|m| m.props.iter().any(|q| q.0 == c.props[*i].name)).map(|m| m.name.as_str()).take(8).collect::<Vec<_>>().join(", "))),
                _ => WORDS.iter().find(|w| w.0 == n).and_then(|w| some(n.into(), w.1.into())),
            };
        }
        if let Some(m) = p.materials.iter().find(|m| m.name == n) {
            return some(format!("material {n}"), m.props.iter().map(|q| format!("{} = {}", q.0, p.text(q.2))).collect::<Vec<_>>().join(", "));
        }
    }
    if let Some(f) = FUNCTIONS.iter().find(|f| f.0 == n) {
        let (sig, about) = f.3.split_once(": ").unwrap_or((f.3, ""));
        return some(sig.into(), about.into());
    }
    if let Some(s) = SHAPES.iter().find(|s| s.0 == n) {
        return some(s.1.into(), "A shape: 1 inside, 0 outside, and a fraction for cells on the edge.".into());
    }
    if let Some(w) = WORDS.iter().find(|w| w.0 == n) {
        return some(n.into(), w.1.into());
    }
    HELP.iter().find(|h| h.0 == n).and_then(|h| some(h.2.into(), h.1.into()))
}

/// Where the thing named at an offset was declared.
pub fn definition(c: &Checked, text: &str, offset: u32) -> Option<Span> {
    let t = lex(text, 0).ok()?.into_iter().find(|t| t.t == T::Name && t.span.start <= offset && offset <= t.span.end)?;
    let p = &c.prog;
    Some(match c.syms.get(&t.s) {
        Some(Sym::Field(i)) => p.fields[*i].span,
        Some(Sym::Param(i)) => p.params[*i].span,
        Some(Sym::Let(i)) => p.lets[*i].span,
        Some(Sym::Watch(i)) => p.watches[*i].span,
        _ => p.materials.iter().find(|m| m.name == t.s)?.span,
    })
}

/// Everywhere a name is used in the main file.
pub fn uses(text: &str, offset: u32) -> Vec<Span> {
    let Ok(toks) = lex(text, 0) else { return vec![] };
    let Some(n) = toks.iter().find(|t| t.t == T::Name && t.span.start <= offset && offset <= t.span.end).map(|t| t.s.clone()) else { return vec![] };
    toks.into_iter().filter(|t| t.t == T::Name && t.s == n).map(|t| t.span).collect()
}

/// (label, kind, detail)
pub type Choice = (String, &'static str, String);

/// What could be written at an offset. The program is usually broken while someone types, so
/// names come from a parse without the current line, and from a plain scan if even that fails.
pub fn complete(name: &str, text: &str, offset: usize, loader: Loader) -> Vec<Choice> {
    let offset = (0..=offset.min(text.len())).rev().find(|o| text.is_char_boundary(*o)).unwrap_or(0);
    let start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |i| offset + i);
    let before = &text[start..offset];
    if before.contains('#') {
        return vec![];
    }
    let part: String = before.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<Vec<_>>().into_iter().rev().collect();
    let head = before[..before.len() - part.len()].trim_end();
    let words: Vec<&str> = head.split_whitespace().collect();
    let first = words.first().copied().unwrap_or("");
    let list = |v: &[&str], k: &'static str| v.iter().map(|s| (s.to_string(), k, String::new())).collect::<Vec<Choice>>();

    let without = format!("{}{}", &text[..start], &text[end..]);
    let checked = parser::parse(name, text, loader).and_then(check::check).or_else(|_| parser::parse(name, &without, loader).and_then(check::check)).ok();

    // Inside brackets, or right after a number: a unit.
    if head.rfind('[').is_some_and(|i| !head[i..].contains(']')) {
        return list(units::COMMON, "unit");
    }
    if head.is_empty() {
        let mut out: Vec<Choice> = STATEMENTS.iter().filter_map(|s| HELP.iter().find(|h| h.0 == *s)).map(|h| (h.0.to_string(), "keyword", h.2.to_string())).collect();
        match &checked {
            Some(c) => out.extend(c.prog.fields.iter().map(|f| (format!("{}'", f.name), "field", "the rule for how it changes".to_string()))),
            None => out.extend(scan(&without).into_iter().filter(|s| s.1 == "field").map(|s| (format!("{}'", s.0), "field", "the rule for how it changes".to_string()))),
        }
        return out;
    }
    if words.last() == Some(&"as") {
        return list(PALETTES, "palette");
    }
    if first == "model" {
        return MODELS.iter().map(|m| (m.0.to_string(), "word", m.2.to_string())).collect();
    }
    if first == "use" {
        return crate::STDLIB.iter().map(|l| (l.0.to_string(), "library", String::new())).collect();
    }
    if first == "fill" && words.len() == 1 {
        return checked.map_or(vec![], |c| c.prog.materials.iter().map(|m| (m.name.clone(), "material", String::new())).collect());
    }
    if first == "space" && words.len() == 1 {
        return list(&["grid", "cells"], "word");
    }
    if first == "solver" {
        return list(&["auto", "euler", "precise", "leapfrog", "tolerance", "step"], "word");
    }
    let mut out: Vec<Choice> = vec![];
    if matches!(first, "open" | "slip") || words.last() == Some(&"at") && first == "hold" {
        return list(&["left", "right", "top", "bottom", "front", "back"], "side");
    }
    match &checked {
        Some(c) => {
            let p = &c.prog;
            let ask = matches!(first, "why" | "when" | "how" | "expect" | "find" | "compare" | "budget");
            if !ask || first == "budget" || first == "find" {
                out.extend(p.fields.iter().map(|f| (f.name.clone(), "field", unit_note(&f.unit).trim().to_string())));
            }
            out.extend(p.params.iter().map(|q| (q.name.clone(), "param", q.unit.as_ref().map_or(num(q.value), |u| u.say(q.value)))));
            out.extend(p.watches.iter().map(|w| (w.name.clone(), "watch", statement(p, w.span))));
            if first == "compare" {
                out.extend(p.scenarios.iter().map(|s| (s.name.clone(), "scenario", String::new())));
            }
            if first == "find" {
                out.extend(p.materials.iter().map(|m| (m.name.clone(), "material", String::new())));
            }
            if !ask {
                out.extend(p.lets.iter().map(|l| (l.name.clone(), "let", statement(p, l.span))));
                out.extend(c.props.iter().map(|q| (q.name.clone(), "property", String::new())));
            }
        }
        None => out.extend(scan(&without)),
    }
    if matches!(first, "why" | "when" | "how" | "expect" | "find" | "compare") {
        out.extend(list(&["highest", "lowest", "average", "so", "minimize", "maximize", "at"], "word"));
        if first == "find" {
            out.extend(list(&["where", "on", "in"], "word"));
            out.extend(SHAPES.iter().map(|s| (s.0.to_string(), "shape", s.1.to_string())));
        }
        return out;
    }
    if matches!(first, "watch" | "tally") {
        out.extend(list(&["average", "total", "highest", "lowest"], "word"));
    }
    out.extend(FUNCTIONS.iter().map(|f| (f.0.to_string(), "function", f.3.to_string())));
    out.extend(SHAPES.iter().map(|s| (s.0.to_string(), "shape", s.1.to_string())));
    out.extend(list(&["in", "at", "when", "else", "and", "or", "not", "outside", "up", "x", "y", "t", "pi"], "word"));
    out
}

/// Declared names, found without understanding the program.
fn scan(text: &str) -> Vec<Choice> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty());
            let kind = match w.next()? {
                "field" | "flow" | "vector" => "field",
                "param" => "param",
                "let" => "let",
                "watch" | "tally" => "watch",
                _ => return None,
            };
            Some((w.next()?.to_string(), kind, String::new()))
        })
        .collect()
}

/// The program's parts in order, for an outline.
pub fn symbols(c: &Checked) -> Vec<Value> {
    let p = &c.prog;
    let mut out: Vec<(Span, &str, String)> = vec![];
    out.extend(p.fields.iter().map(|f| (f.span, "field", f.name.clone())));
    out.extend(p.params.iter().map(|f| (f.span, "param", f.name.clone())));
    out.extend(p.lets.iter().map(|f| (f.span, "let", f.name.clone())));
    out.extend(p.rules.iter().map(|f| (f.span, "rule", format!("{}{}", f.field, "'".repeat(f.order as usize)))));
    out.extend(p.watches.iter().map(|f| (f.span, "watch", f.name.clone())));
    out.extend(p.scenarios.iter().map(|f| (f.span, "scenario", f.name.clone())));
    out.extend(p.questions.iter().map(|f| (f.span, "question", f.text.clone())));
    out.retain(|o| o.0.file == 0);
    out.sort_by_key(|o| o.0.start);
    out.into_iter().map(|(s, k, n)| json!({"kind": k, "name": n, "at": at(p, s)})).collect()
}

/// A shape with its numbers filled in, for drawing its outline.
pub fn outline(c: &Checked, s: &Shape, p: &[f64]) -> Option<Value> {
    let v = |k: &str, e: &[Expr]| Some(json!({"k": k, "v": e.iter().map(|e| check::constant(e, &c.syms, &c.prog.lets, p)).collect::<Option<Vec<_>>>()?}));
    let two = |k: &str, a: &Shape, b: &Shape| Some(json!({"k": k, "a": outline(c, a, p)?, "b": outline(c, b, p)?}));
    match s {
        Shape::Circle(e) => v("circle", e),
        Shape::Rect(e) => v("rect", e),
        Shape::Line(e) => v("line", e),
        Shape::Cuboid(e) => v("box", e),
        Shape::Sphere(e) => v("sphere", e),
        Shape::Any(a, b) => two("any", a, b),
        Shape::Both(a, b) => two("both", a, b),
        Shape::Outside(a) => Some(json!({"k": "outside", "a": outline(c, a, p)?})),
    }
}

/// Every region that has a name or a role, for the world viewer.
pub fn regions(c: &Checked, p: &[f64]) -> Vec<Value> {
    let q = &c.prog;
    let mut out = vec![];
    let mut points = vec![];
    let mut put = |role: &str, name: &str, s: &Shape, span: Span| {
        if let Some(o) = outline(c, s, p) {
            out.push(json!({"role": role, "name": name, "shape": o, "at": at(q, span)}));
        }
    };
    for l in &q.lets {
        if let EK::Shape(s) = &l.e.k {
            put("let", &l.name, s, l.span);
        }
    }
    // A shape written straight into a rule goes by the name of what it is multiplied with.
    fn factors<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        match &e.k {
            EK::Bin(BinOp::Mul, a, b) => {
                factors(a, out);
                factors(b, out);
            }
            _ => out.push(e),
        }
    }
    for r in &q.rules {
        let mut terms = vec![];
        crate::lower::split_terms(&r.e, 1.0, &mut terms);
        for (_, t) in &terms {
            let mut f = vec![];
            factors(t, &mut f);
            for e in &f {
                if let EK::Shape(s) = &e.k {
                    let name = f.iter().find_map(|x| if let EK::Name(n, 0) = &x.k { q.params.iter().find(|p| &p.name == n) } else { None });
                    put("let", name.map_or("", |n| &n.name), s, e.span);
                }
            }
        }
    }
    for f in &q.fills {
        if let Some(s) = &f.within {
            put("fill", &f.material, s, f.span);
        }
    }
    for w in &q.walls {
        put("wall", "wall", w, Span::default());
    }
    for h in &q.holds {
        if let Place::In(s) = &h.place {
            put("hold", &h.field, s, h.span);
        }
    }
    for w in &q.watches {
        if let Some(s) = &w.within {
            put("watch", &w.name, s, w.span);
        } else if let Some(pt) = &w.point {
            let v: Option<Vec<f64>> = pt.iter().map(|e| check::constant(e, &c.syms, &q.lets, p)).collect();
            if let Some(v) = v {
                points.push(json!({"role": "watch", "name": w.name, "shape": {"k": "point", "v": v}, "at": at(q, w.span)}));
            }
        }
    }
    out.extend(points);
    out
}

/// Word lists for colouring source text.
pub fn words() -> Value {
    json!({
        "statements": STATEMENTS,
        "functions": FUNCTIONS.iter().map(|f| f.0).collect::<Vec<_>>(),
        "shapes": SHAPES.iter().map(|s| s.0).collect::<Vec<_>>(),
        "palettes": PALETTES,
        "words": WORDS.iter().map(|w| w.0).chain(["and", "or", "not", "when", "from", "to", "as", "on", "until", "steady", "within", "size", "grid", "cells", "wrap", "where", "fits", "sure", "on", "tolerance"]).collect::<Vec<_>>(),
    })
}
