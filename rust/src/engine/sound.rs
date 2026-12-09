//! `sound:scripted` parity: the Quake sound system, ported from
//! `ref/snd_dma.c` (the S_* API and channel bookkeeping), `ref/snd_mem.c`
//! (the sound cache and WAV reader) and `ref/snd_mix.c` (the scaletable and
//! the `S_PaintChannels` mixer), driven by `ref/harness/sound_harness.c`
//! against the platform layer in `ref/harness/sound_stubs.c`.
//!
//! This module is the whole port: the harness only ever calls [`run_case`],
//! and every piece of mutable state the sound system owns lives in [`State`],
//! which [`run_case`] rebuilds from scratch for each case. The reference
//! harness forks a fresh process per case (so its globals start zeroed);
//! this crate has no dependencies and cannot fork, so a fresh [`State`] per
//! case reaches the same zero-plus-init baseline.
//!
//! Float arithmetic is `f32` in the reference's exact operation order; the
//! check compiles the C with `-ffp-contract=off` (no FMA, no `-ffast-math`,
//! baseline x86-64), so single-precision results are bit-identical. The glibc
//! `rand`/`srand` the reference calls for the identical-sound skip are reached
//! through `extern "C"`: the same libc functions, in the same image, so the
//! sequence is identical by construction (a link to the C runtime Rust
//! already links, not a crate dependency).

use crate::common::strings::q_atof;
use std::io::Write;

// The glibc RNG the reference harness calls (op `seed` seeds it, S_StartSound's
// identical-sound skip draws from it); bit-identical by linking the same libc.
extern "C" {
    fn rand() -> i32;
    fn srand(seed: u32);
}

pub const MAX_SFX: usize = 512;
pub const NUM_AMBIENTS: usize = 4;
pub const MAX_DYNAMIC_CHANNELS: usize = 8;
pub const MAX_CHANNELS: usize = 128;
pub const MAX_QPATH: usize = 64;
pub const PAINTBUFFER_SIZE: usize = 512;
const VF_MAX: usize = 64;
const VF_PREFIX: &str = "/virtual/";

/// A sound cvar (the C `archive`/`server`/`next` flags are never read by the
/// ported logic, so they are not modelled).
#[derive(Clone)]
struct Cvar {
    name: &'static str,
    value: f32,
}

/// `sfx_t`: a registered sound, with its loaded cache inline (the C keeps the
/// `sfxcache_t` in a separate calloc'd block; that distinction is unobservable
/// here).
#[derive(Clone, Default)]
struct Sfx {
    /// NUL-free sound name bytes (e.g. "misc/menu1.wav"); empty = unused.
    name: Vec<u8>,
    cache: Option<SfxCache>,
}

/// `sfxcache_t`: the resampled sound data in the device format.
#[derive(Clone, Default)]
struct SfxCache {
    length: i32,
    loopstart: i32,
    speed: i32,
    width: i32,
    stereo: i32,
    data: Vec<u8>,
}

/// `channel_t`. `sfx` is an index into `State::known_sfx` (the C uses an
/// `sfx_t *`; indices avoid borrow conflicts and compare by identity exactly
/// as the pointer comparison does).
#[derive(Clone, Default)]
struct Channel {
    sfx: Option<usize>,
    leftvol: i32,
    rightvol: i32,
    end: i32,
    pos: i32,
    looping: i32,
    entnum: i32,
    entchannel: i32,
    origin: [f32; 3],
    dist_mult: f32,
    master_vol: i32,
}

/// `dma_t`: the DMA device (`sn`; `*shm` points at it once initialised).
#[derive(Clone, Default)]
struct Dma {
    gamealive: bool,
    soundalive: bool,
    splitbuffer: bool,
    channels: i32,
    samples: i32,
    submission_chunk: i32,
    samplepos: i32,
    samplebits: i32,
    speed: i32,
    buffer: Vec<u8>,
}

/// `portable_samplepair_t`.
#[derive(Clone, Copy, Default)]
struct SamplePair {
    left: i32,
    right: i32,
}

/// `wavinfo_t`.
#[derive(Clone, Copy, Default)]
struct WavInfo {
    rate: i32,
    width: i32,
    channels: i32,
    loopstart: i32,
    samples: i32,
    dataofs: i32,
}

/// A virtual file the case registered with op `sfx` (`sound_stubs.c`'s vfile).
struct VFile {
    path: String,
    data: Vec<u8>,
    pos: usize,
}

