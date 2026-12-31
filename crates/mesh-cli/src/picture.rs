//! Pictures of a world: in the terminal, as PNG, and as data for other tools.

use mesh_core::model::Run;
use mesh_core::{palette, Diag};
use std::fmt::Write as _;
use std::io::Write;

pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[u8; 3]>,
    pub legend: Vec<(String, String, f32, f32)>,
    pub note: &'static str,
}

const WALL: [f32; 3] = [92.0, 96.0, 104.0];

/// Lowest and highest value of each show, kept over a run so that colours keep their meaning.
#[derive(Clone, Default)]
pub struct Scale(pub Vec<(f32, f32)>);

impl Scale {
    pub fn add(&mut self, k: usize, f: &[f32], walls: &[bool]) {
        if self.0.len() <= k {
            self.0.resize(k + 1, (f32::INFINITY, f32::NEG_INFINITY));
        }
        let s = &mut self.0[k];
        f.iter().zip(walls).filter(|(_, w)| !**w).for_each(|(v, _)| *s = (s.0.min(*v), s.1.max(*v)));
    }
}

/// Draws the current state, `cols` pixels wide at most (0: one pixel per cell).
pub fn draw(r: &mut Run, scale: &mut Scale, cols: usize) -> Result<Picture, Diag> {
    let m = r.m.clone();
    let g = &m.l.grid;
    let walls = m.walls(r.p());
    let mut cells: Vec<[f32; 3]> = vec![[246.0, 243.0, 234.0]; g.count()];
    let mut legend = vec![];
    for (k, s) in m.l.shows.iter().enumerate() {
        let f = r.frame(k)?;
        scale.add(k, &f, &walls);
        let (lo, hi) = palette::range(&s.palette, scale.0[k].0, scale.0[k].1);
        let t: Vec<[f32; 4]> = (0..256).map(|i| palette::color(&s.palette, i as f32 / 255.0)).collect();
        for (c, v) in cells.iter_mut().zip(&f) {
            let q = t[(((v - lo) / (hi - lo)).clamp(0.0, 1.0) * 255.0) as usize];
            (0..3).for_each(|i| c[i] += (q[i] - c[i]) * q[3]);
        }
        legend.push((s.text.clone(), s.palette.clone(), scale.0[k].0, scale.0[k].1));
    }
    walls.iter().zip(&mut cells).filter(|(w, _)| **w).for_each(|(_, c)| *c = WALL);
    // A world with depth is cut open: upright, halfway back.
    let (nx, ny, note) = match (&g.cells, g.dims) {
        (Some(_), _) => (g.size[0], g.size[1], ""),
        (_, 1) => (g.n[0] as f64, (g.n[0] as f64 / 24.0).max(2.0), ""),
        (_, 2) => (g.n[0] as f64, g.n[1] as f64, ""),
        _ => (g.n[0] as f64, g.n[2] as f64, "cut upright through the middle"),
    };
    let w = if g.cells.is_some() { if cols == 0 { 600 } else { cols } } else if cols == 0 { g.n[0] } else { cols.min(g.n[0] * 2) };
    let h = ((w as f64 * ny / nx).round() as usize).max(1);
    let mut rgb = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = ((x as f64 + 0.5) / w as f64, 1.0 - (y as f64 + 0.5) / h as f64);
            let p = match g.dims {
                1 => [fx * g.size[0], 0.0, 0.0],
                2 => [fx * g.size[0], fy * g.size[1], 0.0],
                _ => [fx * g.size[0], 0.5 * g.size[1], fy * g.size[2]],
            };
            rgb.push(cells[g.nearest(p)].map(|v| v.clamp(0.0, 255.0) as u8));
        }
    }
    Ok(Picture { w, h, rgb, legend, note })
}

