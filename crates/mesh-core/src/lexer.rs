//! Text to tokens. A line ends a statement unless the next one obviously carries on.

use crate::diag::{Diag, Res, Span};

#[derive(Clone, Debug, PartialEq)]
pub enum T {
    Num(f64),
    Name,
    Str,
    Op,
    Nl,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Tok {
    pub t: T,
    pub s: String,
    pub span: Span,
    /// Whether whitespace came before it. `5 m/s` is a speed; `5 m / s` divides by something called s.
    pub gap: bool,
}

/// Words that carry a statement on when they begin an indented line.
const CARRY_ON: &[&str] = &["in", "so", "on", "when", "else", "as", "and", "or", "minimize", "maximize", "from", "to", "at", "size", "within", "with"];

pub fn lex(src: &str, file: u16) -> Res<Vec<Tok>> {
    let mut out: Vec<Tok> = vec![];
    let mut depth = 0i32;
    let mut stmt_start: Option<String> = None;
    let mut base = 0usize;
    for text in src.split('\n') {
        let line = text.strip_suffix('\r').unwrap_or(text);
        let bytes = line.as_bytes();
        let trimmed = line.trim_start();
        let indented = trimmed.len() < line.len();
        let word: String = trimmed.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let op_start = trimmed.starts_with(['+', '-', '*', '/', '^', ')']);
        let nested = word == "find" && stmt_start.as_deref() == Some("compare");
        if (op_start || (indented && (CARRY_ON.contains(&word.as_str()) || nested))) && out.last().is_some_and(|t| t.t == T::Nl) {
            out.pop();
        }
        let mut i = 0;
        let mut gap = true;
        while i < line.len() {
            let rest = &line[i..];
            let c = rest.chars().next().unwrap();
            if c.is_whitespace() {
                i += c.len_utf8();
                gap = true;
                continue;
            }
            if c == '#' {
                break;
            }
            let digit = |k: usize| bytes.get(k).is_some_and(|b| b.is_ascii_digit());
            let (t, len) = if c.is_ascii_digit() || (c == '.' && digit(i + 1) && !out.last().is_some_and(|t| t.t == T::Name && !gap)) {
                let mut j = i;
                while digit(j) {
                    j += 1;
                }
                if bytes.get(j) == Some(&b'.') && (digit(j + 1) || !bytes.get(j + 1).is_some_and(|b| b.is_ascii_alphabetic())) {
                    j += 1;
                    while digit(j) {
                        j += 1;
                    }
                }
                if matches!(bytes.get(j), Some(b'e' | b'E')) && (digit(j + 1) || (matches!(bytes.get(j + 1), Some(b'+' | b'-')) && digit(j + 2))) {
                    j += 2;
                    while digit(j) {
                        j += 1;
                    }
                }
                (T::Num(line[i..j].parse().map_err(|_| Diag::new("I can't read this number.", Span { file, start: (base + i) as u32, end: (base + j) as u32 }))?), j - i)
            } else if c.is_alphabetic() || c == '_' {
                (T::Name, rest.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(rest.len()))
            } else if c == '"' {
                match rest[1..].find('"') {
                    Some(e) => (T::Str, e + 2),
                    None => return Err(Diag::new("This text never ends.", Span { file, start: (base + i) as u32, end: (base + line.len()) as u32 }).hint("Close it with another \".")),
                }
            } else {
                let two = ["+-", ">=", "<="].iter().find(|o| rest.starts_with(**o) && !(**o == "+-" && !gap));
                match two {
                    Some(o) => (T::Op, o.len()),
                    None if "'+-*/^()=,<>[]%:~.±≥≤".contains(c) => (T::Op, c.len_utf8()),
                    None => return Err(Diag::new(format!("I don't know the symbol \"{c}\"."), Span { file, start: (base + i) as u32, end: (base + i + c.len_utf8()) as u32 })),
                }
            };
            let raw = &rest[..len];
            let s = match raw {
                "±" => "+-",
                "≥" => ">=",
                "≤" => "<=",
                _ if t == T::Str => &raw[1..raw.len() - 1],
                _ => raw,
            }
            .to_string();
            if t == T::Op {
                depth += match s.as_str() {
                    "(" | "[" => 1,
                    ")" | "]" => -1,
                    _ => 0,
                };
            }
            if out.last().is_none_or(|t| t.t == T::Nl) {
                stmt_start = Some(s.clone());
            }
            out.push(Tok { t, s, span: Span { file, start: (base + i) as u32, end: (base + i + len) as u32 }, gap });
            i += len;
            gap = false;
        }
        let end = Span { file, start: (base + line.len()) as u32, end: (base + line.len()) as u32 };
        let last = out.last();
        let carries = depth > 0 || last.is_some_and(|t| t.t == T::Op && ["+", "-", "*", "/", "^", "=", ",", ":"].contains(&t.s.as_str()));
        if last.is_some_and(|t| t.t != T::Nl) && !carries {
            out.push(Tok { t: T::Nl, s: String::new(), span: end, gap: true });
        }
        base += text.len() + 1;
    }
    let end = src.len() as u32;
    out.push(Tok { t: T::Eof, s: String::new(), span: Span { file, start: end, end }, gap: true });
    Ok(out)
}
