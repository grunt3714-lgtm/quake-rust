//! Port of the string, memory and number functions of ref/common.c.
//!
//! Conventions (fixed by the harness, src/bin/harness.rs):
//! - `s` slices are the decoded argument bytes exactly as the C harness
//!   holds them. Where the C function treats its argument as a C string,
//!   the slice is NUL-terminated and the function must stop at the first
//!   NUL; where it treats it as a buffer (Q_memcmp and friends), the whole
//!   slice is in play.
//! - Bytes are unsigned here, but the C original compares them as *signed*
//!   char (Q_strcmp and friends) and folds only ASCII a-z by hand:
//!   reproduce that exactly.

/// Q_memset: fill `count` bytes of `dest` with `fill` (only the low byte is
/// written). `count` may exceed dest's current length? No: the harness
/// guarantees count <= 2*dest.len() and dest is a fixed buffer, so growing
/// is the caller's business -- here dest is exactly the buffer, so a count
/// beyond it must panic like the C would corrupt memory (undefined either
/// way; the generator never does it).
pub fn q_memset(dest: &mut [u8], fill: i32, count: usize) {
    let _ = (dest, fill, count);
    todo!("port Q_memset")
}

/// Q_memcpy: copy `src.len()` bytes into `dest` (src.len() <= dest.len()).
pub fn q_memcpy(dest: &mut [u8], src: &[u8]) {
    let _ = (dest, src);
    todo!("port Q_memcpy")
}

/// Q_memcmp: compare `count` bytes, first difference decides; returns the
/// difference of the first mismatching *unsigned* byte pair, 0 if equal.
pub fn q_memcmp(a: &[u8], b: &[u8], count: usize) -> i32 {
    let _ = (a, b, count);
    todo!("port Q_memcmp")
}

/// Q_strcpy: copy `src` up to and including its first NUL into `dest`.
pub fn q_strcpy(dest: &mut [u8], src: &[u8]) {
    let _ = (dest, src);
    todo!("port Q_strcpy")
}

/// Q_strncpy: copy exactly `count` bytes from `src` (count <= src.len();
/// no NUL handling at all).
pub fn q_strncpy(dest: &mut [u8], src: &[u8], count: usize) {
    let _ = (dest, src, count);
    todo!("port Q_strncpy")
}

/// Q_strlen: bytes up to the first NUL (0 if none).
pub fn q_strlen(s: &[u8]) -> i32 {
    let _ = s;
    todo!("port Q_strlen")
}

/// Q_strrchr: index of the last occurrence of `c` before the first NUL,
/// None if absent.
pub fn q_strrchr(s: &[u8], c: u8) -> Option<usize> {
    let _ = (s, c);
    todo!("port Q_strrchr")
}

/// Q_strcat: append `src` (a NUL-terminated string) to `dest`, replacing
/// dest's NUL. `dest` has room (the harness sizes it).
pub fn q_strcat(dest: &mut Vec<u8>, src: &[u8]) {
    let _ = (dest, src);
    todo!("port Q_strcat")
}

/// Q_strcmp: returns -1 on the first mismatching byte pair, 0 when equal
/// (not a byte difference -- read Q_strcmp in ref/common.c and match it
/// exactly, including the signed-char comparison of high bytes).
pub fn q_strcmp(a: &[u8], b: &[u8]) -> i32 {
    let _ = (a, b);
    todo!("port Q_strcmp")
}

/// Q_strncmp: like q_strcmp but at most `count` bytes; note the order of
/// the count check against the byte checks in the original.
pub fn q_strncmp(a: &[u8], b: &[u8], count: usize) -> i32 {
    let _ = (a, b, count);
    todo!("port Q_strncmp")
}

/// Q_strncasecmp: case-insensitive, at most `n` bytes. The original folds
/// only ASCII a-z (by hand, on signed chars) and checks the count *after*
/// reading the pair; match the original's order and semantics exactly.
pub fn q_strncasecmp(a: &[u8], b: &[u8], n: usize) -> i32 {
    let _ = (a, b, n);
    todo!("port Q_strncasecmp")
}

/// Q_strcasecmp: Q_strncasecmp with n = 99999.
pub fn q_strcasecmp(a: &[u8], b: &[u8]) -> i32 {
    let _ = (a, b);
    todo!("port Q_strcasecmp")
}

/// Q_atoi: decimal, 0x hex and 'c character forms, as in the original
/// (no whitespace skipping, saturation behaviour included).
pub fn q_atoi(s: &[u8]) -> i32 {
    let _ = s;
    todo!("port Q_atoi")
}

/// Q_atof: the original's hand-rolled float parser. Its rounding and its
/// overflow behaviour are part of the contract; the float's bit pattern is
/// what gets compared.
pub fn q_atof(s: &[u8]) -> f32 {
    let _ = s;
    todo!("port Q_atof")
}

/// memsearch: index of the first byte equal to `search`, or -count-1 when
/// absent (read the original: the return values are exact).
pub fn memsearch(start: &[u8], search: u8) -> i32 {
    let _ = (start, search);
    todo!("port memsearch")
}