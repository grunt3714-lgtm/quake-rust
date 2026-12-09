//! The Quake engine proper: the subsystems that live on the engine side of
//! `ref/` (sound, and later models and mathlib) rather than in `common`.
//!
//! One module per reference area, mirroring the `PORT_FILES` table in
//! `scripts/checks/diff.py`. As in `common`, a module is *ported* when it
//! contains no `todo!()`; until then the parity check skips its group.

pub mod sound;