/// The RIFF chunk-walker cursor (`snd_mem.c`'s globals).
#[derive(Default)]
struct WavReader {
    data_p: Option<usize>,
    iff_end: usize,
    last_chunk: usize,
    iff_data: usize,
    iff_chunk_len: i32,
}

/// Everything the sound system owns, rebuilt per case by [`run_case`].
struct State {
    channels: Vec<Channel>,
    known_sfx: Vec<Sfx>,
    num_sfx: usize,
    total_channels: i32,
    sn: Dma,
    shm_init: bool,
    snd_initialized: bool,
    sound_started: bool,
    snd_blocked: i32,
    snd_ambient: bool,
    listener_origin: [f32; 3],
    listener_forward: [f32; 3],
    listener_right: [f32; 3],
    listener_up: [f32; 3],
    soundtime: i32,
    paintedtime: i32,
    gs_buffers: i32,
    gs_oldsamplepos: i32,
    viewentity: i32,
    cvars: Vec<Cvar>,
    hunk_used: usize,
    vfiles: Vec<VFile>,
    open_file: Option<usize>,
    search_dirs: Vec<String>,
    com_filesize: i32,
    wav: WavReader,
    paintbuffer: Vec<SamplePair>,
    scaletable: Vec<[i32; 256]>,
    clip_dist: f32,
    out: Vec<u8>,
}

/// Control-flow markers: a `Sys_Error` (status 3) or a malformed case
/// (status 4). The message for a `SysExit` is already in `State::out`.
enum CaseErr {
    SysExit,
    BadCase,
}

impl State {
    /// The fresh-process baseline.
    fn new() -> Self {
        State {
            channels: vec![Channel::default(); MAX_CHANNELS],
            known_sfx: Vec::new(),
            num_sfx: 0,
            total_channels: 0,
            sn: Dma::default(),
            shm_init: false,
            snd_initialized: false,
            sound_started: false,
            snd_blocked: 0,
            snd_ambient: true,
            listener_origin: [0.0; 3],
            listener_forward: [0.0; 3],
            listener_right: [0.0; 3],
            listener_up: [0.0; 3],
            soundtime: 0,
            paintedtime: 0,
            gs_buffers: 0,
            gs_oldsamplepos: 0,
            viewentity: 0,
            cvars: Vec::new(),
            hunk_used: 0,
            vfiles: Vec::new(),
            open_file: None,
            search_dirs: Vec::new(),
            com_filesize: 0,
            wav: WavReader::default(),
            paintbuffer: vec![SamplePair::default(); PAINTBUFFER_SIZE],
            scaletable: vec![[0i32; 256]; 32],
            clip_dist: 1000.0,
            out: Vec::new(),
        }
    }

    // ---------------------------------------------------------- inline math

    fn dot_product(&self, v1: &[f32; 3], v2: &[f32; 3]) -> f32 {
        v1[0] * v2[0] + v1[1] * v2[1] + v1[2] * v2[2]
    }

