//! Port of the string, memory and number functions of ref/common.c.
//!
//! Conventions (fixed by the harness, src/bin/harness.rs):
//! - `s` slices are the decoded argument bytes exactly as the C harness
//!   holds them. Where the C function treats its argument as a C string
//!   it stops at the first NUL (the end of the slice counts as a NUL);
//!   where it treats it as a buffer (Q_memcmp and friends), the slice is
//!   the buffer.
//! - C `char` is signed on the reference platform: where a byte is turned
//!   into a number (Q_atoi/Q_atof's 'c form) it is sign-extended.

/// Byte `i` of a C string held in a slice: the end of the slice reads as NUL.
#[inline]
fn at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// Q_memset: write the low byte of `fill` into the first `count` bytes.
/// (The original's word-at-a-time path writes the same bytes.)
pub fn q_memset(dest: &mut [u8], fill: i32, count: usize) {
    for b in dest.iter_mut().take(count) {
        *b = fill as u8;
    }
}

/// Q_memcpy: copy `src.len()` bytes into `dest`.
pub fn q_memcpy(dest: &mut [u8], src: &[u8]) {
    dest[..src.len()].copy_from_slice(src);
}

/// Q_memcmp: -1 if any of the first `count` bytes differ, else 0.
/// Bytes past the end of a slice read as 0.
pub fn q_memcmp(a: &[u8], b: &[u8], count: usize) -> i32 {
    for i in 0..count {
        if at(a, i) != at(b, i) {
            return -1;
        }
    }
    0
}

/// Q_strcpy: copy `src` up to and including its first NUL into `dest`.
pub fn q_strcpy(dest: &mut [u8], src: &[u8]) {
    let mut i = 0;
    while at(src, i) != 0 {
        dest[i] = src[i];
        i += 1;
    }
    if i < dest.len() {
        dest[i] = 0;
    }
}

/// Q_strncpy: `while (*src && count--) *dest++ = *src++; if (count) *dest = 0;`
/// (count wraps to -1 when it runs out, which is non-zero: the NUL is then
/// written one past the copied bytes).
pub fn q_strncpy(dest: &mut [u8], src: &[u8], count: usize) {
    let mut count = count as i32;
    let mut i = 0usize;
    while at(src, i) != 0 {
        let go = count != 0;
        count = count.wrapping_sub(1);
        if !go {
            break;
        }
        if i < dest.len() {
            dest[i] = src[i];
        }
        i += 1;
    }
    if count != 0 && i < dest.len() {
        dest[i] = 0;
    }
}

/// Q_strlen: bytes up to the first NUL.
pub fn q_strlen(s: &[u8]) -> i32 {
    s.iter().position(|&b| b == 0).unwrap_or(s.len()) as i32
}

/// Q_strrchr: index of the last occurrence of `c` before the terminating
/// NUL (the NUL itself is never matched), None if absent.
pub fn q_strrchr(s: &[u8], c: u8) -> Option<usize> {
    let len = q_strlen(s) as usize;
    (0..len).rev().find(|&i| s[i] == c)
}

/// Q_strcat: append `src` (a NUL-terminated string) at the first NUL of
/// `dest` (or at its end), as Q_strcpy would. `dest` grows as needed.
pub fn q_strcat(dest: &mut Vec<u8>, src: &[u8]) {
    let orig = dest.len();
    let pos = dest.iter().position(|&b| b == 0).unwrap_or(orig);
    let mut i = 0;
    while at(src, i) != 0 {
        if pos + i < dest.len() {
            dest[pos + i] = src[i];
        } else {
            dest.push(src[i]);
        }
        i += 1;
    }
    if pos + i < dest.len() {
        dest[pos + i] = 0;
    } else {
        dest.push(0);
    }
    // the original's buffer is at least as long as the source it was given
    let want = orig + src.len();
    if dest.len() < want {
        dest.resize(want, 0);
    }
}

/// Q_strcmp: -1 on the first mismatching byte pair, 0 when equal.
pub fn q_strcmp(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0;
    loop {
        let (x, y) = (at(a, i), at(b, i));
        if x != y {
            return -1;
        }
        if x == 0 {
            return 0;
        }
        i += 1;
    }
}

