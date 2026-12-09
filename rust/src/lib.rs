//! quake-rust: the Quake 1 engine in Rust.
//!
//! The C original lives in `ref/` (id Software's GPL release, the WinQuake
//! tree). It is the specification: the parity harness in `ref/harness/`
//! feeds both it and the port here the same generated inputs and requires
//! byte-identical answers.
//!
//! One module per reference source file. A module is *ported* when it
//! contains no `todo!()`; until then the parity check skips it.

pub mod common;
pub mod engine;