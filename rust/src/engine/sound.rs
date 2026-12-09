//! `sound:scripted` parity: the Quake sound system, ported from
//! `ref/snd_dma.c` (the S_* API and channel bookkeeping), `ref/snd_mem.c`
//! (the sound cache and WAV reader) and `ref/snd_mix.c` (the scaletable and
//! the `S_PaintChannels` mixer), driven by `ref/harness/sound_harness.c`
//! against the platform layer in `ref/harness/sound_stubs.c`.
//!
//! This module is the whole port: the harness only ever calls [`run_case`],
//! and every piece of mutable state the sound system owns lives here so the
//! module can be reset between cases. The reference harness forks a fresh
//! process per case (so its globals start zeroed); this crate has no
//! dependencies and cannot fork, so [`run_case`] calls [`reset`] first to
//! reach the same zero-plus-init state. `cargo` builds this offline, so the
//! platform services the C stubs provide (bump hunk, calloc cache, virtual
//! files, the DMA device, the cvar table) are reimplemented here on top of
//! the standard library only.
//!
//! # Case protocol (from `ref/harness/sound_harness.c`)
//!
//! One case is one input line: `sound <op> ; <op> ; ...`. A case is a script
//! of operations separated by the token `;` (the tokenizer skips `;`). In an
//! argument, integers are decimal, floats are the 8 hex digits of their
//! IEEE-754 bit pattern, and sound names / WAV bytes are hex (`-` means the
//! empty name or no file). `run_case` receives the part of the line after the
//! `sound` group token and must:
//!
//! 1. [`reset`] every piece of state (the fresh-process equivalent),
//! 2. register the eleven sound cvars with `value = Q_atof(default string)`,
//!    exactly as `Cvar_RegisterVariable` does in `sound_stubs.c`
//!    (`volume`, `bgmvolume`, `nosound`, `precache`, `loadas8bit`, `bgmbuffer`,
//!    `ambient_level`, `ambient_fade`, `snd_noextraupdate`, `snd_show`,
//!    `_snd_mixahead`),
//! 3. add the single search directory `/virtual` (the C harness calls
//!    `COM_AddGameDirectory("/virtual")`; the sound loader reads
//!    `sound/<name>` through it),
//! 4. run the operations in order.
//!
//! # Operations
//!
//! - `seed N`            -- `srand(N)`; glibc `rand()` picks the skip when
//!                          identical sounds are started in one frame.
//! - `set NAME F`        -- set cvar `NAME`'s `value` directly to the float
//!                          with bit pattern `F` (no string parsing).
//! - `sfx NAME WAV|-`    -- the file `sound/NAME` holds these WAV bytes (hex),
//!                          or (`-`) no file at all, so lookups fail.
//! - `cfg SPEED BITS CHANNELS SAMPLES`
//!                       -- the DMA device: set `sndcfg_*`, `snd_initialized`,
//!                          then `S_Startup`, `SND_InitScaletable`, allocate
//!                          `known_sfx` (`512 * size_of::<Sfx>()` from the
//!                          hunk), `num_sfx = 0`, `S_StopAllSounds(true)`.
//! - `precache NAME`     -- `S_PrecacheSound(NAME)`.
//! - `start ENT CHAN NAME X Y Z VOL ATT`
//!                       -- `S_PrecacheSound(NAME)` then `S_StartSound`.
//! - `static NAME X Y Z VOL ATT`
//!                       -- `S_PrecacheSound(NAME)` then `S_StaticSound`.
//! - `local NAME`        -- `S_LocalSound(NAME)`.
//! - `stop ENT CHAN`     -- `S_StopSound`.
//! - `stopall CLEAR`     -- `S_StopAllSounds(CLEAR)`.
//! - `clear`             -- `S_ClearBuffer`.
//! - `viewentity N`      -- set `cl.viewentity`.
//! - `block N`           -- set `snd_blocked`.
//! - `pos N`             -- set the DMA position (`sn.samplepos`).
//! - `update <12 floats>`-- `S_Update(origin, forward, right, up)`.
//! - `extra`             -- `S_ExtraUpdate`.
//! - `dump`              -- print the state (below).
//!
//! # `dump` output (exact, no trailing newline)
//!
//! ```text
//! dump <paintedtime> <soundtime> <total_channels> <buffer-hex>
//! ```
//!
//! where `<buffer-hex>` is `sn.buffer` as the mixer left it,
//! `sn.samples * sn.samplebits / 8` bytes (a single `-` when that is zero),
//! followed by, for each channel `i` below `total_channels`:
//!
//! ```text
//!  ch <i> <sfx-name-hex|-> <leftvol> <rightvol> <end> <pos> <looping> \
//!  <entnum> <entchannel> <master_vol> <dist-mult:8hex> \
//!  <origin0:8hex> <origin1:8hex> <origin2:8hex>
//! ```
//!
//! (channel fields are decimal except the bit-pattern floats; the sfx name is
//! the raw bytes of `ch.sfx.name`, `-` when the channel has no sfx).
//!
//! # Output and status
//!
//! `run_case` appends each operation's output to `out` (only `dump` and the
//! `Sys_Error` path produce any) and returns the case's exit status: `0` on
//! success, `3` after a `Sys_Error` (which first appends `SYSEXIT: <msg>\n`),
//! `4` for a malformed case (unknown op or cvar, bad hex, case ends too soon),
//! `5` for an allocation failure. The harness prints `status <N>` for a
//! non-zero status and then the per-case newline, matching the C harness's
//! parent. An unknown operation or cvar exits `4`; `Cvar_Set`, `Sys_FileWrite`,
//! `Sys_FileOpenWrite` and `Mod_PointInLeaf` are `Sys_Error` paths the harness
//! never legitimately reaches.
//!
//! # Port surface
//!
//! Reachable from the operations above: `S_Startup`, `S_StartSound`,
//! `S_StaticSound`, `S_StopSound`, `S_StopAllSounds`, `S_ClearBuffer`,
//! `S_Update`, `S_ExtraUpdate`, `S_PrecacheSound`, `S_LocalSound`, and their
//! callees (`S_FindName`, `S_TouchSound`, `SND_PickChannel`, `SND_Spatialize`,
//! `GetSoundtime`, `S_UpdateAmbientSounds`, `S_Update_`, the `snd_mem.c`
//! cache/WAV loader, `SND_InitScaletable` and the `snd_mix.c` mixer
//! `S_PaintChannels`). `S_Init`, `S_Shutdown`, `S_SoundInfo_f`, `S_Play`,
//! `S_PlayVol`, `S_SoundList`, `S_AmbientOn/Off`, `S_StopAllSoundsC` and the
//! precache bookkeeping are never reached by the harness and are not ported.
//! The search-path / file-load helpers the loader needs (`COM_AddGameDirectory`
//! and the virtual-file-backed load) live in the unported `filesystem` module,
//! so the subset the sound loader uses is inlined here against the same
//! `sound_stubs.c` semantics.

/// Run one `sound` case (the text after the `sound` group token), appending
/// its output to `out` and returning its exit status (see the module docs).
pub fn run_case(_line: &str, _out: &mut Vec<u8>) -> i32 {
    // The fresh-process equivalent: zero every piece of state first, then
    // register the cvars and search directory and run the operations.
    reset();
    todo!()
}

/// Restore every piece of sound state to the fresh-process baseline the C
/// harness gets by forking: zeroed channels / DMA / cache / hunk / virtual
/// files / cvars / listener, before `run_case` registers the cvars and search
/// directory.
fn reset() {
    todo!()
}