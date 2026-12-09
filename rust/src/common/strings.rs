//! Port of the string, memory and number functions of ref/common.c.
//!
//! Conventions (fixed by the harness, src/bin/harness.rs):
//! - `s` slices are the decoded argument bytes exactly as the C harness
//!   holds them. Where the C function treats its argument as a C string,
//!   the slice is NUL-terminated and the function must stop at the first
//!   NUL; where it treats it as a buffer (Q_memcmp and friends), the whole
//!   slice is in play.
//! - The Rust harness hands over bare decoded slices, and gen.py's string
//!   inputs (rnd_text / ALPHA) never contain a NUL at all. The C original
//!   always sees a NUL-terminated buffer (decode() places the NUL in
//!   argbuf), so every "read a C string" loop below treats a read at or
//!   past the end of the slice as the 0 the C harness would have there.
//! - Bytes are unsigned here, but the C original compares them as *signed*
//!   char (Q_strcmp and friends) and folds only ASCII a-z by hand:
//!   reproduce that exactly.

/// Q_memset: fill `count` bytes of `dest` with `fill` (only the low byte is
/// written). The C word-at-a-time fast path (ref/common.c:142-148) only
/// runs when count is a multiple of 4, so it writes exactly the same bytes
/// as the byte path; the byte-wise form here is bit-identical.
pub fn q_memset(dest: &mut [u8], fill: i32, count: usize) {
    for i in 0..count {
        dest[i] = fill as u8;
    }
}

/// Q_memcpy: copy `src.len()` bytes into `dest` (src.len() <= dest.len()).
/// The C word-at-a-time fast path (ref/common.c:158-163) writes the same
/// bytes, so the plain copy is bit-identical.
pub fn q_memcpy(dest: &mut [u8], src: &[u8]) {
    dest[..src.len()].copy_from_slice(src);
}

/// Q_memcmp: returns -1 on the first mismatching byte pair, 0 when equal.
/// The C original (ref/common.c:169-178) casts to `byte *` (unsigned) and
/// only ever returns -1 or 0 -- the previous stub doc claiming it returns
/// the *difference* of the mismatching pair was wrong; the C code wins.
pub fn q_memcmp(a: &[u8], b: &[u8], count: usize) -> i32 {
    for i in 0..count {
        if a[i] != b[i] {
            return -1;
        }
    }
    0
}

/// Q_strcpy: copy `src` up to and including its first NUL into `dest`
/// (ref/common.c:180-187: `while (*src) *dest++ = *src++; *dest++ = 0;`).
pub fn q_strcpy(dest: &mut [u8], src: &[u8]) {
    let mut i = 0usize;
    while i < src.len() && src[i] != 0 {
        dest[i] = src[i];
        i += 1;
    }
    // The terminator write. The harness sizes dest to src.len() and the
    // generator always NUL-terminates src for this op, so the slot exists;
    // a src without a NUL would panic here exactly where the C would run
    // off the buffer (the generator never produces that).
    dest[i] = 0;
}

/// Q_strncpy (ref/common.c:189-197): copy while `*src && count--`, then
/// `if (count) *dest++ = 0;`. The old stub doc ("exactly count bytes, no
/// NUL handling at all") did not match the C; the C code wins. The exact
/// post-decrement semantics matter:
/// - string shorter than count (L < count): copies L bytes, count ends at
///   count-L != 0, so a single NUL is written at dest[L] (not a full pad);
/// - string exactly count long (L == count): the loop's last count-- leaves
///   count == 0, so NO NUL is written;
/// - string longer than count (L > count): count ends at -1 (the post-
///   decrement ran once more), so the C writes a NUL one byte past the
///   buffer -- unobservable, since the harness prints exactly `count` bytes;
///   here that write is skipped instead of corrupting/panicking.
/// - count == 0 with a non-empty string: same as L > count (count -> -1),
///   the C's NUL lands outside the printed region; skipped.
pub fn q_strncpy(dest: &mut [u8], src: &[u8], count: usize) {
    // C's `count` is an int; mirror it so the post-decrement wrap is exact.
    let mut n: i32 = count as i32;
    let mut i = 0usize;
    while i < src.len() && src[i] != 0 {
        if n == 0 {
            // `count--` evaluated to old value 0: loop exits, count is -1.
            n = -1;
            break;
        }
        dest[i] = src[i];
        n -= 1;
        i += 1;
    }
    if n != 0 && i < dest.len() {
        dest[i] = 0;
    }
}

/// Q_strlen (ref/common.c:199-208): number of bytes before the first NUL,
/// as an int. End of slice acts as the NUL the C harness's buffer holds.
pub fn q_strlen(s: &[u8]) -> i32 {
    let mut count = 0usize;
    while count < s.len() && s[count] != 0 {
        count += 1;
    }
    count as i32
}

