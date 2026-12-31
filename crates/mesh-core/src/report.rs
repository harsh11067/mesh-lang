//! Numbers and sentences for people.

/// A number with a sensible number of digits.
pub fn num(v: f64) -> String {
    sig(v, 4)
}

pub fn sig(v: f64, digits: usize) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() { "not a number".into() } else if v > 0.0 { "infinity".into() } else { "minus infinity".into() };
    }
    let e = v.abs().log10().floor() as i32;
    if !(-4..=7).contains(&e) {
        let s = format!("{:.*e}", digits - 1, v);
        let (m, x) = s.split_once('e').unwrap();
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        return format!("{m}e{x}");
    }
    let d = (digits as i32 - 1 - e).max(0) as usize;
    let s = format!("{v:.d$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" {
        "0".into()
    } else {
        s
    }
}