impl Picture {
    /// Two pixels per character, in 24-bit colour.
    pub fn terminal(&self) -> String {
        let mut out = String::new();
        for y in (0..self.h).step_by(2) {
            let mut last = None;
            for x in 0..self.w {
                let a = self.rgb[y * self.w + x];
                let b = if y + 1 < self.h { self.rgb[(y + 1) * self.w + x] } else { a };
                if last != Some((a, b)) {
                    let _ = write!(out, "\x1b[38;2;{};{};{}m\x1b[48;2;{};{};{}m", a[0], a[1], a[2], b[0], b[1], b[2]);
                    last = Some((a, b));
                }
                out.push('▀');
            }
            out += "\x1b[0m\n";
        }
        for (name, pal, lo, hi) in &self.legend {
            let (a, b) = palette::range(pal, *lo, *hi);
            let bar: String = (0..16).map(|i| {
                let c = palette::color(pal, i as f32 / 15.0);
                let c: Vec<u8> = (0..3).map(|k| (246.0 + (c[k] - 246.0) * c[3]) as u8).collect();
                format!("\x1b[48;2;{};{};{}m ", c[0], c[1], c[2])
            }).collect();
            let _ = writeln!(out, "{name}  {} {bar}\x1b[0m {}", mesh_core::report::num(a as f64), mesh_core::report::num(b as f64));
        }
        if !self.note.is_empty() {
            let _ = writeln!(out, "({})", self.note);
        }
        out
    }

    pub fn png(&self, zoom: usize) -> Vec<u8> {
        let (w, h) = (self.w * zoom, self.h * zoom);
        let mut raw = Vec::with_capacity((w * 3 + 1) * h);
        for y in 0..h {
            raw.push(0);
            (0..w).for_each(|x| raw.extend(self.rgb[y / zoom * self.w + x / zoom]));
        }
        let mut z = vec![0x78, 0x01];
        deflate(&raw, &mut z);
        z.extend(adler(&raw).to_be_bytes());
        let mut out = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10];
        let mut chunk = |k: &[u8], d: &[u8]| {
            out.extend((d.len() as u32).to_be_bytes());
            let body = [k, d].concat();
            out.extend(&body);
            out.extend(crc(&body).to_be_bytes());
        };
        let mut head = vec![];
        head.extend((w as u32).to_be_bytes());
        head.extend((h as u32).to_be_bytes());
        head.extend([8, 2, 0, 0, 0]);
        chunk(b"IHDR", &head);
        chunk(b"IDAT", &z);
        chunk(b"IEND", &[]);
        out
    }
}

/// Deflate with the fixed codes and run matching at the two distances that matter here:
/// one pixel back and one row back. Small, simple and good enough for flat pictures.
fn deflate(d: &[u8], out: &mut Vec<u8>) {
    let (mut acc, mut n) = (0u64, 0);
    let mut put = |v: u32, k: u32, out: &mut Vec<u8>| {
        acc |= (v as u64) << n;
        n += k;
        while n >= 8 {
            out.push(acc as u8);
            acc >>= 8;
            n -= 8;
        }
    };
    let rev = |v: u32, k: u32| v.reverse_bits() >> (32 - k);
    let lit = |v: u32| match v {
        0..=143 => (rev(0x30 + v, 8), 8),
        144..=255 => (rev(0x190 + v - 144, 9), 9),
        256..=279 => (rev(v - 256, 7), 7),
        _ => (rev(0xC0 + v - 280, 8), 8),
    };
    put(1, 1, out);
    put(1, 2, out);
    let mut i = 0;
    while i < d.len() {
        let mut k = 0;
        if i >= 3 {
            while k < 258 && i + k < d.len() && d[i + k] == d[i + k - 3] {
                k += 1;
            }
        }
        if k >= 11 {
            // Length codes: base and extra bits, per RFC 1951.
            let (mut code, mut base, mut extra) = (285, 258, 0);
            if k < 258 {
                const B: [(u32, usize, u32); 20] = [(265, 11, 1), (266, 13, 1), (267, 15, 1), (268, 17, 1), (269, 19, 2), (270, 23, 2), (271, 27, 2), (272, 31, 2), (273, 35, 3), (274, 43, 3), (275, 51, 3), (276, 59, 3), (277, 67, 4), (278, 83, 4), (279, 99, 4), (280, 115, 4), (281, 131, 5), (282, 163, 5), (283, 195, 5), (284, 227, 5)];
                let q = B.iter().rev().find(|b| b.1 <= k).unwrap();
                (code, base, extra) = *q;
            }
            let (c, b) = lit(code);
            put(c, b, out);
            put((k - base) as u32, extra, out);
            put(rev(2, 5), 5, out);
            i += k;
        } else {
            let (c, b) = lit(d[i] as u32);
            put(c, b, out);
            i += 1;
        }
    }
    let (c, b) = lit(256);
    put(c, b, out);
    put(0, 7, out);
}