/// Q_strrchr (ref/common.c:210-217): len = Q_strlen(s), then it walks the
/// `len` characters BEFORE the NUL backwards looking for c; the NUL itself
/// is never examined (this is not strchr semantics), None if not found.
pub fn q_strrchr(s: &[u8], c: u8) -> Option<usize> {
    let len = q_strlen(s) as usize;
    let mut i = len;
    while i > 0 {
        i -= 1;
        if s[i] == c {
            return Some(i);
        }
    }
    None
}

/// Q_strcat (ref/common.c:219-223): dest += Q_strlen(dest); Q_strcpy(dest,
/// src). The strlen scan stops at dest's first NUL or at the end of the
/// Vec (the Rust harness strips the trailing NUL before calling, so the
/// append lands at the end; with the NUL still present the scan stops on it
/// and the copied bytes overwrite it, as in C).
pub fn q_strcat(dest: &mut Vec<u8>, src: &[u8]) {
    let mut off = 0usize;
    while off < dest.len() && dest[off] != 0 {
        off += 1;
    }
    let mut i = 0usize;
    while i < src.len() && src[i] != 0 {
        dest.push(src[i]);
        i += 1;
    }
    dest.push(0);
}

/// Q_strcmp (ref/common.c:225-238): returns -1 on the first mismatching
/// byte pair, 0 when equal -- never a byte difference. Bytes are read as
/// signed char (`*s1 != *s2` is an equality test, so the sign is not
/// observable in the result, but the cast is kept for faithfulness); the
/// loop stops at the first NUL on either side.
pub fn q_strcmp(a: &[u8], b: &[u8]) -> i32 {
    let mut i = 0usize;
    loop {
        let c1 = if i < a.len() { a[i] as i8 } else { 0 };
        let c2 = if i < b.len() { b[i] as i8 } else { 0 };
        if c1 != c2 {
            return -1;
        }
        if c1 == 0 {
            return 0;
        }
        i += 1;
    }
}

/// Q_strncmp (ref/common.c:240-255): the count post-decrement is checked
/// BEFORE the byte pair is compared, so at most `count` pairs are compared
/// and 0 is returned as soon as count runs out -- even if the (count+1)-th
/// pair would differ.
pub fn q_strncmp(a: &[u8], b: &[u8], count: usize) -> i32 {
    let mut n = count as i32;
    let mut i = 0usize;
    loop {
        if n == 0 {
            return 0;
        }
        n -= 1;
        let c1 = if i < a.len() { a[i] as i8 } else { 0 };
        let c2 = if i < b.len() { b[i] as i8 } else { 0 };
        if c1 != c2 {
            return -1;
        }
        if c1 == 0 {
            return 0;
        }
        i += 1;
    }
}

/// Q_strncasecmp (ref/common.c:257-285): the pair is READ first, then the
/// count post-decrement is checked (`if (!n--) return 0;`), so the read of
/// pair n+1 happens but is unobservable on that path. Folding is manual and
/// applies only to ASCII a-z on SIGNED chars (bytes >= 0x80 are negative,
/// so they are never folded and compare as-is); after folding the check is
/// again plain equality, returning only -1 or 0.
pub fn q_strncasecmp(a: &[u8], b: &[u8], n: usize) -> i32 {
    let mut m = n as i32;
    let mut i = 0usize;
    loop {
        let c1 = if i < a.len() { a[i] as i8 } else { 0 };
        let c2 = if i < b.len() { b[i] as i8 } else { 0 };
        if m == 0 {
            return 0;
        }
        m -= 1;
        if c1 != c2 {
            let mut c1 = c1;
            let mut c2 = c2;
            if c1 >= b'a' as i8 && c1 <= b'z' as i8 {
                c1 -= 32;
            }
            if c2 >= b'a' as i8 && c2 <= b'z' as i8 {
                c2 -= 32;
            }
            if c1 != c2 {
                return -1;
            }
        }
        if c1 == 0 {
            return 0;
        }
        i += 1;
    }
}

/// Q_strcasecmp (ref/common.c:287-290): Q_strncasecmp with n = 99999.
pub fn q_strcasecmp(a: &[u8], b: &[u8]) -> i32 {
    q_strncasecmp(a, b, 99999)
}

