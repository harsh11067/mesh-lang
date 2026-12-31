//! Units of measure. Everything is held in SI inside the engine; the unit a person wrote
//! is remembered so answers can be given back in it.

use std::collections::BTreeMap;
use std::fmt;

/// A physical dimension as powers of base units: m/s^2 is {m: 1, s: -2}.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dim(pub BTreeMap<String, f64>);

impl Dim {
    pub fn one() -> Dim {
        Dim::default()
    }
    pub fn base(name: &str) -> Dim {
        Dim(BTreeMap::from([(name.to_string(), 1.0)]))
    }
    pub fn of(parts: &[(&str, f64)]) -> Dim {
        Dim(parts.iter().map(|(n, p)| (n.to_string(), *p)).collect())
    }
    pub fn mul(&self, o: &Dim, sign: f64) -> Dim {
        let mut r = self.0.clone();
        for (k, v) in &o.0 {
            *r.entry(k.clone()).or_insert(0.0) += sign * v;
        }
        r.retain(|_, v| v.abs() > 1e-9);
        Dim(r)
    }
    pub fn pow(&self, p: f64) -> Dim {
        let mut r: BTreeMap<_, _> = self.0.iter().map(|(k, v)| (k.clone(), v * p)).collect();
        r.retain(|_, v| v.abs() > 1e-9);
        Dim(r)
    }
    pub fn is_one(&self) -> bool {
        self.0.is_empty()
    }
    pub fn same(&self, o: &Dim) -> bool {
        self.0.len() == o.0.len() && self.0.iter().all(|(k, v)| (v - o.0.get(k).unwrap_or(&f64::NAN)).abs() < 1e-9)
    }
}

impl fmt::Display for Dim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_one() {
            return write!(f, "a plain number");
        }
        for (name, d) in [("N", newton()), ("Pa", pascal()), ("J", joule()), ("W", watt()), ("W/m^3", watt().mul(&Dim::of(&[("m", 3.0)]), -1.0)), ("W/m/K", watt().mul(&Dim::of(&[("m", 1.0), ("K", 1.0)]), -1.0)), ("J/kg/K", Dim::of(&[("m", 2.0), ("s", -2.0), ("K", -1.0)]))] {
            if d.same(self) {
                return write!(f, "{name}");
            }
        }
        let show = |k: &str, p: f64| if (p - 1.0).abs() < 1e-9 { k.to_string() } else { format!("{k}^{p}") };
        let up: Vec<_> = self.0.iter().filter(|(_, p)| **p > 0.0).map(|(k, p)| show(k, *p)).collect();
        let down: Vec<_> = self.0.iter().filter(|(_, p)| **p < 0.0).map(|(k, p)| format!("/{}", show(k, -p))).collect();
        write!(f, "{}{}", if up.is_empty() { "1".into() } else { up.join("*") }, down.join(""))
    }
}

fn newton() -> Dim { Dim::of(&[("kg", 1.0), ("m", 1.0), ("s", -2.0)]) }
fn pascal() -> Dim { Dim::of(&[("kg", 1.0), ("m", -1.0), ("s", -2.0)]) }
fn joule() -> Dim { Dim::of(&[("kg", 1.0), ("m", 2.0), ("s", -2.0)]) }
fn watt() -> Dim { Dim::of(&[("kg", 1.0), ("m", 2.0), ("s", -3.0)]) }

/// A unit as written: `si = value * factor + offset`.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub label: String,
    pub factor: f64,
    pub offset: f64,
    pub dim: Dim,
}

impl Unit {
    /// A value in SI units, said in this one: "6 K/s", "0.03 per s".
    pub fn say(&self, v: f64) -> String {
        let n = crate::report::num(self.show(v));
        match self.label.as_str() {
            "" => n,
            l if l.starts_with("1/") => format!("{n} per {}", &l[2..]),
            l => format!("{n} {l}"),
        }
    }
    pub fn none() -> Unit {
        Unit { label: String::new(), factor: 1.0, offset: 0.0, dim: Dim::one() }
    }
    pub fn si(&self, v: f64) -> f64 {
        v * self.factor + self.offset
    }
    pub fn show(&self, si: f64) -> f64 {
        (si - self.offset) / self.factor
    }
    /// True if a bare number means the same thing in this unit as in SI.
    pub fn coherent(&self) -> bool {
        self.offset == 0.0 && (self.factor - 1.0).abs() < 1e-12
    }
}

