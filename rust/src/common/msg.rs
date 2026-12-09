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
        let _ = (self, startsize);
        todo!("port SZ_Alloc")
    }

    /// SZ_Clear: cursize = 0; data keeps its bytes.
    pub fn clear(&mut self) {
        self.cursize = 0;
    }

    /// SZ_GetSpace: reserve `length` bytes at cursize and return them,
    /// growing cursize. Overflow follows the original's rules (see module
    /// docs). Returns the offset of the reserved region.
    pub fn get_space(&mut self, length: usize) -> usize {
        let _ = (self, length);
        todo!("port SZ_GetSpace")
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
    let _ = (sb, c);
    todo!("port MSG_WriteChar")
}

/// MSG_WriteByte: write one byte.
pub fn msg_write_byte(sb: &mut SizeBuf, c: i32) {
    let _ = (sb, c);
    todo!("port MSG_WriteByte")
}

/// MSG_WriteShort: write two bytes, low first.
pub fn msg_write_short(sb: &mut SizeBuf, c: i32) {
    let _ = (sb, c);
    todo!("port MSG_WriteShort")
}

/// MSG_WriteLong: write four bytes, low first.
pub fn msg_write_long(sb: &mut SizeBuf, c: i32) {
    let _ = (sb, c);
    todo!("port MSG_WriteLong")
}

/// MSG_WriteFloat: write the float's bytes in little-endian order
/// (LittleFloat on a little-endian machine is the identity).
pub fn msg_write_float(sb: &mut SizeBuf, f: f32) {
    let _ = (sb, f);
    todo!("port MSG_WriteFloat")
}

/// MSG_WriteString: write the string's bytes plus its NUL.
pub fn msg_write_string(sb: &mut SizeBuf, s: &[u8]) {
    let _ = (sb, s);
    todo!("port MSG_WriteString")
}

/// MSG_WriteCoord: MSG_WriteShort(f * 8) truncated to short.
pub fn msg_write_coord(sb: &mut SizeBuf, f: f32) {
    let _ = (sb, f);
    todo!("port MSG_WriteCoord")
}

/// MSG_WriteAngle: MSG_WriteChar(f * 360/256) truncated to char.
pub fn msg_write_angle(sb: &mut SizeBuf, f: f32) {
    let _ = (sb, f);
    todo!("port MSG_WriteAngle")
}

/// MSG_ReadChar: signed byte, -1 and badread when none left.
pub fn msg_read_char(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadChar")
}

/// MSG_ReadByte: unsigned byte, -1 and badread when none left.
pub fn msg_read_byte(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadByte")
}

/// MSG_ReadShort: two bytes low first, signed; -1 and badread when short.
pub fn msg_read_short(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadShort")
}

/// MSG_ReadLong: four bytes low first; -1 and badread when short.
pub fn msg_read_long(sb: &SizeBuf, rs: &mut ReadState) -> i32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadLong")
}

/// MSG_ReadFloat: four bytes low first, no bounds check (see module docs).
pub fn msg_read_float(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadFloat")
}

/// MSG_ReadString: bytes up to NUL or -1, at most 2047; returns them
/// without the NUL (the harness adds it).
pub fn msg_read_string(sb: &SizeBuf, rs: &mut ReadState) -> Vec<u8> {
    let _ = (sb, rs);
    todo!("port MSG_ReadString")
}

/// MSG_ReadCoord: MSG_ReadShort * (1/8).
pub fn msg_read_coord(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadCoord")
}

/// MSG_ReadAngle: MSG_ReadChar * (360/256).
pub fn msg_read_angle(sb: &SizeBuf, rs: &mut ReadState) -> f32 {
    let _ = (sb, rs);
    todo!("port MSG_ReadAngle")
}