    fn vector_subtract(&self, a: &[f32; 3], b: &[f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    /// `VectorNormalize`: scale `v` to unit length, returning the original
    /// length (guarded by `if (length)`).
    fn vector_normalize(&self, v: &mut [f32; 3]) -> f32 {
        let mut length = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
        length = length.sqrt();
        if length != 0.0 {
            let ilength = 1.0 / length;
            v[0] *= ilength;
            v[1] *= ilength;
            v[2] *= ilength;
        }
        length
    }

    // ------------------------------------------------------------ platform

    /// `Sys_Error`: print the message to the case output; the caller turns
    /// the returned marker into status 3.
    fn sys_err(&mut self, msg: String) -> CaseErr {
        let _ = writeln!(self.out, "SYSEXIT: {}", msg);
        CaseErr::SysExit
    }

    fn cvar(&self, name: &str) -> Option<&Cvar> {
        self.cvars.iter().find(|c| c.name == name)
    }

    fn cvar_val(&self, name: &str) -> f32 {
        self.cvar(name).map(|c| c.value).unwrap_or(0.0)
    }

    fn register_cvars(&mut self) {
        let defs: [(&str, &str); 11] = [
            ("volume", "0.7"),
            ("bgmvolume", "1"),
            ("nosound", "0"),
            ("precache", "1"),
            ("loadas8bit", "0"),
            ("bgmbuffer", "4096"),
            ("ambient_level", "0.3"),
            ("ambient_fade", "100"),
            ("snd_noextraupdate", "0"),
            ("snd_show", "0"),
            ("_snd_mixahead", "0.1"),
        ];
        self.cvars = defs
            .iter()
            .map(|(name, string)| Cvar {
                name,
                value: q_atof(string.as_bytes()),
            })
            .collect();
    }

    // --------------------------------------------------------------- dump

    fn put_hex(out: &mut Vec<u8>, p: &[u8]) {
        if p.is_empty() {
            out.push(b'-');
            return;
        }
        for b in p {
            let _ = write!(out, "{:02x}", b);
        }
    }

    fn put_bits(out: &mut Vec<u8>, f: f32) {
        let _ = write!(out, "{:08x}", f.to_bits());
    }

    fn dump_state(&mut self) {
        let bytes = (self.sn.samples * self.sn.samplebits / 8).max(0) as usize;
        let _ = write!(
            self.out,
            "dump {} {} {} ",
            self.paintedtime, self.soundtime, self.total_channels
        );
        let n = bytes.min(self.sn.buffer.len());
        let buf = self.sn.buffer[..n].to_vec();
        Self::put_hex(&mut self.out, &buf);
        for i in 0..self.total_channels {
            let ch = self.channels[i as usize].clone();
            let _ = write!(self.out, " ch {} ", i);
            match ch.sfx {
                Some(idx) => {
                    let name = self.known_sfx[idx].name.clone();
                    Self::put_hex(&mut self.out, &name);
                }
                None => self.out.push(b'-'),
            }
            let _ = write!(
                self.out,
                " {} {} {} {} {} {} {} {} ",
                ch.leftvol, ch.rightvol, ch.end, ch.pos, ch.looping, ch.entnum,
                ch.entchannel, ch.master_vol
            );
            Self::put_bits(&mut self.out, ch.dist_mult);
            self.out.push(b' ');
            Self::put_bits(&mut self.out, ch.origin[0]);
            self.out.push(b' ');
            Self::put_bits(&mut self.out, ch.origin[1]);
            self.out.push(b' ');
            Self::put_bits(&mut self.out, ch.origin[2]);
        }
    }
}

/// Run one `sound` case (the text after the `sound` group token), appending
/// its output to `out` and returning its exit status: 0 ok, 3 `Sys_Error`,
/// 4 malformed case.
pub fn run_case(line: &str, out: &mut Vec<u8>) -> i32 {
    let mut st = State::new();
    let status = st.run(line);
    out.append(&mut st.out);
    status
}

impl State {
    fn run(&mut self, line: &str) -> i32 {
        // State::new() is the fresh-process baseline.
        self.register_cvars();
        self.search_dirs.push("/virtual".to_string());
        let mut tok = Tok {
            line: line.as_bytes(),
            cur: 0,
        };
        match self.run_ops(&mut tok) {
            Ok(()) => 0,
            Err(CaseErr::SysExit) => 3,
            Err(CaseErr::BadCase) => 4,
        }
    }

    fn run_ops(&mut self, tok: &mut Tok) -> Result<(), CaseErr> {
        loop {
            // skip leading spaces; end of line -> done
            while tok.cur < tok.line.len() && tok.line[tok.cur] == b' ' {
                tok.cur += 1;
            }
            if tok.cur >= tok.line.len() {
                return Ok(());
            }
            let op = tok.next_tok()?;
            match op {
                b"seed" => {
                    let n = tok.tok_int()?;
                    unsafe {
                        srand(n as u32);
                    }
                }
                b"set" => {
                    let name = tok.tok_name()?;
                    let f = tok.tok_float()?;
                    let name = String::from_utf8_lossy(&name).into_owned();
                    match self.cvar_mut(&name) {
                        Some(_) => {}
                        None => {
                            eprintln!("sound harness: unknown cvar {}", name);
                            return Err(CaseErr::BadCase);
                        }
                    }
                    if let Some(c) = self.cvar_mut(&name) {
                        c.value = f;
                    }
                }
                b"sfx" => {
                    let name = tok.tok_name()?;
                    let t = tok.next_tok()?;
                    if t != b"-" {
                        let path = format!("sound/{}", String::from_utf8_lossy(&name));
                        let data = tok_hex_decode(t)?;
                        if let Err(e) = self.sound_virtual_add(&path, data) {
                            return Err(e);
                        }
                    }
                }
                b"cfg" => {
                    let speed = tok.tok_int()?;
                    let bits = tok.tok_int()?;
                    let channels = tok.tok_int()?;
                    let samples = tok.tok_int()?;
                    self.cfg(speed, bits, channels, samples)?;
                }
                b"precache" => {
                    let name = tok.tok_name()?;
                    self.s_precache_sound(&name)?;
                }
                b"start" => {
                    let ent = tok.tok_int()?;
                    let chan = tok.tok_int()?;
                    let name = tok.tok_name()?;
                    let x = tok.tok_float()?;
                    let y = tok.tok_float()?;
                    let z = tok.tok_float()?;
                    let vol = tok.tok_float()?;
                    let att = tok.tok_float()?;
                    let sfx = self.s_precache_sound(&name)?;
                    self.s_start_sound(ent, chan, sfx, [x, y, z], vol, att)?;
                }
                b"static" => {
                    let name = tok.tok_name()?;
                    let x = tok.tok_float()?;
                    let y = tok.tok_float()?;
                    let z = tok.tok_float()?;
                    let vol = tok.tok_float()?;
                    let att = tok.tok_float()?;
                    let sfx = self.s_precache_sound(&name)?;
                    self.s_static_sound(sfx, [x, y, z], vol, att)?;
                }
                b"local" => {
                    let name = tok.tok_name()?;
                    self.s_local_sound(&name)?;
                }
                b"stop" => {
                    let ent = tok.tok_int()?;
                    let chan = tok.tok_int()?;
                    self.s_stop_sound(ent, chan);
                }
                b"stopall" => {
                    let clear = tok.tok_int()?;
                    self.s_stop_all_sounds(clear != 0)?;
                }
                b"clear" => {
                    self.s_clear_buffer();
                }
                b"viewentity" => {
                    self.viewentity = tok.tok_int()?;
                }
                b"block" => {
                    self.snd_blocked = tok.tok_int()?;
                }
                b"pos" => {
                    self.sn.samplepos = tok.tok_int()?;
                }
                b"update" => {
                    let mut o = [0f32; 3];
                    let mut f = [0f32; 3];
                    let mut r = [0f32; 3];
                    let mut u = [0f32; 3];
                    for v in o.iter_mut() {
                        *v = tok.tok_float()?;
                    }
                    for v in f.iter_mut() {
                        *v = tok.tok_float()?;
                    }
                    for v in r.iter_mut() {
                        *v = tok.tok_float()?;
                    }
                    for v in u.iter_mut() {
                        *v = tok.tok_float()?;
                    }
                    self.s_update(o, f, r, u)?;
                }
                b"extra" => {
                    self.s_extra_update()?;
                }
                b"dump" => {
                    self.dump_state();
                }
                other => {
                    eprintln!(
                        "sound harness: unknown op {}",
                        String::from_utf8_lossy(other)
                    );
                    return Err(CaseErr::BadCase);
                }
            }
        }
    }
}

impl State {
    fn cvar_mut(&mut self, name: &str) -> Option<&mut Cvar> {
        self.cvars.iter_mut().find(|c| c.name == name)
    }

    fn cfg(&mut self, speed: i32, bits: i32, channels: i32, samples: i32) -> Result<(), CaseErr> {
        // SNDDMA_Init (the stub) fills `sn` from the requested device config.
        self.sn.channels = channels;
        self.sn.samples = samples;
        self.sn.samplebits = bits;
        self.sn.speed = speed;
        self.sn.submission_chunk = 1;
        self.sn.samplepos = 0;
        self.sn.splitbuffer = false;
        self.sn.gamealive = true;
        self.sn.soundalive = true;
        let bytes = (samples * bits / 8).max(0) as usize;
        self.sn.buffer = vec![0u8; bytes];
        self.shm_init = true;
        self.snd_initialized = true;
        self.s_startup();
        self.snd_init_scaletable();
        // known_sfx = Hunk_AllocName(512 * sizeof(sfx_t)); num_sfx = 0.
        self.known_sfx = vec![Sfx::default(); MAX_SFX];
        self.num_sfx = 0;
        self.hunk_used = MAX_SFX * std::mem::size_of::<Sfx>();
        self.s_stop_all_sounds(true)?;
        Ok(())
    }

    fn s_startup(&mut self) {
        if !self.snd_initialized {
            return;
        }
        // fakedma is false in the harness; SNDDMA_Init already ran in cfg().
        self.sound_started = true;
    }

    fn snd_init_scaletable(&mut self) {
        for i in 0..32 {
            for j in 0..256 {
                self.scaletable[i][j] = ((j as i8) as i32) * (i as i32) * 8;
            }
        }
    }

    fn sound_virtual_add(&mut self, path: &str, data: Vec<u8>) -> Result<(), CaseErr> {
        if self.vfiles.len() == VF_MAX {
            return Err(self.sys_err("Sound_VirtualAdd: too many files".to_string()));
        }
        self.vfiles.push(VFile {
            path: path.to_string(),
            data,
            pos: 0,
        });
        Ok(())
    }

    fn s_precache_sound(&mut self, name: &[u8]) -> Result<Option<usize>, CaseErr> {
        if !self.sound_started || self.cvar_val("nosound") != 0.0 {
            return Ok(None);
        }
        let idx = self.s_find_name(name)?;
        if self.cvar_val("precache") != 0.0 {
            self.s_load_sound(idx)?;
        }
        Ok(Some(idx))
    }

    fn s_find_name(&mut self, name: &[u8]) -> Result<usize, CaseErr> {
        if name.len() >= MAX_QPATH {
            return Err(self.sys_err(format!(
                "Sound name too long: {}",
                String::from_utf8_lossy(name)
            )));
        }
        for i in 0..self.num_sfx {
            if self.known_sfx[i].name == name {
                return Ok(i);
            }
        }
        if self.num_sfx == MAX_SFX {
            return Err(self.sys_err("S_FindName: out of sfx_t".to_string()));
        }
        let i = self.num_sfx;
        self.known_sfx[i].name = name.to_vec();
        self.num_sfx += 1;
        Ok(i)
    }

    fn s_load_sound(&mut self, _idx: usize) -> Result<(), CaseErr> {
        todo!("S_LoadSound (WAV loader) -- next cycle")
    }

    fn s_start_sound(
        &mut self,
        _entnum: i32,
        _entchannel: i32,
        _sfx: Option<usize>,
        _origin: [f32; 3],
        _fvol: f32,
        _attenuation: f32,
    ) -> Result<(), CaseErr> {
        todo!("S_StartSound -- next cycle")
    }

    fn s_static_sound(
        &mut self,
        _sfx: Option<usize>,
        _origin: [f32; 3],
        _vol: f32,
        _attenuation: f32,
    ) -> Result<(), CaseErr> {
        todo!("S_StaticSound -- next cycle")
    }

    fn s_local_sound(&mut self, _name: &[u8]) -> Result<(), CaseErr> {
        todo!("S_LocalSound -- next cycle")
    }

    fn s_stop_sound(&mut self, entnum: i32, entchannel: i32) {
        for i in 0..MAX_DYNAMIC_CHANNELS {
            if self.channels[i].entnum == entnum && self.channels[i].entchannel == entchannel {
                self.channels[i].end = 0;
                self.channels[i].sfx = None;
                return;
            }
        }
    }

    fn s_stop_all_sounds(&mut self, clear: bool) -> Result<(), CaseErr> {
        if !self.sound_started {
            return Ok(());
        }
        self.total_channels = (MAX_DYNAMIC_CHANNELS + NUM_AMBIENTS) as i32;
        for i in 0..MAX_CHANNELS {
            if self.channels[i].sfx.is_some() {
                self.channels[i].sfx = None;
            }
        }
        for ch in self.channels.iter_mut() {
            *ch = Channel::default();
        }
        if clear {
            self.s_clear_buffer();
        }
        Ok(())
    }

    fn s_clear_buffer(&mut self) {
        if !self.sound_started || !self.shm_init {
            return;
        }
        let clear: u8 = if self.sn.samplebits == 8 { 0x80 } else { 0 };
        let bytes = (self.sn.samples * self.sn.samplebits / 8).max(0) as usize;
        let n = bytes.min(self.sn.buffer.len());
        for b in self.sn.buffer[..n].iter_mut() {
            *b = clear;
        }
    }

    fn s_update(
        &mut self,
        _origin: [f32; 3],
        _forward: [f32; 3],
        _right: [f32; 3],
        _up: [f32; 3],
    ) -> Result<(), CaseErr> {
        todo!("S_Update -- next cycle")
    }

    fn s_extra_update(&mut self) -> Result<(), CaseErr> {
        todo!("S_ExtraUpdate/S_Update_ -- next cycle")
    }
}

/// The tokeniser cursor over one case line.
struct Tok<'a> {
    line: &'a [u8],
    cur: usize,
}

impl<'a> Tok<'a> {
    /// `next_tok`: skip spaces and `;` tokens; return the next token, or
    /// `BadCase` if the line ends too soon (the C exits 4).
    fn next_tok(&mut self) -> Result<&'a [u8], CaseErr> {
        loop {
            while self.cur < self.line.len() && self.line[self.cur] == b' ' {
                self.cur += 1;
            }
            if self.cur >= self.line.len() {
                eprintln!("sound harness: case ends too soon");
                return Err(CaseErr::BadCase);
            }
            let start = self.cur;
            while self.cur < self.line.len() && self.line[self.cur] != b' ' {
                self.cur += 1;
            }
            let t = &self.line[start..self.cur];
            if t == b";" {
                continue;
            }
            return Ok(t);
        }
    }