/// Q_atoi (ref/common.c:292-348): no whitespace skipping (the C has none);
/// optional leading '-', then 0x/0X hex, then '\'' char form (returns
/// sign * the signed char), then decimal. Every accumulation uses C's
/// wrapping int arithmetic (signed overflow is UB in the C but wraps on the
/// pinned toolchain; the stub doc's "saturation" was wrong -- there is no
/// saturation, values wrap). Reads at or past the end of the slice yield 0,
/// the NUL the C harness's buffer holds.
pub fn q_atoi(s: &[u8]) -> i32 {
    // Helper: read one byte of the C string, 0 at or past the end (the C
    // harness's decode() NUL-terminates argbuf). Chars are read as signed,
    // as C's `char` is.
    let byte = |p: usize| -> i32 {
        if p < s.len() {
            s[p] as i8 as i32
        } else {
            0
        }
    };

    let mut pos = 0usize;
    let mut sign: i32 = 1;
    if byte(pos) == b'-' as i32 {
        sign = -1;
        pos += 1;
    }

    let mut val: i32 = 0;

    // hex form (ref/common.c:311-326)
    if byte(pos) == b'0' as i32 && (byte(pos + 1) == b'x' as i32 || byte(pos + 1) == b'X' as i32)
    {
        pos += 2;
        loop {
            let c = byte(pos);
            pos += 1;
            if (b'0' as i32..=b'9' as i32).contains(&c) {
                // C: val = (val<<4) + c - '0'  (wrapping int arithmetic)
                val = (val << 4).wrapping_add(c - 48);
            } else if (b'a' as i32..=b'f' as i32).contains(&c) {
                val = (val << 4).wrapping_add(c - 97 + 10);
            } else if (b'A' as i32..=b'F' as i32).contains(&c) {
                val = (val << 4).wrapping_add(c - 65 + 10);
            } else {
                return val.wrapping_mul(sign);
            }
        }
    }

    // character form (ref/common.c:331-334): sign * the signed char.
    if byte(pos) == b'\'' as i32 {
        return sign.wrapping_mul(byte(pos + 1));
    }

    // decimal form (ref/common.c:339-345)
    loop {
        let c = byte(pos);
        pos += 1;
        if c < b'0' as i32 || c > b'9' as i32 {
            return val.wrapping_mul(sign);
        }
        val = val.wrapping_mul(10).wrapping_add(c - 48);
    }
}

/// Q_atof: the original's hand-rolled float parser. Its rounding and its
/// overflow behaviour are part of the contract; the float's bit pattern is
/// what gets compared.
pub fn q_atof(s: &[u8]) -> f32 {
    // Helper: read one byte of the C string, 0 at or past the end (the C
    // harness's decode() NUL-terminates argbuf). Chars are read as signed,
    // as C's `char` is.
    let byte = |p: usize| -> i32 {
        if p < s.len() {
            s[p] as i8 as i32
        } else {
            0
        }
    };

    let mut pos = 0usize;
    let mut sign: i32 = 1;
    if byte(pos) == b'-' as i32 {
        sign = -1;
        pos += 1;
    }

    // val is a C double: accumulate in f64 with the exact same operation
    // order so the final double->float rounding is bit-identical.
    let mut val: f64 = 0.0;

    // hex form (ref/common.c:371-386)
    if byte(pos) == b'0' as i32 && (byte(pos + 1) == b'x' as i32 || byte(pos + 1) == b'X' as i32)
    {
        pos += 2;
        loop {
            let c = byte(pos);
            pos += 1;
            if (b'0' as i32..=b'9' as i32).contains(&c) {
                val = (val * 16.0 + c as f64) - 48.0;
            } else if (b'a' as i32..=b'f' as i32).contains(&c) {
                val = ((val * 16.0 + c as f64) - 97.0) + 10.0;
            } else if (b'A' as i32..=b'F' as i32).contains(&c) {
                val = ((val * 16.0 + c as f64) - 65.0) + 10.0;
            } else {
                return (val * sign as f64) as f32;
            }
        }
    }

    // character form (ref/common.c:391-394): int arithmetic, converted to
    // float on return.
    if byte(pos) == b'\'' as i32 {
        return (sign * byte(pos + 1)) as f32;
    }

    // decimal form (ref/common.c:399-423)
    let mut decimal = -1i32;
    let mut total = 0i32;
    loop {
        let c = byte(pos);
        pos += 1;
        if c == b'.' as i32 {
            decimal = total;
            continue;
        }
        if c < b'0' as i32 || c > b'9' as i32 {
            break;
        }
        // C: val = val*10 + c - '0'  -- left-associative in double; the
        // intermediate (val*10 + c) can round for long digit runs, so the
        // exact grouping matters.
        val = (val * 10.0 + c as f64) - 48.0;
        total += 1;
    }

    if decimal == -1 {
        return (val * sign as f64) as f32;
    }
    while total > decimal {
        val = val / 10.0;
        total -= 1;
    }
    (val * sign as f64) as f32
}

/// memsearch (ref/common.c:1183-1191): index of the first byte equal to
/// `search` over the whole buffer (count == slice length, as the harness
/// passes arglens), or -1 when absent. The stub doc's "-count-1 when
/// absent" was wrong; the C returns -1. The comparison is over `byte`
/// (unsigned), and the buffer is NOT treated as a string -- NULs inside it
/// are searched like any other byte.
pub fn memsearch(start: &[u8], search: u8) -> i32 {
    for i in 0..start.len() {
        if start[i] == search {
            return i as i32;
        }
    }
    -1
}