/// Q_strncmp: like q_strcmp but the count is checked first, before each pair.
pub fn q_strncmp(a: &[u8], b: &[u8], count: usize) -> i32 {
    let mut count = count as i32;
    let mut i = 0;
    loop {
        let go = count != 0;
        count = count.wrapping_sub(1);
        if !go {
            return 0;
        }
        let (x, y) = (at(a, i), at(b, i));
        if x != y {
            return -1;
        }
        if x == 0 {
            return 0;
        }
        i += 1;
    }
}

/// Q_strncasecmp: the pair is read, then the count is checked, then only
/// ASCII a-z are folded.
pub fn q_strncasecmp(a: &[u8], b: &[u8], n: usize) -> i32 {
    let mut n = n as i32;
    let mut i = 0;
    loop {
        let (mut c1, mut c2) = (at(a, i), at(b, i));
        i += 1;
        let go = n != 0;
        n = n.wrapping_sub(1);
        if !go {
            return 0;
        }
        if c1 != c2 {
            if c1.is_ascii_lowercase() {
                c1 -= b'a' - b'A';
            }
            if c2.is_ascii_lowercase() {
                c2 -= b'a' - b'A';
            }
            if c1 != c2 {
                return -1;
            }
        }
        if c1 == 0 {
            return 0;
        }
    }
}

/// Q_strcasecmp: Q_strncasecmp with n = 99999.
pub fn q_strcasecmp(a: &[u8], b: &[u8]) -> i32 {
    q_strncasecmp(a, b, 99999)
}

fn hex_digit(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'a'..=b'f' => Some((c - b'a') as u32 + 10),
        b'A'..=b'F' => Some((c - b'A') as u32 + 10),
        _ => None,
    }
}

/// Q_atoi: decimal, 0x hex and 'c character forms; int arithmetic wraps.
pub fn q_atoi(s: &[u8]) -> i32 {
    let mut p = 0;
    let sign: i32 = if at(s, 0) == b'-' {
        p = 1;
        -1
    } else {
        1
    };
    let mut val: i32 = 0;
    if at(s, p) == b'0' && (at(s, p + 1) == b'x' || at(s, p + 1) == b'X') {
        p += 2;
        loop {
            match hex_digit(at(s, p)) {
                Some(d) => val = val.wrapping_shl(4).wrapping_add(d as i32),
                None => return val.wrapping_mul(sign),
            }
            p += 1;
        }
    }
    if at(s, p) == b'\'' {
        return sign.wrapping_mul(at(s, p + 1) as i8 as i32);
    }
    loop {
        let c = at(s, p);
        p += 1;
        if !c.is_ascii_digit() {
            return val.wrapping_mul(sign);
        }
        val = val.wrapping_mul(10).wrapping_add((c - b'0') as i32);
    }
}

/// Q_atof: the original's parser, accumulating in f64 and dividing by ten
/// once per decimal place, then narrowing to f32.
pub fn q_atof(s: &[u8]) -> f32 {
    let mut p = 0;
    let sign: i32 = if at(s, 0) == b'-' {
        p = 1;
        -1
    } else {
        1
    };
    let mut val: f64 = 0.0;
    if at(s, p) == b'0' && (at(s, p + 1) == b'x' || at(s, p + 1) == b'X') {
        p += 2;
        loop {
            match hex_digit(at(s, p)) {
                Some(d) => val = val * 16.0 + d as f64,
                None => return (val * sign as f64) as f32,
            }
            p += 1;
        }
    }
    if at(s, p) == b'\'' {
        return sign.wrapping_mul(at(s, p + 1) as i8 as i32) as f32;
    }
    let mut decimal: i32 = -1;
    let mut total: i32 = 0;
    loop {
        let c = at(s, p);
        p += 1;
        if c == b'.' {
            decimal = total;
            continue;
        }
        if !c.is_ascii_digit() {
            break;
        }
        val = val * 10.0 + (c - b'0') as f64;
        total += 1;
    }
    if decimal == -1 {
        return (val * sign as f64) as f32;
    }
    while total > decimal {
        val /= 10.0;
        total -= 1;
    }
    (val * sign as f64) as f32
}

/// memsearch: index of the first byte equal to `search`, or -1.
pub fn memsearch(start: &[u8], search: u8) -> i32 {
    start.iter().position(|&b| b == search).map_or(-1, |i| i as i32)
}
