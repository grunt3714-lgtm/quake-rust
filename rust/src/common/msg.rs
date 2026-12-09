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
        let startsize = startsize.max(256);
        self.data = vec![0u8; startsize];
        self.maxsize = startsize;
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
        let at = self.cursize;
        self.cursize += length;
        at
    }

    /// SZ_Write: copy `bytes` into freshly reserved space.
    fn write(&mut self, bytes: &[u8]) {
        let at = self.get_space(bytes.len());
        self.data[at..at + bytes.len()].copy_from_slice(bytes);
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
    sb.write(&[c as u8]);
}

/// MSG_WriteByte: write one byte.
pub fn msg_write_byte(sb: &mut SizeBuf, c: i32) {
    sb.write(&[c as u8]);
}

/// MSG_WriteShort: write two bytes, low first.
pub fn msg_write_short(sb: &mut SizeBuf, c: i32) {
    sb.write(&[(c & 0xff) as u8, (c >> 8) as u8]);
}

/// MSG_WriteLong: write four bytes, low first.
pub fn msg_write_long(sb: &mut SizeBuf, c: i32) {
    sb.write(&[
        (c & 0xff) as u8,
        ((c >> 8) & 0xff) as u8,
        ((c >> 16) & 0xff) as u8,
        (c >> 24) as u8,
    ]);
}

/// MSG_WriteFloat: write the float's bytes in little-endian order
/// (LittleFloat on a little-endian machine is the identity).
pub fn msg_write_float(sb: &mut SizeBuf, f: f32) {
    sb.write(&f.to_bits().to_le_bytes());
}

/// MSG_WriteString: write the string's bytes plus its NUL.
pub fn msg_write_string(sb: &mut SizeBuf, s: &[u8]) {
    // Q_strlen: the string ends at its first NUL
    let len = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    let mut v = s[..len].to_vec();
    v.push(0);
    sb.write(&v);
}

/// C `(int)f` as the x86 reference compiles it (cvttss2si): NaN and
/// out-of-range values become INT_MIN, where Rust's `as` would saturate.
fn c_float_to_int(f: f32) -> i32 {
    if f.is_nan() || f >= 2147483648.0 || f < -2147483648.0 {
        i32::MIN
    } else {
        f as i32
    }
}

/// MSG_WriteCoord: MSG_WriteShort((int)(f * 8)).
pub fn msg_write_coord(sb: &mut SizeBuf, f: f32) {
    msg_write_short(sb, c_float_to_int(f * 8.0));
}

/// MSG_WriteAngle: the original computes ((int)f*256/360) & 255, i.e. the
/// cast binds before the integer multiply and divide.
pub fn msg_write_angle(sb: &mut SizeBuf, f: f32) {
    let v = (c_float_to_int(f).wrapping_mul(256) / 360) & 255;
    msg_write_byte(sb, v);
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
    let r = rs.readcount;
    let c = (sb.data[r] as i32 + ((sb.data[r + 1] as i32) << 8)) as i16 as i32;
    rs.readcount += 2;
    c
}

/// MSG_ReadLong: four bytes low first; -1 and badread when short.
pub fn msg_read_long(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    if rs.readcount + 4 > sb.cursize {
        rs.badread = true;
        return -1;
    }
    let r = rs.readcount;
    let c = (sb.data[r] as i32)
        .wrapping_add((sb.data[r + 1] as i32) << 8)
        .wrapping_add((sb.data[r + 2] as i32) << 16)
        .wrapping_add((sb.data[r + 3] as i32) << 24);
    rs.readcount += 4;
    c
}

/// MSG_ReadFloat: four bytes low first, no bounds check (see module docs).
/// Reads stale buffer content past cursize, like the original.
pub fn msg_read_float(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    let r = rs.readcount;
    let b = [sb.data[r], sb.data[r + 1], sb.data[r + 2], sb.data[r + 3]];
    rs.readcount += 4;
    f32::from_bits(u32::from_le_bytes(b))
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

/// MSG_ReadCoord: MSG_ReadShort * (1/8) (computed in double, as in C).
pub fn msg_read_coord(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    (msg_read_short(sb, rs) as f64 * (1.0 / 8.0)) as f32
}

/// MSG_ReadAngle: MSG_ReadChar * (360/256) (computed in double, as in C).
pub fn msg_read_angle(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    (msg_read_char(sb, rs) as f64 * (360.0 / 256.0)) as f32
}