    /// `tok_int`: strtol base 10 (leading sign + digits, trailing ignored).
    fn tok_int(&mut self) -> Result<i32, CaseErr> {
        let t = self.next_tok()?;
        Ok(strtol10(t))
    }

    /// `tok_float`: 8 hex digits -> IEEE-754 bit pattern -> f32.
    fn tok_float(&mut self) -> Result<f32, CaseErr> {
        let t = self.next_tok()?;
        Ok(f32::from_bits(strtoul16(t)))
    }

    /// `tok_name`: hex bytes into a name buffer (MAX_QPATH-1), "-" = empty.
    fn tok_name(&mut self) -> Result<Vec<u8>, CaseErr> {
        let t = self.next_tok()?;
        let mut out = Vec::new();
        if t == b"-" {
            return Ok(out);
        }
        let mut i = 0;
        while i + 1 < t.len() {
            if out.len() >= MAX_QPATH - 1 {
                eprintln!("sound harness: hex argument too long");
                return Err(CaseErr::BadCase);
            }
            let hi = match hex_val(t[i]) {
                Some(v) => v,
                None => {
                    eprintln!("sound harness: bad hex");
                    return Err(CaseErr::BadCase);
                }
            };
            let lo = match hex_val(t[i + 1]) {
                Some(v) => v,
                None => {
                    eprintln!("sound harness: bad hex");
                    return Err(CaseErr::BadCase);
                }
            };
            out.push((hi << 4 | lo) as u8);
            i += 2;
        }
        Ok(out)
    }
}

