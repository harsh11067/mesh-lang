//! Tokens to syntax tree: a hand-written recursive descent parser.

use crate::maths;
use crate::ast::*;
use crate::diag::{did_you_mean, err, Diag, Res, Source, Span};
use crate::lexer::{lex, Tok, T};
use crate::tidy;
use crate::units::{self, Dim, Unit};

pub const STATEMENTS: &[&str] = &[
    "world", "space", "field", "vector", "flow", "param", "let", "table", "material", "fill", "start", "wall", "hold", "open", "slip", "watch", "tally", "data", "scenario", "show", "model", "run", "solver", "unit", "use", "why", "find", "budget", "when", "how", "compare",
    "expect",
];
pub const PALETTES: &[&str] = &["thermal", "warmth", "fire", "leaf", "water", "wave", "rust", "town", "rose", "teal", "coat", "ink", "smoke", "viridis", "spectrum"];
/// What a world can be drawn as: the name, how many dimensions it takes, and what is drawn.
pub const MODELS: &[(&str, &[usize], &str)] = &[
    ("room", &[2, 3], "A room or a house, cut open, with walls, windows and furniture"),
    ("wall", &[1], "A wall cut through, from one face to the other, showing what it is built of"),
    ("roof", &[1], "A small building under a flat roof. The world runs down through the slab"),
    ("plate", &[2], "A plate that stands upright on a cold foot"),
    ("cup", &[2], "A cup, filled with the world"),
    ("lamp", &[2], "A tall glass vessel, standing"),
    ("tunnel", &[2], "A wind tunnel seen from the side, with a glass front"),
    ("sea", &[2], "Open water. Walls are land"),
    ("tank", &[2], "A shallow glass tank of water. Walls are blocks standing in it"),
    ("river", &[2], "Water between two banks. Walls are islands"),
    ("bench", &[2], "A laboratory table. Walls stand on it as plates, with a screen at the right"),
    ("town", &[2], "Streets of houses. Each has the colour of the place it stands on"),
    ("forest", &[2], "Trees on open ground, as tall as the first quantity shown"),
    ("ground", &[2], "A cut through the ground, with a garden and a house on top"),
    ("animal", &[2], "A cat that wears the world as its coat"),
];
const SHAPES: &[&str] = &["circle", "rect", "line", "box", "sphere"];

/// Where `use "..."` finds its files. The command line reads disks; the browser has only the built-in library.
pub type Loader<'a> = &'a dyn Fn(&str) -> Option<String>;

struct Parser<'a> {
    toks: Vec<Tok>,
    p: usize,
    src: String,
    prog: &'a mut Program,
    loader: Loader<'a>,
    asking: bool,
    used: &'a mut Vec<String>,
}

pub fn parse(name: &str, text: &str, loader: Loader) -> Result<Program, (Diag, Vec<Source>)> {
    let mut prog = Program {
        name: "World".into(),
        space: Space::Grid { n: vec![96, 96], wrap: [false; 3], size: None },
        fields: vec![],
        params: vec![],
        lets: vec![],
        tables: vec![],
        materials: vec![],
        fills: vec![],
        rules: vec![],
        starts: vec![],
        walls: vec![],
        holds: vec![],
        opens: vec![],
        slips: vec![],
        watches: vec![],
        data: vec![],
        scenarios: vec![],
        shows: vec![],
        model: None,
        run: RunSpec { duration: 10.0, unit: None, steady: false, solver: Solver::Auto, tolerance: 1e-3, dt: None },
        questions: vec![],
        custom_units: vec![],
        sources: vec![],
    };
    let mut used = vec![];
    match parse_into(&mut prog, name, text, loader, &mut used) {
        Ok(()) => Ok(prog),
        Err(e) => Err((e, prog.sources)),
    }
}

/// Parses extra questions against an existing program, for the REPL and the Studio.
pub fn parse_questions(base: &Program, text: &str) -> Result<Vec<Question>, (Diag, Vec<Source>)> {
    let mut prog = base.clone();
    prog.questions.clear();
    let mut used = vec![];
    match parse_into(&mut prog, "question", text, &|_| None, &mut used) {
        Ok(()) => Ok(prog.questions),
        Err(e) => Err((e, prog.sources)),
    }
}

fn parse_into(prog: &mut Program, name: &str, text: &str, loader: Loader, used: &mut Vec<String>) -> Res<()> {
    let file = prog.sources.len() as u16;
    prog.sources.push(Source { name: name.into(), text: text.into() });
    let toks = lex(text, file)?;
    Parser { toks, p: 0, src: text.into(), prog, loader, asking: false, used }.program()
}

fn describe(t: &Tok) -> String {
    match t.t {
        T::Nl => "the end of the line".into(),
        T::Eof => "the end of the program".into(),
        _ => format!("\"{}\"", t.s),
    }
}

