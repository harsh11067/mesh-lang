//! MESH: a language for describing, investigating and designing physical worlds.
//!
//! Source text goes through [`parser`], [`check`] and [`lower`] to a set of small kernels
//! ([`kir`]). A backend turns those into machine code; [`model`] runs them forwards and
//! backwards in time; [`ask`] answers questions about what happened and what would change it.

pub mod ask;
pub mod challenge;
mod design;
pub mod ast;
pub mod check;
pub mod diag;
pub mod exec;
pub mod geometry;
pub mod grid;
pub mod ide;
pub mod kir;
pub mod maths;
pub mod lexer;
pub mod llvm;
pub mod lower;
pub mod model;
pub mod palette;
pub mod parser;
pub mod report;
pub mod solve;
pub mod units;
pub mod wasm;

pub use diag::{Diag, Source};
pub use exec::{Backend, Code, Interpreter, KernelFn};
pub use model::{Model, Run};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Libraries that `use` finds without a file.
pub const STDLIB: &[(&str, &str)] = &[("materials", include_str!("../../../std/materials.mesh")), ("constants", include_str!("../../../std/constants.mesh")), ("physics", include_str!("../../../std/physics.mesh"))];

pub fn stdlib(name: &str) -> Option<&'static str> {
    STDLIB.iter().find(|l| l.0 == name).map(|l| l.1)
}

/// A statement on one line, without comments.
pub fn tidy(s: &str) -> String {
    s.lines().map(|l| l.split('#').next().unwrap_or("").trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}