/// strtol base 10: optional sign + leading digits, trailing ignored.
fn strtol10(t: &[u8]) -> i32 {
    let mut i = 0;
    let mut sign: i32 = 1;
    if i < t.len() && (t[i] == b'-' || t[i] == b'+') {
        if t[i] == b'-' {
            sign = -1;
        }
        i += 1;
    }
    let mut val: i32 = 0;
    while i < t.len() && t[i].is_ascii_digit() {
        val = val.saturating_mul(10).saturating_add((t[i] - b'0') as i32);
        i += 1;
    }
    sign.wrapping_mul(val)
}

/// strtoul base 16: leading hex digits, trailing ignored.
fn strtoul16(t: &[u8]) -> u32 {
    let mut i = 0;
    let mut val: u32 = 0;
    while i < t.len() {
        match hex_val(t[i]) {
            Some(d) => val = val.wrapping_mul(16).wrapping_add(d as u32),
            None => break,
        }
        i += 1;
    }
    val
}

fn hex_val(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'a'..=b'f' => Some((c - b'a' + 10) as u32),
        b'A'..=b'F' => Some((c - b'A' + 10) as u32),
        _ => None,
    }
}

/// Decode a hex token into bytes (pairs of hex digits); "-" = empty.
fn tok_hex_decode(t: &[u8]) -> Result<Vec<u8>, CaseErr> {
    let mut out = Vec::new();
    if t == b"-" {
        return Ok(out);
    }
    let mut i = 0;
    while i + 1 < t.len() {
        let hi = match hex_val(t[i]) {
            Some(v) => v,
            None => {
                eprintln!("sound harness: bad hex");
                return Err(CaseErr::BadCase);
            }
        };
        let lo = match hex_val(t[i + 1]) {
            Some(v) => v,
            None => {
                eprintln!("sound harness: bad hex");
                return Err(CaseErr::BadCase);
            }
        };
        out.push((hi << 4 | lo) as u8);
        i += 2;
    }
    Ok(out)
}