impl Parser<'_> {
    fn peek(&self) -> &Tok {
        self.at(0)
    }
    fn at(&self, o: usize) -> &Tok {
        &self.toks[(self.p + o).min(self.toks.len() - 1)]
    }
    fn is(&self, s: &str) -> bool {
        self.is_at(0, s)
    }
    fn is_at(&self, o: usize, s: &str) -> bool {
        let t = self.at(o);
        t.s == s && matches!(t.t, T::Op | T::Name)
    }
    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        self.p += 1;
        t
    }
    fn try_eat(&mut self, s: &str) -> bool {
        let hit = self.is(s);
        if hit {
            self.p += 1;
        }
        hit
    }
    fn prev_span(&self) -> Span {
        self.toks[self.p.saturating_sub(1)].span
    }
    fn fail<R>(&self, msg: impl Into<String>) -> Res<R> {
        err(msg, self.peek().span)
    }
    fn eat(&mut self, s: &str, why: &str) -> Res<Span> {
        if self.is(s) {
            return Ok(self.next().span);
        }
        self.fail(format!("I expected \"{s}\" here{}{why}, but found {}.", if why.is_empty() { "" } else { " " }, describe(self.peek())))
    }
    /// The bracket that ends what `open` began. Line breaks don't count inside brackets, so a
    /// forgotten one is noticed far too late; the message goes back to where it was opened.
    fn close(&mut self, open: Span) -> Res<Span> {
        if !self.is(")") {
            let (a, b) = (self.prev_span().end as usize, self.peek().span.start as usize);
            let broke = self.prog.sources.get(open.file as usize).and_then(|s| s.text.get(a..b)).is_none_or(|g| g.contains('\n'));
            if broke || self.peek().t == T::Eof {
                return Err(Diag::new("This bracket is never closed.", open).hint("Add \")\" where it should end."));
            }
        }
        self.eat(")", "to close the brackets")
    }
    fn name(&mut self, what: &str) -> Res<Tok> {
        if self.peek().t == T::Name {
            return Ok(self.next());
        }
        self.fail(format!("I expected {what} here, but found {}.", describe(self.peek())))
    }

    // ---- numbers and units ------------------------------------------------

    fn known_unit(&self, n: &str) -> Option<(f64, f64, Dim)> {
        if self.prog.custom_units.iter().any(|u| u == n) {
            return Some((1.0, 0.0, Dim::base(n)));
        }
        units::lookup(n)
    }

    /// A unit such as `W/m^2/K`. `tight` stops at the first gap, for units written after a number.
    fn unit_expr(&mut self, tight: bool) -> Res<Unit> {
        let mut u = Unit::none();
        let mut sign = 1.0;
        let first = self.p;
        let mut parts = 0;
        loop {
            // "0.9 per min" and "5 W per m^2" say the same as 1/min and W/m^2.
            if self.per() {
                self.p += 1;
                sign = -1.0;
            }
            let t = self.peek().clone();
            if t.t == T::Num(1.0) && parts == 0 {
                self.p += 1;
            } else if t.t == T::Name {
                let Some((f, off, dim)) = self.known_unit(&t.s) else {
                    if t.s == "C" || t.s == "F" {
                        return Err(Diag::new(format!("I don't know the unit \"{}\".", t.s), t.span).hint(format!("For a temperature, write deg{0}, as in 20 deg{0}.", t.s)));
                    }
                    return Err(Diag::new(format!("I don't know the unit \"{}\".", t.s), t.span).maybe_hint(did_you_mean(&t.s, units::COMMON.iter().copied())).maybe_hint(if units::lookup(&t.s).is_none() && t.s.len() > 2 { did_you_mean(&t.s, units::COMMON.iter().copied()).or(Some(format!("If it is a unit of your own, declare it with \"unit {}\".", t.s))) } else { None }));
                };
                self.p += 1;
                let mut e = 1.0;
                if self.is("^") && (!tight || !self.peek().gap) {
                    self.p += 1;
                    e = self.signed("a power")?;
                }
                if off != 0.0 && (parts > 0 || e != 1.0 || sign < 0.0) {
                    return Err(Diag::new(format!("{} can't be part of a larger unit, because its zero is not a true zero.", t.s), t.span).hint("Use K for differences and rates: a degree Celsius is as big as a kelvin."));
                }
                u.factor *= maths::pow(f, sign * e);
                u.offset = off;
                u.dim = u.dim.mul(&dim.pow(e), sign);
            } else {
                return self.fail(format!("I expected a unit such as m, s or K here, but found {}.", describe(&t)));
            }
            parts += 1;
            let glued = |s: &Self| !tight || (!s.at(0).gap && !s.at(1).gap && s.at(1).t == T::Name && s.known_unit(&s.at(1).s).is_some());
            if self.is("/") && glued(self) {
                self.p += 1;
                sign = -1.0;
            } else if self.is("*") && glued(self) {
                self.p += 1;
                sign = 1.0;
            } else if !tight && sign > 0.0 && self.peek().t == T::Name && !self.per() {
                // Inside brackets a gap multiplies, as on paper: [K m^2].
            } else if !self.per() {
                break;
            }
        }
        if u.offset != 0.0 && parts > 1 {
            return err("degC and degF can't be part of a larger unit.", self.toks[first].span.to(self.prev_span())).map_err(|d: Diag| d.hint("Use K for differences and rates."));
        }
        let sp = self.toks[first].span.to(self.prev_span());
        u.label = self.src[sp.start as usize..sp.end as usize].replace(" per ", "/");
        if let Some(rest) = u.label.strip_prefix("per ") {
            u.label = format!("1/{}", rest.trim_start());
        }
        Ok(u)
    }

    fn bracket_unit(&mut self) -> Res<Option<Unit>> {
        if !self.try_eat("[") {
            return Ok(None);
        }
        let u = self.unit_expr(false)?;
        self.eat("]", "to close the unit")?;
        Ok(Some(u))
    }

    /// "per" is only a word about units when a unit follows it.
    fn per(&self) -> bool {
        self.is("per") && self.at(1).t == T::Name && self.known_unit(&self.at(1).s).is_some()
    }

    fn unit_after_number(&mut self) -> Res<Option<Unit>> {
        if self.per() {
            return self.unit_expr(true).map(Some);
        }
        let t = self.peek();
        if t.t != T::Name || self.known_unit(&t.s).is_none() || self.is_at(1, "(") || (self.is("in") || self.is("at")) {
            return Ok(None);
        }
        self.unit_expr(true).map(Some)
    }

    fn signed(&mut self, what: &str) -> Res<f64> {
        let neg = self.try_eat("-");
        match self.peek().t {
            T::Num(v) => {
                self.p += 1;
                Ok(if neg { -v } else { v })
            }
            _ => self.fail(format!("I expected {what} (a number) here, but found {}.", describe(self.peek()))),
        }
    }

    /// A plain number with an optional unit, in SI. A bare number takes `home` as its unit.
    fn quantity(&mut self, what: &str, home: Option<&Unit>) -> Res<f64> {
        let at = self.peek().span;
        let v = self.signed(what)?;
        match self.unit_after_number()? {
            Some(u) => {
                if let Some(h) = home {
                    if !h.dim.same(&u.dim) {
                        return Err(Diag::new(format!("{what} should be in {}, but this is in {}.", h.label, u.label), at.to(self.prev_span())));
                    }
                }
                Ok(u.si(v))
            }
            None => Ok(home.map_or(v, |h| h.si(v))),
        }
    }

    fn time(&mut self, what: &str) -> Res<(f64, Option<Unit>)> {
        let at = self.peek().span;
        let v = self.signed(what)?;
        let u = self.unit_after_number()?;
        if let Some(u) = &u {
            if !u.dim.same(&Dim::base("s")) {
                return err(format!("{what} should be a time, but this is in {}.", u.label), at.to(self.prev_span()));
            }
        }
        Ok((u.as_ref().map_or(v, |u| u.si(v)), u))
    }

    // ---- expressions ------------------------------------------------------

    fn expr(&mut self) -> Res<Expr> {
        let e = self.sum()?;
        if self.try_eat("when") {
            let c = self.cond()?;
            let other = if self.try_eat("else") { Some(Box::new(self.expr()?)) } else { None };
            let span = e.span.to(self.prev_span());
            return Ok(Expr { k: EK::When(Box::new(e), Box::new(c), other), span });
        }
        Ok(e)
    }

    fn sum(&mut self) -> Res<Expr> {
        let mut a = self.product()?;
        loop {
            let op = if self.is("+") {
                BinOp::Add
            } else if self.is("-") {
                BinOp::Sub
            } else {
                return Ok(a);
            };
            self.p += 1;
            let b = self.product()?;
            let span = a.span.to(b.span);
            a = Expr { k: EK::Bin(op, Box::new(a), Box::new(b)), span };
        }
    }

    fn product(&mut self) -> Res<Expr> {
        let mut a = self.unary()?;
        loop {
            let op = if self.is("*") {
                BinOp::Mul
            } else if self.is("/") {
                BinOp::Div
            } else {
                return Ok(a);
            };
            self.p += 1;
            let b = self.unary()?;
            let span = a.span.to(b.span);
            a = Expr { k: EK::Bin(op, Box::new(a), Box::new(b)), span };
        }
    }

    fn unary(&mut self) -> Res<Expr> {
        if self.is("-") {
            let t = self.next();
            let a = self.unary()?;
            let span = t.span.to(a.span);
            // -20 degC is twenty below zero, not minus 293 kelvin, so the sign belongs to the number.
            return Ok(Expr { k: if let EK::Num(v, u) = a.k { EK::Num(-v, u) } else { EK::Neg(Box::new(a)) }, span });
        }
        let a = self.postfix()?;
        if self.try_eat("^") {
            let b = self.unary()?;
            let span = a.span.to(b.span);
            return Ok(Expr { k: EK::Bin(BinOp::Pow, Box::new(a), Box::new(b)), span });
        }
        Ok(a)
    }

    fn postfix(&mut self) -> Res<Expr> {
        let mut a = self.atom()?;
        while self.is(".") {
            self.p += 1;
            let c = self.name("x, y or z")?;
            let d = match c.s.as_str() {
                "x" => 0,
                "y" => 1,
                "z" => 2,
                _ => return err(format!("I can take the .x, .y or .z part of something, not \".{}\".", c.s), c.span),
            };
            let span = a.span.to(c.span);
            a = Expr { k: EK::Dot(Box::new(a), d), span };
        }
        Ok(a)
    }

    fn atom(&mut self) -> Res<Expr> {
        let t = self.peek().clone();
        if let T::Num(v) = t.t {
            self.p += 1;
            let u = self.unit_after_number()?;
            return Ok(Expr { k: EK::Num(v, u), span: t.span.to(self.prev_span()) });
        }
        if self.try_eat("(") {
            let open = self.prev_span();
            let mut v = vec![self.expr()?];
            while self.try_eat(",") {
                v.push(self.expr()?);
            }
            let c = self.close(open)?;
            let span = t.span.to(c);
            return Ok(if v.len() == 1 { Expr { k: v.pop().unwrap().k, span } } else { Expr { k: EK::Vec(v), span } });
        }
        if t.t != T::Name {
            return self.fail(format!("I expected a value here, but found {}.", describe(&t)));
        }
        if SHAPES.contains(&t.s.as_str()) && self.is_at(1, "(") {
            let s = self.shape_one()?;
            return Ok(Expr { k: EK::Shape(Box::new(s)), span: t.span.to(self.prev_span()) });
        }
        self.p += 1;
        if self.asking && self.peek().t == T::Name && ["highest", "lowest", "average"].contains(&t.s.as_str()) {
            let w = self.name("the name of something you watch")?;
            let how = match t.s.as_str() {
                "highest" => How::Highest,
                "lowest" => How::Lowest,
                _ => How::Mean,
            };
            return Ok(Expr { k: EK::Reading(w.s, how), span: t.span.to(w.span) });
        }
        if self.asking && self.try_eat("at") {
            let (at, _) = self.time("The moment")?;
            return Ok(Expr { k: EK::Reading(t.s, How::At(at)), span: t.span.to(self.prev_span()) });
        }
        if self.is("(") {
            self.p += 1;
            let open = self.prev_span();
            let mut v = vec![];
            if !self.is(")") {
                v.push(self.expr()?);
                while self.try_eat(",") {
                    v.push(self.expr()?);
                }
            }
            let c = self.close(open)?;
            return Ok(Expr { k: EK::Call(t.s, v), span: t.span.to(c) });
        }
        let mut primes = 0;
        while self.is("'") && !self.peek().gap {
            self.p += 1;
            primes += 1;
        }
        Ok(Expr { k: EK::Name(t.s, primes), span: t.span.to(self.prev_span()) })
    }

    fn cond(&mut self) -> Res<Cond> {
        let mut a = self.cond_and()?;
        while self.try_eat("or") {
            a = Cond::Or(Box::new(a), Box::new(self.cond_and()?));
        }
        Ok(a)
    }
    fn cond_and(&mut self) -> Res<Cond> {
        let mut a = self.cond_not()?;
        while self.try_eat("and") {
            a = Cond::And(Box::new(a), Box::new(self.cond_not()?));
        }
        Ok(a)
    }
    fn cond_not(&mut self) -> Res<Cond> {
        if self.try_eat("not") {
            return Ok(Cond::Not(Box::new(self.cond_not()?)));
        }
        let a = self.sum()?;
        let gt = match self.peek().s.as_str() {
            ">" | ">=" => true,
            "<" | "<=" => false,
            _ => return self.fail(format!("I expected \">\" or \"<\" here, but found {}.", describe(self.peek()))),
        };
        self.p += 1;
        let b = self.sum()?;
        let soft = if self.try_eat("~") { Some(self.sum()?) } else { None };
        let span = a.span.to(self.prev_span());
        Ok(Cond::Cmp { gt, a, b, soft, span })
    }

    // ---- shapes -----------------------------------------------------------

    fn shape(&mut self) -> Res<Shape> {
        let mut a = self.shape_both()?;
        while self.try_eat("or") {
            a = Shape::Any(Box::new(a), Box::new(self.shape_both()?));
        }
        Ok(a)
    }
    fn shape_both(&mut self) -> Res<Shape> {
        let mut a = self.shape_one()?;
        while self.is("and") && (self.is_at(1, "outside") || SHAPES.contains(&self.at(1).s.as_str()) || self.named(&self.at(1).s).is_some()) {
            self.p += 1;
            a = Shape::Both(Box::new(a), Box::new(self.shape_one()?));
        }
        Ok(a)
    }
    /// The rest of the line as one shape, such as "circle(...) and outside glass", if it is one.
    fn whole_shape(&mut self) -> Option<Expr> {
        let (from, asking, start) = (self.p, self.asking, self.peek().span);
        match self.shape() {
            Ok(s) if matches!(self.peek().t, T::Nl | T::Eof) => Some(Expr { k: EK::Shape(Box::new(s)), span: start.to(self.prev_span()) }),
            _ => {
                (self.p, self.asking) = (from, asking);
                None
            }
        }
    }
    /// A shape that an earlier "let" gave a name to.
    fn named(&self, n: &str) -> Option<Shape> {
        self.prog.lets.iter().rev().find(|l| l.name == n && l.args.is_empty()).and_then(|l| if let EK::Shape(s) = &l.e.k { Some((**s).clone()) } else { None })
    }
    fn shape_one(&mut self) -> Res<Shape> {
        if self.try_eat("outside") {
            return Ok(Shape::Outside(Box::new(self.shape_one()?)));
        }
        if self.try_eat("(") {
            let open = self.prev_span();
            let s = self.shape()?;
            self.close(open)?;
            return Ok(s);
        }
        let n = self.name("a shape (circle, rect, line, box or sphere)")?;
        if let Some(s) = self.named(&n.s) {
            return Ok(s);
        }
        let forms: &[(&str, usize, &str)] = &[("circle", 3, "circle(x, y, radius)"), ("rect", 4, "rect(x0, y0, x1, y1)"), ("line", 5, "line(x0, y0, x1, y1, width)"), ("box", 6, "box(x0, y0, z0, x1, y1, z1)"), ("sphere", 4, "sphere(x, y, z, radius)")];
        let Some(form) = forms.iter().find(|f| f.0 == n.s) else {
            return Err(Diag::new(format!("I don't know the shape \"{}\".", n.s), n.span).hint(format!("Shapes are {}. A shape can also be named first: let {} = circle(0.5, 0.5, 0.1).", forms.iter().map(|f| f.2).collect::<Vec<_>>().join(", "), n.s)));
        };
        self.eat("(", "after the shape's name")?;
        let was = std::mem::replace(&mut self.asking, false);
        let mut v = vec![self.expr()?];
        while self.try_eat(",") {
            v.push(self.expr()?);
        }
        self.asking = was;
        let c = self.eat(")", "to close the shape")?;
        // In one dimension there is only x to give.
        if matches!(&self.prog.space, Space::Grid { n, .. } if n.len() == 1) {
            let zero = || Expr { k: EK::Num(0.0, None), span: n.span };
            if form.0 == "rect" && v.len() == 2 {
                v.insert(1, zero());
                v.push(zero());
            } else if form.0 == "circle" && v.len() == 2 {
                v.insert(1, zero());
            }
        }
        if v.len() != form.1 {
            return err(format!("{} needs {} numbers: {}.", n.s, form.1, form.2), n.span.to(c));
        }
        Ok(match form.0 {
            "circle" => Shape::Circle(v),
            "rect" => Shape::Rect(v),
            "line" => Shape::Line(v),
            "box" => Shape::Cuboid(v),
            _ => Shape::Sphere(v),
        })
    }

    fn side(&mut self) -> Res<Side> {
        let n = self.name("a side: left, right, bottom, top, front or back")?;
        let three = matches!(&self.prog.space, Space::Grid { n, .. } if n.len() == 3);
        Ok(match n.s.as_str() {
            "left" => Side { dim: 0, hi: false },
            "right" => Side { dim: 0, hi: true },
            "bottom" => Side { dim: if three { 2 } else { 1 }, hi: false },
            "top" => Side { dim: if three { 2 } else { 1 }, hi: true },
            "front" if three => Side { dim: 1, hi: false },
            "back" if three => Side { dim: 1, hi: true },
            _ => return Err(Diag::new(format!("\"{}\" is not a side of this world.", n.s), n.span).hint(if three { "Sides are left, right, front, back, bottom and top." } else { "Sides are left, right, bottom and top. (front and back exist in 3D.)" })),
        })
    }

    // ---- goals and questions ----------------------------------------------

    fn goals(&mut self) -> Res<Vec<Goal>> {
        let mut out = vec![];
        loop {
            self.goal(&mut out)?;
            if !self.try_eat("and") {
                return Ok(out);
            }
        }
    }

    fn goal(&mut self, out: &mut Vec<Goal>) -> Res<()> {
        let a = self.sum()?;
        if self.try_eat("fits") {
            self.try_eat("data");
            let EK::Name(w, 0) = &a.k else { return err("Only something you watch can fit data.", a.span) };
            out.push(Goal::Fits { watch: w.clone(), span: a.span });
            return Ok(());
        }
        let op = self.peek().s.clone();
        if ![">", "<", ">=", "<=", "="].contains(&op.as_str()) {
            return self.fail("A goal needs >, < or =, or \"fits data\".");
        }
        self.p += 1;
        let b = self.sum()?;
        let cmp = |ge: bool, a: &Expr, b: Expr, span: Span, text: String| Goal::Cmp { a: a.clone(), ge, b, span, text };
        if op == "=" {
            if !self.is("+-") {
                return self.fail("Exact equality can't be reached by a simulation. Say how close is close enough, as in \"desk = 19 +- 0.5\".");
            }
            self.p += 1;
            let w = self.sum()?;
            let span = a.span.to(self.prev_span());
            let text = tidy(&self.src[span.start as usize..span.end as usize]);
            let side = |op: BinOp| Expr { k: EK::Bin(op, Box::new(b.clone()), Box::new(w.clone())), span: b.span };
            out.push(cmp(true, &a, side(BinOp::Sub), span, text.clone()));
            out.push(cmp(false, &a, side(BinOp::Add), span, text));
            return Ok(());
        }
        let span = a.span.to(self.prev_span());
        let text = tidy(&self.src[span.start as usize..span.end as usize]);
        out.push(cmp(op.starts_with('>'), &a, b, span, text));
        Ok(())
    }

    fn objective(&mut self) -> Res<Option<Objective>> {
        let max = if self.try_eat("minimize") {
            false
        } else if self.try_eat("maximize") {
            true
        } else {
            return Ok(None);
        };
        let e = self.sum()?;
        let text = tidy(&self.src[e.span.start as usize..e.span.end as usize]);
        Ok(Some(if max { Objective::Maximize(e, text) } else { Objective::Minimize(e, text) }))
    }

    fn question(&mut self) -> Res<Question> {
        let t = self.next();
        self.asking = true;
        let q = self.question_body(&t);
        self.asking = false;
        let ask = q?;
        let span = t.span.to(self.prev_span());
        Ok(Question { ask, span, text: tidy(&self.src[span.start as usize..span.end as usize]) })
    }

    fn one_goal(&mut self, what: &str) -> Res<Goal> {
        let at = self.peek().span;
        let mut g = self.goals()?;
        match (g.len(), g.pop()) {
            (1, Some(g @ Goal::Cmp { .. })) => Ok(g),
            _ => err(format!("{what} takes one comparison, such as desk > 19."), at),
        }
    }

    fn question_body(&mut self, t: &Tok) -> Res<Ask> {
        Ok(match t.s.as_str() {
            "why" if self.try_eat("not") => Ask::WhyNot { goal: self.one_goal("why not")? },
            "why" => Ask::Why { q: self.sum()? },
            "budget" => {
                let n = self.name("the name of a field")?;
                Ask::Budget { field: n.s, span: n.span }
            }
            "when" => Ask::When { goal: self.one_goal("when")? },
            "how" => {
                self.eat("sure", "(as in \"how sure desk\")")?;
                Ask::HowSure { q: self.sum()? }
            }
            "expect" => Ask::Expect { goals: self.goals()? },
            "find" if self.try_eat("where") => {
                let f = self.name("a field name")?;
                self.eat("=", "and the value to set there")?;
                self.asking = false;
                let value = self.expr()?;
                let within = if self.try_eat("in") { Some(self.shape()?) } else { None };
                self.asking = true;
                self.eat("on", "and how much of the world to use, such as \"on 4%\"")?;
                let pct = self.signed("a percentage")?;
                if !self.try_eat("%") {
                    self.eat("percent", "after the number")?;
                }
                let objective = self.objective()?;
                let goals = if self.try_eat("so") { self.goals()? } else { vec![] };
                if objective.is_none() && goals.is_empty() {
                    return self.fail("What should this achieve? Add a goal, such as \"so village > 0.8\", or \"maximize village\".");
                }
                Ask::FindWhere { field: f.s, value, within, budget: pct / 100.0, objective, goals, span: f.span }
            }
            "find" => {
                let mut params = vec![];
                loop {
                    let n = self.name("a parameter name")?;
                    params.push((n.s, n.span));
                    if !self.try_eat(",") {
                        break;
                    }
                }
                let mut objective = self.objective()?;
                let goals = if self.try_eat("so") { self.goals()? } else { vec![] };
                if objective.is_none() {
                    objective = self.objective()?;
                }
                if objective.is_none() && goals.is_empty() {
                    return self.fail("What should this achieve? Add a goal, such as \"so desk > 19\", or \"minimize heater\".");
                }
                Ask::Find { params, objective, goals }
            }
            "compare" => {
                let n = self.name("a parameter or scenario")?;
                let is_param = self.is("=") || self.is("from");
                if is_param {
                    let home = self.prog.params.iter().find(|p| p.name == n.s).and_then(|p| p.unit.clone());
                    let sweep = if self.try_eat("=") {
                        let mut v = vec![self.quantity("A value to try", home.as_ref())?];
                        while self.try_eat(",") {
                            v.push(self.quantity("A value to try", home.as_ref())?);
                        }
                        Sweep::Values(v)
                    } else {
                        self.p += 1;
                        let a = self.quantity("The first value", home.as_ref())?;
                        self.eat("to", "")?;
                        let b = self.quantity("The last value", home.as_ref())?;
                        let mut k = 9;
                        if self.try_eat("in") {
                            k = self.signed("how many values")?.max(2.0) as usize;
                            self.try_eat("steps");
                        }
                        Sweep::Range(a, b, k)
                    };
                    self.try_eat(":");
                    let then = if self.is("find") { Some(Box::new(self.nested()?)) } else { None };
                    Ask::CompareParam { param: n.s, span: n.span, sweep, then }
                } else {
                    let mut names = vec![(n.s, n.span)];
                    while self.try_eat(",") {
                        let n = self.name("a scenario")?;
                        names.push((n.s, n.span));
                    }
                    self.try_eat(":");
                    let then = if self.is("find") { Some(Box::new(self.nested()?)) } else { None };
                    Ask::CompareScenarios { names, then }
                }
            }
            _ => unreachable!(),
        })
    }

    fn nested(&mut self) -> Res<Question> {
        let q = self.question();
        self.asking = true;
        q
    }

    // ---- statements -------------------------------------------------------

    fn program(&mut self) -> Res<()> {
        loop {
            match self.peek().t {
                T::Eof => return Ok(()),
                T::Nl => {
                    self.p += 1;
                    continue;
                }
                _ => {}
            }
            let t = self.peek().clone();
            if t.t != T::Name {
                return self.fail(format!("A line can't start with {}.", describe(&t)));
            }
            if self.is_at(1, "'") {
                self.p += 1;
                let mut order = 0;
                while self.try_eat("'") {
                    order += 1;
                }
                if order > 2 {
                    return err(format!("I can only handle {0}' and {0}''.", t.s), t.span);
                }
                self.eat("=", "and how it changes")?;
                let e = self.expr()?;
                self.prog.rules.push(Rule { field: t.s, order, e, span: t.span });
            } else {
                self.statement(&t)?;
            }
            if !matches!(self.peek().t, T::Nl | T::Eof) {
                return self.fail(format!("I didn't expect {} here.", describe(self.peek())));
            }
        }
    }

    fn statement(&mut self, t: &Tok) -> Res<()> {
        let start = self.p;
        if ["why", "find", "budget", "when", "how", "compare", "expect"].contains(&t.s.as_str()) && !self.is_at(1, "=") {
            let q = self.question()?;
            self.prog.questions.push(q);
            return Ok(());
        }
        self.p += 1;
        let text = |s: &Self| {
            let sp = s.toks[start].span.to(s.prev_span());
            (sp, tidy(&s.src[sp.start as usize..sp.end as usize]))
        };
        match t.s.as_str() {
            "world" => self.prog.name = self.name("a name for the world")?.s,
            "use" => {
                let n = self.next();
                if n.t != T::Str && n.t != T::Name {
                    return err("I expected the name of a file or library, such as use materials or use \"mine.mesh\".", n.span);
                }
                if !self.used.contains(&n.s) {
                    self.used.push(n.s.clone());
                    let text = crate::stdlib(&n.s).map(str::to_string).or_else(|| (self.loader)(&n.s));
                    let Some(text) = text else { return Err(Diag::new(format!("I can't find \"{}\".", n.s), n.span).hint(format!("Built-in libraries are {}. Anything else is read relative to this file.", crate::STDLIB.iter().map(|l| l.0).collect::<Vec<_>>().join(", ")))) };
                    let (prog, loader, used) = (&mut *self.prog, self.loader, &mut *self.used);
                    parse_into(prog, &n.s, &text, loader, used)?;
                }
            }
            "unit" => loop {
                let n = self.name("a name for the unit")?;
                self.prog.custom_units.push(n.s);
                if !self.try_eat(",") {
                    break;
                }
            },
            "space" => self.space(t)?,
            "field" | "vector" | "flow" => {
                let kind = match t.s.as_str() {
                    "field" => FieldKind::Scalar,
                    "vector" => FieldKind::Vector,
                    _ => FieldKind::Flow,
                };
                let n = self.name(&format!("a name for the {}", t.s))?;
                let unit = self.bracket_unit()?;
                let init = if self.try_eat("=") { Some(self.expr()?) } else { None };
                self.prog.fields.push(Field { name: n.s, kind, unit, init, span: n.span });
            }
            "param" => self.param()?,
            "let" => {
                let n = self.name("a name")?;
                let mut args = vec![];
                if self.try_eat("(") {
                    loop {
                        args.push(self.name("a name for the input")?.s);
                        if !self.try_eat(",") {
                            break;
                        }
                    }
                    self.eat(")", "to close the brackets")?;
                }
                self.eat("=", "and what it stands for")?;
                let e = match self.whole_shape() {
                    Some(e) => e,
                    None => self.expr()?,
                };
                self.prog.lets.push(Let { name: n.s, args, e, span: n.span });
            }
            "table" => {
                let n = self.name("a name for the table")?;
                self.eat("=", "and its values")?;
                let mut points = vec![];
                loop {
                    let a = self.sum()?;
                    self.eat(":", "between an input and its value")?;
                    points.push((a, self.sum()?));
                    if !self.try_eat(",") {
                        break;
                    }
                }
                if points.len() < 2 {
                    return err("A table needs at least two entries.", n.span);
                }
                self.prog.tables.push(Table { name: n.s, points, span: n.span });
            }
            "material" => {
                let n = self.name("a name for the material")?;
                self.eat(":", "and its properties, such as k = 0.6 W/m/K")?;
                let mut props = vec![];
                loop {
                    let p = self.name("a property name")?;
                    self.eat("=", "and its value")?;
                    let e = self.expr()?;
                    props.push((p.s, e, p.span));
                    if !self.try_eat(",") {
                        break;
                    }
                }
                self.prog.materials.push(Material { name: n.s, props, span: n.span });
            }
            "fill" => {
                let n = self.name("the name of a material")?;
                let within = if self.try_eat("in") { Some(self.shape()?) } else { None };
                self.prog.fills.push(Fill { material: n.s, within, span: n.span });
            }
            "start" => {
                let n = self.name("a field name")?;
                self.eat("=", "and its starting value")?;
                let e = self.expr()?;
                let within = if self.try_eat("in") { Some(self.shape()?) } else { None };
                let (span, text) = text(self);
                self.prog.starts.push(Start { field: n.s, e, within, span, text });
            }
            "wall" => {
                self.try_eat("in");
                let s = self.shape()?;
                self.prog.walls.push(s);
            }
            "hold" => {
                let n = self.name("a field name")?;
                self.eat("=", "and the value to hold it at")?;
                let e = self.expr()?;
                let place = if self.try_eat("in") {
                    Place::In(self.shape()?)
                } else {
                    self.eat("at", "or \"in\", and where")?;
                    let mut v = vec![self.side()?];
                    while self.try_eat(",") {
                        v.push(self.side()?);
                    }
                    Place::Sides(v)
                };
                let (span, text) = text(self);
                self.prog.holds.push(Hold { field: n.s, e, place, span, text });
            }
            "open" | "slip" => loop {
                let at = self.peek().span;
                let s = self.side()?;
                if t.s == "open" { &mut self.prog.opens } else { &mut self.prog.slips }.push((s, at));
                if !self.try_eat(",") {
                    break;
                }
            },
            "watch" | "tally" => self.watch(t)?,
            "data" => self.data()?,
            "scenario" => {
                let n = self.name("a name for the scenario")?;
                self.eat(":", "and what is different, such as outside = -5")?;
                let mut sets = vec![];
                loop {
                    let p = self.name("a parameter name")?;
                    self.eat("=", "and its value")?;
                    let home = self.prog.params.iter().find(|q| q.name == p.s).and_then(|q| q.unit.clone());
                    let v = self.quantity("The value", home.as_ref())?;
                    sets.push((p.s, v, p.span));
                    if !self.try_eat(",") {
                        break;
                    }
                }
                self.prog.scenarios.push(Scenario { name: n.s, sets, span: n.span });
            }
            "show" => loop {
                let e = self.sum()?;
                let mut palette = String::new();
                if self.try_eat("as") {
                    let n = self.name("a palette")?;
                    if !PALETTES.contains(&n.s.as_str()) {
                        return Err(Diag::new(format!("I don't have a palette called \"{}\".", n.s), n.span).hint(format!("Palettes are {}.", PALETTES.join(", "))));
                    }
                    palette = n.s;
                }
                let text = tidy(&self.src[e.span.start as usize..e.span.end as usize]);
                self.prog.shows.push(Show { e, palette, text });
                if !self.try_eat(",") {
                    break;
                }
            },
            "model" => {
                let n = self.name("what the world is a model of, such as room")?;
                if !MODELS.iter().any(|m| m.0 == n.s) {
                    return Err(Diag::new(format!("I can't draw a \"{}\".", n.s), n.span).hint(format!("A model can be {}.", MODELS.iter().map(|m| m.0).collect::<Vec<_>>().join(", "))));
                }
                self.prog.model = Some((n.s, n.span));
            }
            "run" => {
                let r = &mut self.prog.run;
                r.steady = false;
                if self.try_eat("until") {
                    self.eat("steady", "")?;
                    self.prog.run.steady = true;
                    self.prog.run.duration = 1e5;
                    if self.try_eat("within") {
                        let (d, u) = self.time("The longest time to wait")?;
                        self.prog.run.duration = d;
                        self.prog.run.unit = u;
                    }
                } else {
                    let at = self.peek().span;
                    let (d, u) = self.time("The run time")?;
                    if d <= 0.0 {
                        return err("The run time must be more than 0.", at);
                    }
                    self.prog.run.duration = d;
                    self.prog.run.unit = u;
                }
            }
            "solver" => {
                let n = self.name("auto, euler, precise or leapfrog")?;
                self.prog.run.solver = match n.s.as_str() {
                    "auto" => Solver::Auto,
                    "euler" => Solver::Euler,
                    "precise" => Solver::Precise,
                    "leapfrog" => Solver::Leapfrog,
                    _ => return Err(Diag::new(format!("I don't have a solver called \"{}\".", n.s), n.span).hint("Solvers are auto, euler, precise and leapfrog.")),
                };
                if self.try_eat("tolerance") {
                    self.prog.run.tolerance = self.signed("a tolerance")?.clamp(1e-10, 0.1);
                }
                if self.try_eat("step") {
                    self.prog.run.dt = Some(self.time("The time step")?.0);
                }
            }
            _ => {
                if self.is("=") {
                    return Err(Diag::new(format!("I don't know what to do with \"{} = ...\".", t.s), t.span).hint(format!("To define a shorthand, write \"let {0} = ...\". To say how it changes over time, write \"{0}' = ...\".", t.s)));
                }
                return Err(Diag::new(format!("I don't understand \"{}\".", t.s), t.span).maybe_hint(did_you_mean(&t.s, STATEMENTS.iter().copied()).or_else(|| Some(format!("Lines start with one of: {}; or a rule such as heat' = ...", STATEMENTS.join(", "))))));
            }
        }
        Ok(())
    }

    fn space(&mut self, t: &Tok) -> Res<()> {
        let k = self.name("\"grid\" or \"cells\"")?;
        let metre = Dim::base("m");
        let length = |s: &mut Self| -> Res<(f64, bool)> {
            let at = s.peek().span;
            let v = s.signed("a size")?;
            let u = s.unit_after_number()?;
            if let Some(u) = &u {
                if !u.dim.same(&metre) {
                    return err("The size of a world is a length, such as 4 m.", at.to(s.prev_span()));
                }
            }
            if v <= 0.0 {
                return err("A size must be more than 0.", at);
            }
            Ok((u.as_ref().map_or(v, |u| u.si(v)), u.is_some()))
        };
        if k.s == "cells" {
            let n = self.signed("how many cells")?;
            if !(16.0..=60000.0).contains(&n) {
                return err("Use between 16 and 60,000 cells.", t.span.to(self.prev_span()));
            }
            let size = if self.try_eat("size") { Some(length(self)?) } else { None };
            self.prog.space = Space::Cells { n: n as usize, size };
            return Ok(());
        }
        if k.s != "grid" {
            return Err(Diag::new(format!("I don't know the space \"{}\".", k.s), k.span).hint("Try \"space grid 96 x 96\", \"space grid 40 x 30 x 24\" or \"space cells 6000\"."));
        }
        let mut n = vec![];
        loop {
            let at = self.peek().span;
            let v = self.signed("a number of cells")?;
            if v < 4.0 || v.fract() != 0.0 {
                return err("A grid needs a whole number of cells, at least 4 along each side.", at);
            }
            n.push(v as usize);
            if !self.try_eat("x") {
                break;
            }
            if n.len() == 3 {
                return self.fail("Space has at most three dimensions here.");
            }
        }
        if n.iter().product::<usize>() > 8_000_000 {
            return err("That is more than 8 million cells, which is too many for this version.", t.span.to(self.prev_span()));
        }
        let mut wrap = [false; 3];
        let mut size = None;
        loop {
            if self.try_eat("wrap") {
                let mut any = false;
                while self.is("x") || self.is("y") || self.is("z") {
                    let d = self.next();
                    let i = (d.s.as_bytes()[0] - b'x') as usize;
                    if i >= n.len() {
                        return err(format!("This world has no {} direction.", d.s), d.span);
                    }
                    wrap[i] = true;
                    any = true;
                    self.try_eat(",");
                }
                if !any {
                    wrap = [true; 3];
                }
            } else if self.try_eat("size") {
                let mut v = vec![length(self)?];
                while self.try_eat("x") {
                    v.push(length(self)?);
                }
                if v.len() != 1 && v.len() != n.len() {
                    return err(format!("This grid has {} sides, but {} sizes were given.", n.len(), v.len()), t.span.to(self.prev_span()));
                }
                let h = v[0].0 / n[0] as f64;
                for (i, s) in v.iter().enumerate() {
                    if (s.0 / n[i] as f64 / h - 1.0).abs() > 0.02 {
                        let want: Vec<String> = v.iter().map(|s| format!("{}", (s.0 / h).round().max(4.0))).collect();
                        return Err(Diag::new("The cells would not be square with this size.", t.span.to(self.prev_span())).hint(format!("Try \"space grid {}\" for this size.", want.join(" x "))));
                    }
                }
                size = Some(v);
            } else {
                break;
            }
        }
        self.prog.space = Space::Grid { n, wrap, size };
        Ok(())
    }

    fn param(&mut self) -> Res<()> {
        let n = self.name("a name for the parameter")?;
        let mut unit = self.bracket_unit()?;
        self.eat("=", "and its value")?;
        let at = self.peek().span;
        let raw = self.signed("its value")?;
        if let Some(u) = self.unit_after_number()? {
            match &unit {
                Some(d) if !d.dim.same(&u.dim) => return err(format!("{} is declared in {}, but this value is in {}.", n.s, d.label, u.label), at.to(self.prev_span())),
                Some(d) => {
                    let (v, d) = (u.si(raw), d.clone());
                    return self.param_rest(n, Some(d), v);
                }
                None => unit = Some(u),
            }
        }
        let v = unit.as_ref().map_or(raw, |u| u.si(raw));
        self.param_rest(n, unit, v)
    }

    fn param_rest(&mut self, n: Tok, unit: Option<Unit>, v: f64) -> Res<()> {
        let sigma = if self.try_eat("+-") {
            let s = self.signed("how uncertain it is")?;
            let f = self.unit_after_number()?.or(unit.clone()).map_or(1.0, |u| u.factor);
            Some((s * f).abs())
        } else {
            None
        };
        let shown = unit.as_ref().map_or(v, |u| u.show(v));
        let home = |x: f64| unit.as_ref().map_or(x, |u| u.si(x));
        let (mut lo, mut hi) = if shown > 0.0 {
            (home(0.0), home(shown * 3.0))
        } else if shown < 0.0 {
            (home(shown * 3.0), home(0.0))
        } else {
            (home(0.0), home(1.0))
        };
        if self.try_eat("from") {
            lo = self.quantity("The lowest value", unit.as_ref())?;
            self.eat("to", "and the highest value")?;
            hi = self.quantity("The highest value", unit.as_ref())?;
            if lo >= hi {
                return err(format!("The range of {} is empty.", n.s), n.span.to(self.prev_span()));
            }
            if v < lo - 1e-12 * lo.abs() || v > hi + 1e-12 * hi.abs() {
                return err(format!("{} = {} is outside its own range.", n.s, shown), n.span.to(self.prev_span()));
            }
        }
        self.prog.params.push(Param { name: n.s, unit, value: v, lo, hi, sigma, span: n.span });
        Ok(())
    }

    fn watch(&mut self, t: &Tok) -> Res<()> {
        let n = self.name("a name for what you watch")?;
        let unit = self.bracket_unit()?;
        self.eat("=", "and what to measure")?;
        let agg = match self.peek().s.as_str() {
            "average" => Some(Agg::Average),
            "total" => Some(Agg::Total),
            "highest" => Some(Agg::Highest),
            "lowest" => Some(Agg::Lowest),
            _ => None,
        };
        if agg.is_some() {
            self.p += 1;
        }
        let e = self.expr()?;
        let within = if self.try_eat("in") { Some(self.shape()?) } else { None };
        let mut point = None;
        if within.is_none() && self.try_eat("at") {
            self.eat("(", "and a position, such as at (0.5, 0.2)")?;
            let mut v = vec![self.expr()?];
            while self.try_eat(",") {
                v.push(self.expr()?);
            }
            self.eat(")", "to close the position")?;
            point = Some(v);
        }
        if agg.is_none() && point.is_none() {
            return Err(Diag::new("How should this be measured?", n.span.to(self.prev_span())).hint("Say average, total, highest or lowest, as in \"average warm in circle(0.5, 0.5, 0.1)\", or give a point: \"warm at (0.5, 0.5)\"."));
        }
        self.prog.watches.push(Watch { name: n.s, unit, agg: agg.unwrap_or(Agg::Average), e, within, point, tally: t.s == "tally", span: n.span });
        Ok(())
    }

    fn data(&mut self) -> Res<()> {
        let n = self.name("the name of something you watch")?;
        let unit = self.prog.watches.iter().find(|w| w.name == n.s).and_then(|w| w.unit.clone());
        let mut points = vec![];
        if self.try_eat("from") {
            let f = self.next();
            let Some(text) = (self.loader)(&f.s) else { return err(format!("I can't read the data file \"{}\".", f.s), f.span) };
            for (i, line) in text.lines().enumerate() {
                let c: Vec<_> = line.split([',', ';', '\t']).map(|c| c.trim().parse::<f64>()).collect();
                match c.as_slice() {
                    [Ok(t), Ok(v), ..] => points.push((*t, unit.as_ref().map_or(*v, |u| u.si(*v)))),
                    _ if i == 0 || line.trim().is_empty() => {}
                    _ => return err(format!("Line {} of \"{}\" is not a time and a value.", i + 1, f.s), f.span),
                }
            }
        } else {
            self.eat("=", "and its measurements")?;
            loop {
                let (a, _) = self.time("A measurement time")?;
                self.eat(":", "between a time and its value")?;
                points.push((a, self.quantity("A measurement", unit.as_ref())?));
                if !self.try_eat(",") {
                    break;
                }
            }
        }
        if points.is_empty() {
            return err("This data has no measurements in it.", n.span);
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.prog.data.push(Data { watch: n.s, points, span: n.span });
        Ok(())
    }
}
