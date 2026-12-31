//! The mathematical functions that worlds are made of, the same code on every system.
//!
//! Each operating system brings its own `sin` and `exp`, and they disagree in the last digit.
//! That is nothing by itself, but a world that amplifies small differences, such as a wake that
//! starts to swing, turns it into a different answer on a different computer. So MESH brings its
//! own: the browser, the command line and the compiler's own arithmetic all call these.

pub use libm::{cos, exp, hypot, log, log10, pow, sin, tan, tanh};
