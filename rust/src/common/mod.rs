//! Ports of the reference engine code (ref/common.c, ref/mathlib.c),
//! one module per function group.
//!
//! The harness (src/bin/harness.rs) calls these with fixed signatures; the
//! C original is the specification for every behaviour, including the
//! sharp edges (signed-char comparisons, unbounded token writes, overreads
//! of stale buffer content). See the comment on each function.

pub mod byteorder;
pub mod mathlib;
pub mod msg;
pub mod parse;
pub mod strings;