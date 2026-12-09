//! Port of the message-stream functions of ref/common.c (MSG_* and SZ_*).
//!
//! The C code keeps one global `net_message` sizebuf and two read-state
//! globals (msg_readcount, msg_badread). The port owns them in `SizeBuf`
//! and `ReadState`; the harness resets both between cases exactly as the
//! game does (SZ_Clear + MSG_BeginReading).
//!
//! Sharp edges that are part of the contract:
//! - SZ_GetSpace with allowoverflow=false calls Sys_Error on overflow (the
//!   generator never produces one; panic is acceptable).
//! - MSG_ReadFloat does *not* bounds-check: it reads whatever bytes follow
//!   cursize in the buffer. The buffer keeps its old content across cases
//!   (SZ_Clear only resets cursize), so an overread sees stale bytes --
//!   deterministic given the same case order, and the port must mirror it.
//! - MSG_ReadString stops at NUL, at -1, or at 2047 bytes.

/// The C `sizebuf_t`. `data` keeps its content across clears, like the
/// original's hunk-allocated buffer.
pub struct SizeBuf {
    pub data: Vec<u8>,
    pub maxsize: usize,
    pub cursize: usize,
    pub allowoverflow: bool,
    pub overflowed: bool,
}

/// The C msg_readcount / msg_badread pair.
#[derive(Default)]
pub struct ReadState {
    pub readcount: usize,
    pub badread: bool,
}

impl SizeBuf {
    /// SZ_Alloc: allocate (or resize) to `startsize`, minimum 256, zeroed.
    pub fn alloc(&mut self, startsize: usize) {
        let size = startsize.max(256);
        self.data = vec![0u8; size];
        self.maxsize = size;
        self.cursize = 0;
    }

    /// SZ_Clear: cursize = 0; data keeps its bytes.
    pub fn clear(&mut self) {
        self.cursize = 0;
    }

    /// SZ_GetSpace: reserve `length` bytes at cursize and return them,
    /// growing cursize. Overflow follows the original's rules (see module
    /// docs). Returns the offset of the reserved region.
    pub fn get_space(&mut self, length: usize) -> usize {
        if self.cursize + length > self.maxsize {
            if !self.allowoverflow {
                panic!("SZ_GetSpace: overflow without allowoverflow set");
            }
            if length > self.maxsize {
                panic!("SZ_GetSpace: {} is > full buffer size", length);
            }
            self.overflowed = true;
            self.clear();
        }
        let off = self.cursize;
        self.cursize += length;
        off
    }
}

impl ReadState {
    /// MSG_BeginReading.
    pub fn begin(&mut self) {
        self.readcount = 0;
        self.badread = false;
    }
}

/// MSG_WriteChar: range-check off (PARANOID is not defined), write one byte.
pub fn msg_write_char(sb: &mut SizeBuf, c: i32) {
    put(sb, &[c as u8]);
}

/// MSG_WriteByte: write one byte.
pub fn msg_write_byte(sb: &mut SizeBuf, c: i32) {
    put(sb, &[c as u8]);
}

/// MSG_WriteShort: write two bytes, low first.
pub fn msg_write_short(sb: &mut SizeBuf, c: i32) {
    put(sb, &(c as u16).to_le_bytes());
}

/// MSG_WriteLong: write four bytes, low first.
pub fn msg_write_long(sb: &mut SizeBuf, c: i32) {
    put(sb, &c.to_le_bytes());
}

/// MSG_WriteFloat: write the float's bytes in little-endian order
/// (LittleFloat on a little-endian machine is the identity).
pub fn msg_write_float(sb: &mut SizeBuf, f: f32) {
    put(sb, &f.to_bits().to_le_bytes());
}

/// MSG_WriteString: write the string's bytes plus its NUL.
pub fn msg_write_string(sb: &mut SizeBuf, s: &[u8]) {
    let n = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let mut bytes = s[..n].to_vec();
    bytes.push(0);
    put(sb, &bytes);
}

/// MSG_WriteCoord: MSG_WriteShort(f * 8) truncated to short.
pub fn msg_write_coord(sb: &mut SizeBuf, f: f32) {
    msg_write_short(sb, cvt_trunc_i32(f * 8.0));
}

/// MSG_WriteAngle: MSG_WriteChar(f * 360/256) truncated to char.
pub fn msg_write_angle(sb: &mut SizeBuf, f: f32) {
    let v = cvt_trunc_i32(f).wrapping_mul(256) / 360;
    msg_write_byte(sb, v & 255);
}

/// MSG_ReadChar: signed byte, -1 and badread when none left.
pub fn msg_read_char(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    if rs.readcount + 1 > sb.cursize {
        rs.badread = true;
        return -1;
    }
    let c = sb.data[rs.readcount] as i8 as i32;
    rs.readcount += 1;
    c
}

/// MSG_ReadByte: unsigned byte, -1 and badread when none left.
pub fn msg_read_byte(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    if rs.readcount + 1 > sb.cursize {
        rs.badread = true;
        return -1;
    }
    let c = sb.data[rs.readcount] as i32;
    rs.readcount += 1;
    c
}

/// MSG_ReadShort: two bytes low first, signed; -1 and badread when short.
pub fn msg_read_short(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    if rs.readcount + 2 > sb.cursize {
        rs.badread = true;
        return -1;
    }
    let d = &sb.data[rs.readcount..rs.readcount + 2];
    let c = i16::from_le_bytes([d[0], d[1]]) as i32;
    rs.readcount += 2;
    c
}

/// MSG_ReadLong: four bytes low first; -1 and badread when short.
pub fn msg_read_long(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    if rs.readcount + 4 > sb.cursize {
        rs.badread = true;
        return -1;
    }
    let d = &sb.data[rs.readcount..rs.readcount + 4];
    let c = i32::from_le_bytes([d[0], d[1], d[2], d[3]]);
    rs.readcount += 4;
    c
}

/// MSG_ReadFloat: four bytes low first, no bounds check (see module docs).
pub fn msg_read_float(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    // No bounds check, as in the original: bytes past cursize are read.
    let d = &sb.data[rs.readcount..rs.readcount + 4];
    let f = f32::from_le_bytes([d[0], d[1], d[2], d[3]]);
    rs.readcount += 4;
    f
}

/// MSG_ReadString: bytes up to NUL or -1, at most 2047; returns them
/// without the NUL (the harness adds it).
pub fn msg_read_string(sb: &SizeBuf, rs: &mut ReadState) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let c = msg_read_char(sb, rs);
        if c == -1 || c == 0 {
            break;
        }
        out.push(c as u8);
        if out.len() >= 2047 {
            break;
        }
    }
    out
}

/// MSG_ReadCoord: MSG_ReadShort * (1/8).
pub fn msg_read_coord(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    msg_read_short(sb, rs) as f32 * 0.125
}

/// MSG_ReadAngle: MSG_ReadChar * (360/256).
pub fn msg_read_angle(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    (msg_read_char(sb, rs) as f64 * (360.0 / 256.0)) as f32
}

/// Append `bytes` at the cursor; every MSG_* write goes through SZ_GetSpace.
fn put(sb: &mut SizeBuf, bytes: &[u8]) {
    let off = sb.get_space(bytes.len());
    sb.data[off..off + bytes.len()].copy_from_slice(bytes);
}

/// C `(int)f` on x86-64 (cvttss2si): NaN and out-of-range values give
/// i32::MIN instead of saturating.
fn cvt_trunc_i32(f: f32) -> i32 {
    if f.is_nan() || !(-2147483648.0..2147483648.0).contains(&f) {
        i32::MIN
    } else {
        f as i32
    }
}
