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
    /// mirrors `sfxcache_t.stereo` (set from the sample's channel count); only
    /// read by `S_SoundList`, which is not part of the harness surface.
    #[allow(dead_code)]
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
    /// `cl.worldmodel` -- always null in the harness, so ambient sound is a
    /// no-op (kept so `S_UpdateAmbientSounds` mirrors the C guard).
    worldmodel: bool,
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
    search_dirs: Vec<String>,
    com_filesize: i32,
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
            worldmodel: false,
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
            search_dirs: Vec::new(),
            com_filesize: 0,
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
                    // the cvar name is a plain token ("volume"), not hex
                    let name = tok.next_tok()?;
                    let f = tok.tok_float()?;
                    let name = String::from_utf8_lossy(name).into_owned();
                    if self.cvar_mut(&name).is_none() {
                        eprintln!("sound harness: unknown cvar {}", name);
                        return Err(CaseErr::BadCase);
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
        self.vfiles.push(VFile { path: path.to_string(), data });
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

    /// `S_LoadSound`: load + resample the WAV for `idx` into its cache. On
    /// any failure (missing file, stereo, alloc) the cache stays `None`,
    /// matching the C returning NULL. The result is read back by callers via
    /// `known_sfx[idx].cache`.
    fn s_load_sound(&mut self, idx: usize) -> Result<(), CaseErr> {
        if self.known_sfx[idx].cache.is_some() {
            return Ok(()); // still in memory
        }
        let name = self.known_sfx[idx].name.clone();
        let mut path = b"sound/".to_vec();
        path.extend_from_slice(&name);

        // data = COM_LoadStackFile(namebuffer, stackbuf, sizeof(stackbuf));
        let (data, filesize) = match self.com_load_stack_file(&path) {
            Some(x) => x,
            None => {
                eprintln!("Couldn't load {}", String::from_utf8_lossy(&path));
                return Ok(());
            }
        };

        // info = GetWavinfo (s->name, data, com_filesize);
        let info = self.get_wavinfo(&name, &data, filesize)?;
        if info.channels != 1 {
            eprintln!("{} is a stereo sample", String::from_utf8_lossy(&name));
            return Ok(());
        }

        let stepscale = info.rate as f32 / self.sn.speed as f32;
        let mut len = (info.samples as f32 / stepscale) as i32;
        len = len.wrapping_mul(info.width).wrapping_mul(info.channels);

        // sc = Cache_Alloc (&s->cache, len + sizeof(sfxcache_t), s->name);
        let mut cache = SfxCache {
            length: info.samples,
            loopstart: info.loopstart,
            speed: info.rate,
            width: info.width,
            stereo: info.channels,
            data: vec![0u8; len.max(0) as usize],
        };

        // ResampleSfx (s, sc->speed, sc->width, data + info.dataofs);
        let ofs = info.dataofs as usize;
        let src = if ofs <= data.len() { &data[ofs..] } else { &[][..] };
        resample_sfx(
            &mut cache,
            info.rate,
            info.width,
            self.cvar_val("loadas8bit") != 0.0,
            self.sn.speed,
            src,
        );

        self.known_sfx[idx].cache = Some(cache);
        Ok(())
    }

    /// `COM_LoadStackFile` subset: find `path` in the search dirs (virtual
    /// files only) and return its bytes + size. Sets `com_filesize`.
    fn com_load_stack_file(&mut self, path: &[u8]) -> Option<(Vec<u8>, i32)> {
        let path_str = String::from_utf8_lossy(path);
        for dir in &self.search_dirs.clone() {
            let netpath = format!("{}/{}", dir, path_str);
            if let Some(idx) = self.vf_find(&netpath) {
                let data = self.vfiles[idx].data.clone();
                let len = data.len() as i32;
                self.com_filesize = len;
                return Some((data, len));
            }
        }
        None
    }

    /// `vf_find`: locate a virtual file by its absolute path ("/virtual/...").
    fn vf_find(&self, path: &str) -> Option<usize> {
        if !path.starts_with(VF_PREFIX) {
            return None;
        }
        let rel = &path[VF_PREFIX.len()..];
        self.vfiles.iter().position(|f| f.path == rel)
    }

    /// `GetWavinfo`: parse a RIFF/WAVE header. A bad loop length is a
    /// `Sys_Error` (status 3), as in the C.
    fn get_wavinfo(
        &mut self,
        name: &[u8],
        wav: &[u8],
        wavlength: i32,
    ) -> Result<WavInfo, CaseErr> {
        let mut info = WavInfo::default();
        if wav.is_empty() || wavlength <= 0 {
            return Ok(info);
        }
        let mut w = WavWalker {
            buf: wav,
            data_p: None,
            iff_end: wav.len(),
            last_chunk: 0,
            iff_data: 0,
            iff_chunk_len: 0,
        };
        w.find_chunk(b"RIFF");
        let ok = match w.data_p {
            Some(dp) => dp + 12 <= wav.len() && &wav[dp + 8..dp + 12] == b"WAVE",
            None => false,
        };
        if !ok {
            eprintln!("Missing RIFF/WAVE chunks");
            return Ok(info);
        }
        w.iff_data = w.data_p.unwrap() + 12;
        w.find_chunk(b"fmt ");
        if w.data_p.is_none() {
            eprintln!("Missing fmt chunk");
            return Ok(info);
        }
        w.data_p = Some(w.data_p.unwrap() + 8);
        let format = w.get_little_short();
        if format != 1 {
            eprintln!("Microsoft PCM format only");
            return Ok(info);
        }
        info.channels = w.get_little_short() as i32;
        info.rate = w.get_little_long();
        w.data_p = Some(w.data_p.unwrap() + 6);
        info.width = w.get_little_short() as i32 / 8;
        w.find_chunk(b"cue ");
        if w.data_p.is_some() {
            w.data_p = Some(w.data_p.unwrap() + 32);
            info.loopstart = w.get_little_long();
            w.find_next_chunk(b"LIST");
            if let Some(dp) = w.data_p {
                if dp + 32 <= wav.len() && &wav[dp + 28..dp + 32] == b"mark" {
                    w.data_p = Some(dp + 24);
                    let i = w.get_little_long();
                    info.samples = info.loopstart + i;
                }
            }
        } else {
            info.loopstart = -1;
        }
        w.find_chunk(b"data");
        if w.data_p.is_none() {
            eprintln!("Missing data chunk");
            return Ok(info);
        }
        w.data_p = Some(w.data_p.unwrap() + 4);
        let samples = w.get_little_long() / info.width;
        if info.samples != 0 {
            if samples < info.samples {
                return Err(self.sys_err(format!(
                    "Sound {} has a bad loop length",
                    String::from_utf8_lossy(name)
                )));
            }
        } else {
            info.samples = samples;
        }
        info.dataofs = w.data_p.unwrap() as i32;
        Ok(info)
    }

    /// `SND_PickChannel`: the channel index to play on, or None. Mirrors the
    /// C's [NUM_AMBIENTS, NUM_AMBIENTS+MAX_DYNAMIC_CHANNELS) scan and its
    /// override rules exactly.
    fn snd_pick_channel(&mut self, entnum: i32, entchannel: i32) -> Option<usize> {
        let mut first_to_die: i32 = -1;
        let mut life_left: i32 = 0x7fffffff;
        let end = (NUM_AMBIENTS + MAX_DYNAMIC_CHANNELS) as i32;
        let mut ch_idx = NUM_AMBIENTS as i32;
        while ch_idx < end {
            let ci = ch_idx as usize;
            if entchannel != 0
                && self.channels[ci].entnum == entnum
                && (self.channels[ci].entchannel == entchannel || entchannel == -1)
            {
                first_to_die = ch_idx;
                break;
            }
            if self.channels[ci].entnum == self.viewentity
                && entnum != self.viewentity
                && self.channels[ci].sfx.is_some()
            {
                ch_idx += 1;
                continue;
            }
            let life = self.channels[ci].end - self.paintedtime;
            if life < life_left {
                life_left = life;
                first_to_die = ch_idx;
            }
            ch_idx += 1;
        }
        if first_to_die == -1 {
            return None;
        }
        if self.channels[first_to_die as usize].sfx.is_some() {
            self.channels[first_to_die as usize].sfx = None;
        }
        Some(first_to_die as usize)
    }

    /// `SND_Spatialize`: set a channel's left/right volumes from its origin,
    /// the listener and the device channel count.
    fn snd_spatialize(&mut self, ci: usize) {
        if self.channels[ci].entnum == self.viewentity {
            let mv = self.channels[ci].master_vol;
            self.channels[ci].leftvol = mv;
            self.channels[ci].rightvol = mv;
            return;
        }
        let mut source_vec = self.vector_subtract(&self.channels[ci].origin, &self.listener_origin);
        let dist = self.vector_normalize(&mut source_vec) * self.channels[ci].dist_mult;
        let dot = self.dot_product(&self.listener_right, &source_vec);
        let (rscale, lscale) = if self.sn.channels == 1 {
            (1.0, 1.0)
        } else {
            (1.0 + dot, 1.0 - dot)
        };
        let master_vol = self.channels[ci].master_vol as f32;
        let mut rightvol = (master_vol * ((1.0 - dist) * rscale)) as i32;
        if rightvol < 0 {
            rightvol = 0;
        }
        let mut leftvol = (master_vol * ((1.0 - dist) * lscale)) as i32;
        if leftvol < 0 {
            leftvol = 0;
        }
        self.channels[ci].rightvol = rightvol;
        self.channels[ci].leftvol = leftvol;
    }

    fn s_start_sound(
        &mut self,
        entnum: i32,
        entchannel: i32,
        sfx: Option<usize>,
        origin: [f32; 3],
        fvol: f32,
        attenuation: f32,
    ) -> Result<(), CaseErr> {
        if !self.sound_started {
            return Ok(());
        }
        let sfx_idx = match sfx {
            Some(i) => i,
            None => return Ok(()),
        };
        if self.cvar_val("nosound") != 0.0 {
            return Ok(());
        }
        let vol = fvol * 255.0;
        let target = match self.snd_pick_channel(entnum, entchannel) {
            Some(t) => t,
            None => return Ok(()),
        };
        self.channels[target] = Channel::default();
        self.channels[target].origin = origin;
        self.channels[target].dist_mult = attenuation / self.clip_dist;
        self.channels[target].master_vol = vol as i32;
        self.channels[target].entnum = entnum;
        self.channels[target].entchannel = entchannel;
        self.snd_spatialize(target);
        if self.channels[target].leftvol == 0 && self.channels[target].rightvol == 0 {
            return Ok(());
        }
        self.s_load_sound(sfx_idx)?;
        let sc_len = match self.known_sfx[sfx_idx].cache.as_ref() {
            Some(c) => c.length,
            None => {
                self.channels[target].sfx = None;
                return Ok(());
            }
        };
        self.channels[target].sfx = Some(sfx_idx);
        self.channels[target].pos = 0;
        self.channels[target].end = self.paintedtime + sc_len;
        // an identical sound started this frame (pos still 0): offset by a
        // glibc-rand skip so the two do not just reinforce.
        let end_idx = (NUM_AMBIENTS + MAX_DYNAMIC_CHANNELS) as i32;
        let mut check_idx = NUM_AMBIENTS as i32;
        while check_idx < end_idx {
            let ci = check_idx as usize;
            if ci == target {
                check_idx += 1;
                continue;
            }
            if self.channels[ci].sfx == Some(sfx_idx) && self.channels[ci].pos == 0 {
                let speed_int = (0.1 * self.sn.speed as f32) as i32;
                let mut skip = if speed_int != 0 {
                    (unsafe { rand() }) % speed_int
                } else {
                    0
                };
                if skip >= self.channels[target].end {
                    skip = self.channels[target].end - 1;
                }
                self.channels[target].pos += skip;
                self.channels[target].end -= skip;
                break;
            }
            check_idx += 1;
        }
        Ok(())
    }

    fn s_static_sound(
        &mut self,
        sfx: Option<usize>,
        origin: [f32; 3],
        vol: f32,
        attenuation: f32,
    ) -> Result<(), CaseErr> {
        let sfx_idx = match sfx {
            Some(i) => i,
            None => return Ok(()),
        };
        if self.total_channels == MAX_CHANNELS as i32 {
            eprintln!("total_channels == MAX_CHANNELS");
            return Ok(());
        }
        let ss = self.total_channels as usize;
        self.total_channels += 1;
        self.s_load_sound(sfx_idx)?;
        let (sc_len, sc_loopstart) = match self.known_sfx[sfx_idx].cache.as_ref() {
            Some(c) => (c.length, c.loopstart),
            None => return Ok(()),
        };
        if sc_loopstart == -1 {
            eprintln!(
                "Sound {} not looped",
                String::from_utf8_lossy(&self.known_sfx[sfx_idx].name)
            );
            return Ok(());
        }
        self.channels[ss].sfx = Some(sfx_idx);
        self.channels[ss].origin = origin;
        self.channels[ss].master_vol = vol as i32;
        self.channels[ss].dist_mult = (attenuation / 64.0) / self.clip_dist;
        self.channels[ss].end = self.paintedtime + sc_len;
        self.snd_spatialize(ss);
        Ok(())
    }

    fn s_local_sound(&mut self, name: &[u8]) -> Result<(), CaseErr> {
        if self.cvar_val("nosound") != 0.0 {
            return Ok(());
        }
        if !self.sound_started {
            return Ok(());
        }
        let sfx = self.s_precache_sound(name)?;
        let sfx_idx = match sfx {
            Some(i) => i,
            None => {
                eprintln!(
                    "S_LocalSound: can't cache {}",
                    String::from_utf8_lossy(name)
                );
                return Ok(());
            }
        };
        self.s_start_sound(self.viewentity, -1, Some(sfx_idx), [0.0; 3], 1.0, 1.0)?;
        Ok(())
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

    /// `S_UpdateAmbientSounds`: a no-op in the harness -- `cl.worldmodel` is
    /// never set, so the C returns at its `!cl.worldmodel` guard before the
    /// (Sys_Error-ing) leaf lookup.
    fn s_update_ambient_sounds(&mut self) {
        if !self.snd_ambient {
            return;
        }
        if !self.worldmodel {
            return;
        }
    }

    fn s_update(
        &mut self,
        origin: [f32; 3],
        forward: [f32; 3],
        right: [f32; 3],
        up: [f32; 3],
    ) -> Result<(), CaseErr> {
        if !self.sound_started || self.snd_blocked > 0 {
            return Ok(());
        }
        self.listener_origin = origin;
        self.listener_forward = forward;
        self.listener_right = right;
        self.listener_up = up;
        self.s_update_ambient_sounds();

        let static_start = (MAX_DYNAMIC_CHANNELS + NUM_AMBIENTS) as usize;
        let mut combine: Option<usize> = None;
        let mut i = NUM_AMBIENTS;
        while (i as i32) < self.total_channels {
            if self.channels[i].sfx.is_none() {
                i += 1;
                continue;
            }
            self.snd_spatialize(i);
            if self.channels[i].leftvol == 0 && self.channels[i].rightvol == 0 {
                i += 1;
                continue;
            }
            if i >= static_start {
                // combine static sounds of the same sfx so e.g. five torches
                // mix as one
                if let Some(c) = combine {
                    if self.channels[c].sfx == self.channels[i].sfx {
                        self.channels[c].leftvol += self.channels[i].leftvol;
                        self.channels[c].rightvol += self.channels[i].rightvol;
                        self.channels[i].leftvol = 0;
                        self.channels[i].rightvol = 0;
                        i += 1;
                        continue;
                    }
                }
                let mut c = static_start;
                let mut j = static_start as i32;
                while j < i as i32 {
                    if self.channels[c].sfx == self.channels[i].sfx {
                        break;
                    }
                    c += 1;
                    j += 1;
                }
                combine = Some(c);
                if j == self.total_channels {
                    combine = None;
                    // fall through to the end of the loop body
                } else {
                    if c != i {
                        self.channels[c].leftvol += self.channels[i].leftvol;
                        self.channels[c].rightvol += self.channels[i].rightvol;
                        self.channels[i].leftvol = 0;
                        self.channels[i].rightvol = 0;
                    }
                    i += 1;
                    continue;
                }
            }
            i += 1;
        }
        self.s_update_()?;
        Ok(())
    }

    /// `GetSoundtime`: recompute `soundtime` from the DMA position, tracking
    /// buffer wraps in the per-case `gs_buffers`/`gs_oldsamplepos`.
    fn get_soundtime(&mut self) {
        let fullsamples = self.sn.samples / self.sn.channels;
        let samplepos = self.sn.samplepos; // SNDDMA_GetDMAPos
        if samplepos < self.gs_oldsamplepos {
            self.gs_buffers += 1; // buffer wrapped
            if self.paintedtime > 0x40000000 {
                self.gs_buffers = 0;
                self.paintedtime = fullsamples;
                let _ = self.s_stop_all_sounds(true);
            }
        }
        self.gs_oldsamplepos = samplepos;
        self.soundtime = self.gs_buffers * fullsamples + samplepos / self.sn.channels;
    }

    fn s_extra_update(&mut self) -> Result<(), CaseErr> {
        if self.cvar_val("snd_noextraupdate") != 0.0 {
            return Ok(());
        }
        self.s_update_()?;
        Ok(())
    }

    /// `S_Update_`: advance the DMA time and mix ahead of it.
    fn s_update_(&mut self) -> Result<(), CaseErr> {
        if !self.sound_started || self.snd_blocked > 0 {
            return Ok(());
        }
        self.get_soundtime();
        if self.paintedtime < self.soundtime {
            self.paintedtime = self.soundtime;
        }
        let mut endtime =
            (self.soundtime as f32 + self.cvar_val("_snd_mixahead") * self.sn.speed as f32) as u32;
        let samps = self.sn.samples >> (self.sn.channels - 1);
        if (endtime as i32) - self.soundtime > samps {
            endtime = (self.soundtime + samps) as u32;
        }
        self.s_paint_channels(endtime as i32)?;
        // SNDDMA_Submit() is a no-op in the stub.
        Ok(())
    }

    // ------------------------------------------------------------- mixer

    /// Read the `int` at index `pi` of the paint buffer viewed as an int
    /// array ([left0, right0, left1, right1, ...]).
    fn paintbuffer_int(&self, pi: usize) -> i32 {
        let pair = self.paintbuffer.get(pi / 2);
        match pair {
            Some(sp) => {
                if pi % 2 == 0 {
                    sp.left
                } else {
                    sp.right
                }
            }
            None => 0,
        }
    }

    /// Write a signed short (little-endian) at short-index `si` of the DMA
    /// buffer, clamped to [-32768, 0x7fff] by the caller.
    fn write_short(&mut self, si: usize, val: i32) {
        let off = si * 2;
        let b = (val as u16).to_le_bytes();
        if off + 1 < self.sn.buffer.len() {
            self.sn.buffer[off] = b[0];
            self.sn.buffer[off + 1] = b[1];
        }
    }

    fn s_paint_channels(&mut self, endtime: i32) -> Result<(), CaseErr> {
        while self.paintedtime < endtime {
            let mut end = endtime;
            if endtime - self.paintedtime > PAINTBUFFER_SIZE as i32 {
                end = self.paintedtime + PAINTBUFFER_SIZE as i32;
            }
            let clear_count = (end - self.paintedtime).max(0) as usize;
            let n_clear = clear_count.min(self.paintbuffer.len());
            for pb in self.paintbuffer[..n_clear].iter_mut() {
                *pb = SamplePair::default();
            }
            let mut i = 0;
            while (i as i32) < self.total_channels {
                if self.channels[i].sfx.is_none()
                    || (self.channels[i].leftvol == 0 && self.channels[i].rightvol == 0)
                {
                    i += 1;
                    continue;
                }
                let sfx_idx = self.channels[i].sfx.unwrap();
                self.s_load_sound(sfx_idx)?;
                let (sc_length, sc_loopstart, sc_width) =
                    match self.known_sfx[sfx_idx].cache.as_ref() {
                        Some(c) => (c.length, c.loopstart, c.width),
                        None => {
                            i += 1;
                            continue;
                        }
                    };
                let mut ltime = self.paintedtime;
                while ltime < end {
                    let count = if self.channels[i].end < end {
                        self.channels[i].end - ltime
                    } else {
                        end - ltime
                    };
                    if count > 0 {
                        if sc_width == 1 {
                            self.snd_paint_channel_from8(i, sfx_idx, count as usize);
                        } else {
                            self.snd_paint_channel_from16(i, sfx_idx, count as usize);
                        }
                        ltime += count;
                    }
                    if ltime >= self.channels[i].end {
                        if sc_loopstart >= 0 {
                            self.channels[i].pos = sc_loopstart;
                            self.channels[i].end = ltime + sc_length - self.channels[i].pos;
                        } else {
                            self.channels[i].sfx = None;
                            break;
                        }
                    }
                }
                i += 1;
            }
            self.s_transfer_paint_buffer(end);
            self.paintedtime = end;
        }
        Ok(())
    }

    fn snd_paint_channel_from8(&mut self, ci: usize, sfx_idx: usize, count: usize) {
        if self.channels[ci].leftvol > 255 {
            self.channels[ci].leftvol = 255;
        }
        if self.channels[ci].rightvol > 255 {
            self.channels[ci].rightvol = 255;
        }
        let lrow = (self.channels[ci].leftvol >> 3) as usize;
        let rrow = (self.channels[ci].rightvol >> 3) as usize;
        let pos = self.channels[ci].pos as usize;
        for i in 0..count {
            let b = self
                .known_sfx
                .get(sfx_idx)
                .and_then(|s| s.cache.as_ref())
                .and_then(|c| c.data.get(pos + i))
                .copied()
                .unwrap_or(0);
            let l = self.scaletable[lrow][b as usize];
            let r = self.scaletable[rrow][b as usize];
            self.paintbuffer[i].left += l;
            self.paintbuffer[i].right += r;
        }
        self.channels[ci].pos += count as i32;
    }

    fn snd_paint_channel_from16(&mut self, ci: usize, sfx_idx: usize, count: usize) {
        let leftvol = self.channels[ci].leftvol;
        let rightvol = self.channels[ci].rightvol;
        let pos = self.channels[ci].pos as usize;
        for i in 0..count {
            let p = (pos + i) * 2;
            let s = self
                .known_sfx
                .get(sfx_idx)
                .and_then(|s| s.cache.as_ref())
                .map(|c| {
                    if p + 1 < c.data.len() {
                        u16::from_le_bytes([c.data[p], c.data[p + 1]]) as i16 as i32
                    } else {
                        0
                    }
                })
                .unwrap_or(0);
            let left = (s * leftvol) >> 8;
            let right = (s * rightvol) >> 8;
            self.paintbuffer[i].left += left;
            self.paintbuffer[i].right += right;
        }
        self.channels[ci].pos += count as i32;
    }

    fn s_transfer_paint_buffer(&mut self, endtime: i32) {
        if self.sn.samplebits == 16 && self.sn.channels == 2 {
            self.s_transfer_stereo16(endtime);
            return;
        }
        let mut count = (endtime - self.paintedtime) * self.sn.channels;
        let out_mask = self.sn.samples - 1;
        let mut out_idx = (self.paintedtime * self.sn.channels) & out_mask;
        let step = 3 - self.sn.channels;
        let snd_vol = (self.cvar_val("volume") * 256.0) as i32;
        let mut p = 0i32;
        let is16 = self.sn.samplebits == 16;
        while count > 0 {
            let pv = self.paintbuffer_int(p as usize);
            let mut val = (pv * snd_vol) >> 8;
            if val > 0x7fff {
                val = 0x7fff;
            } else if val < -32768 {
                val = -32768;
            }
            if is16 {
                self.write_short(out_idx as usize, val);
            } else if (out_idx as usize) < self.sn.buffer.len() {
                self.sn.buffer[out_idx as usize] = ((val >> 8) + 128) as u8;
            }
            out_idx = (out_idx + 1) & out_mask;
            p += step;
            count -= 1;
        }
    }

    fn s_transfer_stereo16(&mut self, endtime: i32) {
        let snd_vol = (self.cvar_val("volume") * 256.0) as i32;
        let mut snd_p = 0i32;
        let mut lpaintedtime = self.paintedtime;
        let half = self.sn.samples >> 1;
        if half <= 0 {
            return;
        }
        while lpaintedtime < endtime {
            let lpos = lpaintedtime & (half - 1);
            let snd_out_base = (lpos << 1) as usize;
            let mut snd_linear_count = half - lpos;
            if lpaintedtime + snd_linear_count > endtime {
                snd_linear_count = endtime - lpaintedtime;
            }
            snd_linear_count <<= 1;
            let mut i = 0i32;
            while i < snd_linear_count {
                let pv = self.paintbuffer_int((snd_p + i) as usize);
                let mut val = (pv * snd_vol) >> 8;
                if val > 0x7fff {
                    val = 0x7fff;
                } else if val < -32768 {
                    val = -32768;
                }
                self.write_short(snd_out_base + i as usize, val);
                let pv1 = self.paintbuffer_int((snd_p + i + 1) as usize);
                let mut val1 = (pv1 * snd_vol) >> 8;
                if val1 > 0x7fff {
                    val1 = 0x7fff;
                } else if val1 < -32768 {
                    val1 = -32768;
                }
                self.write_short(snd_out_base + (i as usize) + 1, val1);
                i += 2;
            }
            snd_p += snd_linear_count;
            lpaintedtime += snd_linear_count >> 1;
        }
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

/// The RIFF chunk walker (`snd_mem.c`'s `data_p`/`iff_*`/`last_chunk`
/// globals), local to one `GetWavinfo` call -- they are re-initialised there
/// and never carry meaning between calls.
struct WavWalker<'a> {
    buf: &'a [u8],
    data_p: Option<usize>,
    iff_end: usize,
    last_chunk: usize,
    iff_data: usize,
    iff_chunk_len: i32,
}

impl<'a> WavWalker<'a> {
    fn byte(&self, p: usize) -> u8 {
        *self.buf.get(p).unwrap_or(&0)
    }

    /// `GetLittleShort`: two bytes, little-endian, as a signed short.
    fn get_little_short(&mut self) -> i16 {
        let p = self.data_p.unwrap_or(0);
        let v = u16::from_le_bytes([self.byte(p), self.byte(p + 1)]);
        self.data_p = Some(p + 2);
        v as i16
    }

    /// `GetLittleLong`: four bytes, little-endian, as a signed int.
    fn get_little_long(&mut self) -> i32 {
        let p = self.data_p.unwrap_or(0);
        let v = u32::from_le_bytes([
            self.byte(p),
            self.byte(p + 1),
            self.byte(p + 2),
            self.byte(p + 3),
        ]);
        self.data_p = Some(p + 4);
        v as i32
    }

    /// `FindNextChunk`: advance to the next chunk whose 4-byte name is
    /// `name`; on success `data_p` points at the chunk name, else `None`.
    fn find_next_chunk(&mut self, name: &[u8; 4]) {
        loop {
            let lp = self.last_chunk;
            if lp >= self.iff_end {
                self.data_p = None;
                return;
            }
            self.data_p = Some(lp + 4);
            self.iff_chunk_len = self.get_little_long();
            if self.iff_chunk_len < 0 {
                self.data_p = None;
                return;
            }
            self.data_p = Some(lp);
            let padded = ((self.iff_chunk_len + 1) & !1) as usize;
            self.last_chunk = lp + 8 + padded;
            if lp + 4 <= self.buf.len() && &self.buf[lp..lp + 4] == name {
                return;
            }
        }
    }

    /// `FindChunk`: restart the walk at `iff_data`.
    fn find_chunk(&mut self, name: &[u8; 4]) {
        self.last_chunk = self.iff_data;
        self.find_next_chunk(name);
    }
}

/// `ResampleSfx`: resample/decimate the cached sound from `inrate`/`inwidth`
/// to the device rate, in the reference's exact f32 arithmetic. `cache` is
/// the sfx's cache (modified in place); `src` is the raw WAV sample data.
fn resample_sfx(
    cache: &mut SfxCache,
    inrate: i32,
    inwidth: i32,
    loadas8bit: bool,
    shm_speed: i32,
    src: &[u8],
) {
    let stepscale = inrate as f32 / shm_speed as f32;
    let outcount = (cache.length as f32 / stepscale) as i32;
    cache.length = outcount;
    if cache.loopstart != -1 {
        cache.loopstart = (cache.loopstart as f32 / stepscale) as i32;
    }
    cache.speed = shm_speed;
    cache.width = if loadas8bit { 1 } else { inwidth };

    let byte = |i: usize| -> u8 {*src.get(i).unwrap_or(&0)};

    if stepscale == 1.0 && inwidth == 1 && cache.width == 1 {
        // fast special case: 8-bit -> 8-bit, no resampling
        for i in 0..outcount.max(0) as usize {
            cache.data[i] = ((byte(i) as i32) - 128) as i8 as u8;
        }
    } else {
        // general case: fixed-point fractional read position
        let mut samplefrac: i32 = 0;
        let fracstep = (stepscale * 256.0) as i32;
        for i in 0..outcount.max(0) as usize {
            let srcsample = samplefrac >> 8;
            samplefrac = samplefrac.wrapping_add(fracstep);
            let sample: i32 = if inwidth == 2 {
                let p = (srcsample as usize).saturating_mul(2);
                u16::from_le_bytes([byte(p), byte(p + 1)]) as i16 as i32
            } else {
                ((byte(srcsample as usize) as i32) - 128) << 8
            };
            if cache.width == 2 {
                let p = i * 2;
                let b = (sample as u16).to_le_bytes();
                if p < cache.data.len() {
                    cache.data[p] = b[0];
                }
                if p + 1 < cache.data.len() {
                    cache.data[p + 1] = b[1];
                }
            } else if i < cache.data.len() {
                cache.data[i] = (sample >> 8) as i8 as u8;
            }
        }
    }
}