/// Looks up a single unit name, including SI prefixes such as `k` and `m`.
pub fn lookup(name: &str) -> Option<(f64, f64, Dim)> {
    let d = |f: f64, d: Dim| Some((f, 0.0, d));
    let b = Dim::base;
    let area = |p: f64| Dim::of(&[("m", p)]);
    match name {
        "m" => return d(1.0, b("m")),
        "s" => return d(1.0, b("s")),
        "K" => return d(1.0, b("K")),
        "kg" => return d(1.0, b("kg")),
        "degC" | "celsius" => return Some((1.0, 273.15, b("K"))),
        "degF" | "fahrenheit" => return Some((5.0 / 9.0, 273.15 - 32.0 * 5.0 / 9.0, b("K"))),
        "min" | "minute" | "minutes" => return d(60.0, b("s")),
        "h" | "hour" | "hours" => return d(3600.0, b("s")),
        "day" | "days" => return d(86400.0, b("s")),
        "week" | "weeks" => return d(604800.0, b("s")),
        "year" | "years" => return d(31557600.0, b("s")),
        "inch" => return d(0.0254, b("m")),
        "ft" | "feet" => return d(0.3048, b("m")),
        "mile" | "miles" => return d(1609.344, b("m")),
        "mph" => return d(0.44704, Dim::of(&[("m", 1.0), ("s", -1.0)])),
        "kph" => return d(1.0 / 3.6, Dim::of(&[("m", 1.0), ("s", -1.0)])),
        "ha" => return d(1e4, area(2.0)),
        "t" | "tonne" => return d(1000.0, b("kg")),
        "deg" => return d(std::f64::consts::PI / 180.0, Dim::one()),
        "rad" => return d(1.0, Dim::one()),
        "percent" => return d(0.01, Dim::one()),
        "ppm" => return d(1e-6, Dim::one()),
        "bar" => return d(1e5, pascal()),
        "atm" => return d(101325.0, pascal()),
        "kWh" => return d(3.6e6, joule()),
        "Wh" => return d(3600.0, joule()),
        "cal" => return d(4.184, joule()),
        "kcal" => return d(4184.0, joule()),
        _ => {}
    }
    let root = |n: &str| -> Option<(f64, Dim)> {
        Some(match n {
            "m" => (1.0, b("m")),
            "s" => (1.0, b("s")),
            "g" => (1e-3, b("kg")),
            "K" => (1.0, b("K")),
            "A" => (1.0, b("A")),
            "mol" => (1.0, b("mol")),
            "Hz" => (1.0, Dim::of(&[("s", -1.0)])),
            "N" => (1.0, newton()),
            "Pa" => (1.0, pascal()),
            "J" => (1.0, joule()),
            "W" => (1.0, watt()),
            "V" => (1.0, watt().mul(&b("A"), -1.0)),
            "ohm" => (1.0, watt().mul(&Dim::of(&[("A", 2.0)]), -1.0)),
            "S" => (1.0, Dim::of(&[("A", 2.0)]).mul(&watt(), -1.0)),
            "F" => (1.0, Dim::of(&[("A", 2.0), ("s", 1.0)]).mul(&watt(), -1.0)),
            "eV" => (1.602176634e-19, joule()),
            "L" => (1e-3, area(3.0)),
            "M" => (1000.0, Dim::of(&[("mol", 1.0), ("m", -3.0)])),
            _ => return None,
        })
    };
    if let Some((f, dim)) = root(name) {
        return d(f, dim);
    }
    let mut ch = name.chars();
    let p = match ch.next()? {
        'k' => 1e3,
        'M' => 1e6,
        'G' => 1e9,
        'T' => 1e12,
        'c' => 1e-2,
        'd' => 1e-1,
        'm' => 1e-3,
        'u' | 'µ' => 1e-6,
        'n' => 1e-9,
        'p' => 1e-12,
        _ => return None,
    };
    let (f, dim) = root(ch.as_str())?;
    d(p * f, dim)
}

pub const COMMON: &[&str] = &["m", "cm", "mm", "km", "s", "min", "h", "day", "kg", "g", "K", "degC", "N", "Pa", "kPa", "J", "kJ", "kWh", "W", "kW", "V", "A", "mol", "Hz", "L", "bar", "percent", "deg"];
