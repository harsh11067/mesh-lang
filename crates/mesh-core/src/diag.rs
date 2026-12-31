//! Errors, written for someone seeing the language for the first time.

/// A byte range in one of the program's source files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub file: u16,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span { file: self.file, start: self.start.min(other.start), end: self.end.max(other.end) }
    }
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub msg: String,
    pub span: Option<Span>,
    pub hint: Option<String>,
}

pub type Res<T> = Result<T, Diag>;

impl Diag {
    pub fn new(msg: impl Into<String>, span: Span) -> Diag {
        Diag { msg: msg.into(), span: Some(span), hint: None }
    }
    pub fn plain(msg: impl Into<String>) -> Diag {
        Diag { msg: msg.into(), span: None, hint: None }
    }
    pub fn hint(mut self, h: impl Into<String>) -> Diag {
        self.hint = Some(h.into());
        self
    }
    pub fn maybe_hint(mut self, h: Option<String>) -> Diag {
        self.hint = h.or(self.hint);
        self
    }
}

pub fn err<T>(msg: impl Into<String>, span: Span) -> Res<T> {
    Err(Diag::new(msg, span))
}

/// One source file of a program: the main file, or something it `use`s.
#[derive(Clone, Debug)]
pub struct Source {
    pub name: String,
    pub text: String,
}

/// 1-based line and column (in characters) of a byte offset.
pub fn line_col(text: &str, at: u32) -> (usize, usize) {
    let at = (at as usize).min(text.len());
    let before = &text[..at];
    let line = before.matches('\n').count() + 1;
    let col = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    (line, col)
}

impl Diag {
    /// The message, the offending line, a caret under the problem, and a hint.
    pub fn render(&self, sources: &[Source]) -> String {
        let mut out = self.msg.clone();
        if let Some(sp) = self.span {
            if let Some(src) = sources.get(sp.file as usize) {
                let (line, col) = line_col(&src.text, sp.start);
                let text = src.text.lines().nth(line - 1).unwrap_or("");
                let len = src.text.get(sp.start as usize..sp.end as usize).unwrap_or("").lines().next().unwrap_or("").chars().count().max(1);
                let gutter = line.to_string();
                let pad = " ".repeat(gutter.len());
                out += &format!("\n\n  {pad}--> {}:{line}:{col}\n  {gutter} | {text}\n  {pad} | {}{}", src.name, " ".repeat(col - 1), "^".repeat(len));
            }
        }
        if let Some(h) = &self.hint {
            out += &format!("\n\n{h}");
        }
        out
    }
}

/// The nearest known name, for "did you mean".
pub fn closest<'a>(name: &str, options: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let limit = if name.chars().count() <= 3 { 1 } else { 2 };
    options.into_iter().map(|o| (distance(&name.to_lowercase(), &o.to_lowercase()), o)).filter(|(d, _)| *d <= limit).min_by_key(|(d, _)| *d).map(|(_, o)| o.to_string())
}

pub fn did_you_mean<'a>(name: &str, options: impl IntoIterator<Item = &'a str>) -> Option<String> {
    closest(name, options).map(|c| format!("Did you mean \"{c}\"?"))
}

fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut p: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut q = vec![i];
        for j in 1..=b.len() {
            q.push((p[j] + 1).min(q[j - 1] + 1).min(p[j - 1] + usize::from(a[i - 1] != b[j - 1])));
        }
        p = q;
    }
    p[b.len()]
}
