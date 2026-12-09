//! Port of the byte-order functions of ref/common.c.
//!
//! On the pinned little-endian build the engine sets BigShort = ShortSwap,
//! LittleShort = ShortNoSwap and so on (COM_Init); the MSG functions go
//! through those pointers. The port keeps the same structure: these three
//! are the primitives, and msg.rs calls them by name.

/// ShortSwap: byte-swap a 16-bit value.
pub fn short_swap(l: i16) -> i16 {
    l.swap_bytes()
}

/// LongSwap: byte-swap a 32-bit value.
pub fn long_swap(l: i32) -> i32 {
    l.swap_bytes()
}

/// FloatSwap: byte-swap the bit pattern of a float (the original swaps the
/// bytes through a union; the bit pattern is what matters).
pub fn float_swap(f: f32) -> f32 {
    f32::from_bits(f.to_bits().swap_bytes())
}