fn adler(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for v in d {
        a = (a + *v as u32) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

fn crc(d: &[u8]) -> u32 {
    !d.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 }))
}

/// What was watched, one row per sample, in the units of the program.
pub fn csv(r: &Run) -> String {
    let c = &r.m.c;
    let head = |n: &str, u: &str| if u.is_empty() { n.to_string() } else { format!("{n} ({u})") };
    let tu = c.prog.run.unit.clone();
    let mut out = head("time", tu.as_ref().map_or("", |u| &u.label));
    let all: Vec<Vec<f64>> = (0..c.prog.watches.len()).map(|w| r.series(w)).collect();
    for (w, u) in c.prog.watches.iter().zip(&c.watch_units) {
        out += &format!(",{}", head(&w.name, &u.label));
    }
    out.push('\n');
    for (k, t) in r.times.iter().enumerate() {
        out += &format!("{}", tu.as_ref().map_or(*t, |u| u.show(*t)));
        for (s, u) in all.iter().zip(&c.watch_units) {
            out += &format!(",{}", u.show(s[k]));
        }
        out.push('\n');
    }
    out
}

/// Every field now, as a legacy VTK file for ParaView and friends.
pub fn vtk(r: &Run) -> Vec<u8> {
    let m = &r.m;
    let g = &m.l.grid;
    let mut out = vec![];
    let n = g.count();
    let _ = write!(out, "# vtk DataFile Version 3.0\n{} at t = {}\nBINARY\n", m.c.prog.name, r.t);
    let floats = |out: &mut Vec<u8>, v: &mut dyn Iterator<Item = f64>| {
        v.for_each(|v| out.extend((v as f32).to_be_bytes()));
        out.push(b'\n');
    };
    if let Some(c) = &g.cells {
        let points: usize = c.polygons.iter().map(|p| p.len()).sum();
        let _ = writeln!(out, "DATASET POLYDATA\nPOINTS {points} float");
        floats(&mut out, &mut c.polygons.iter().flatten().flat_map(|p| [p.0, p.1, 0.0]));
        let _ = writeln!(out, "POLYGONS {n} {}", points + n);
        let mut at = 0u32;
        for p in &c.polygons {
            out.extend((p.len() as u32).to_be_bytes());
            (0..p.len() as u32).for_each(|k| out.extend((at + k).to_be_bytes()));
            at += p.len() as u32;
        }
        out.push(b'\n');
    } else {
        let _ = writeln!(out, "DATASET STRUCTURED_POINTS\nDIMENSIONS {} {} {}\nORIGIN 0 0 0\nSPACING {h} {h} {h}", g.n[0] + 1, g.n[1] + 1, g.n[2] + 1, h = g.h);
    }
    let _ = writeln!(out, "CELL_DATA {n}");
    for (i, f) in m.c.prog.fields.iter().enumerate() {
        if f.kind == mesh_core::ast::FieldKind::Scalar {
            let s = m.l.slots.iter().position(|s| s.field == i && !s.velocity).unwrap();
            let _ = writeln!(out, "SCALARS {} float 1\nLOOKUP_TABLE default", f.name);
            floats(&mut out, &mut r.slot(s).into_iter());
        } else {
            let v = r.vector(i);
            let _ = writeln!(out, "VECTORS {} float", f.name);
            floats(&mut out, &mut (0..n).flat_map(|k| (0..3).map(|d| v.get(d).map_or(0.0, |v| v[k] as f64)).collect::<Vec<_>>()));
        }
    }
    let w = m.walls(r.p());
    if w.iter().any(|w| *w) {
        let _ = writeln!(out, "SCALARS wall float 1\nLOOKUP_TABLE default");
        floats(&mut out, &mut w.iter().map(|w| f64::from(*w)));
    }
    out
}
