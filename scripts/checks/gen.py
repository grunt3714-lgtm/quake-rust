#!/usr/bin/env python3
"""Case generation for the parity harnesses. Deterministic: the same seed
always produces the same cases, byte for byte. Used by diff.py; the board
picks the seed per lease, so cases can't be tuned to.

Case file format (see ref/harness/common_harness.c):
    <group> <op> <hexarg>...
One line per case; all arguments are hex-encoded bytes. An empty argument
is written as "-" (a token of its own), so no argument can vanish from the
line and shift the ones after it.
"""
import math
import math
import random
import struct
import sys

# printable ASCII plus tab, plus high bytes: the C original compares string
# bytes as signed char, so high bytes behave differently from unsigned --
# the port must reproduce that
ALPHA = [c for c in range(0x20, 0x7f) if c not in b" \t"] + [0x09] + list(range(0x80, 0x100))


def rnd_bytes(r: random.Random, lo: int, hi: int) -> bytes:
    return bytes(r.randrange(256) for _ in range(r.randrange(lo, hi)))


def rnd_text(r: random.Random, lo: int, hi: int) -> bytes:
    return bytes(r.choice(ALPHA) for _ in range(r.randrange(lo, hi)))


def nul_terminated(r: random.Random, lo: int, hi: int) -> bytes:
    return rnd_text(r, lo, hi) + b"\x00"


EMPTY = "-"


def tok(p: bytes) -> str:
    """One argument token: lowercase hex, or EMPTY for a zero-length argument."""
    return p.hex() or EMPTY


def hexs(*parts: bytes) -> str:
    return " ".join(tok(p) for p in parts)


# ---------------------------------------------------------------- strings

def gen_strings(r: random.Random, n: int):
    lines = []
    for _ in range(n):
        op = r.choice([
            "memset", "memcpy", "memcmp", "strcpy_len", "strncpy", "strlen",
            "strrchr", "strcat", "strcmp", "strncmp", "strncasecmp",
            "strcasecmp", "atoi", "atof", "memsearch",
        ])
        if op == "memset":
            buf = rnd_bytes(r, 1, 200)
            fill = r.randrange(256)
            count = r.randrange(0, len(buf) * 2)
            lines.append(f"strings memset {hexs(buf, bytes([fill]), struct.pack('<H', count))}")
        elif op == "memcpy":
            ln = r.randrange(1, 200)
            dst = rnd_bytes(r, ln, ln + 1)
            src = rnd_bytes(r, ln, ln + 1)[: len(dst)]
            lines.append(f"strings memcpy {hexs(dst, src)}")
        elif op == "memcmp":
            ln = r.randrange(0, 100)
            a = rnd_bytes(r, ln, ln + 1)
            b = rnd_bytes(r, ln, ln + 1)
            # count stays inside both buffers: past the argument there is no
            # defined content for the port to see
            count = r.randrange(0, min(len(a), len(b)) + 1)
            lines.append(f"strings memcmp {hexs(a, b, struct.pack('<H', count))}")
        elif op == "strcpy_len":
            lines.append(f"strings strcpy_len {hexs(nul_terminated(r, 0, 60))}")
        elif op == "strncpy":
            src = nul_terminated(r, 0, 60)
            # count never exceeds the decoded argument bytes: Q_strncpy reads
            # exactly count bytes of src, and beyond the argument there is no
            # defined content for the port to see
            count = r.randrange(0, len(src) + 1)
            lines.append(f"strings strncpy {hexs(src, struct.pack('<H', count))}")
        elif op == "strlen":
            s = rnd_text(r, 0, 60)
            # sometimes embed a NUL early
            if r.random() < 0.3 and s:
                s = s[: r.randrange(len(s))] + b"\x00" + s
            lines.append(f"strings strlen {hexs(s)}")
        elif op == "strrchr":
            s = rnd_text(r, 0, 60) + b"\x00"
            c = bytes([r.choice(ALPHA)])
            lines.append(f"strings strrchr {hexs(s, c)}")
        elif op == "strcat":
            a = nul_terminated(r, 0, 40)
            b = nul_terminated(r, 0, 40)
            lines.append(f"strings strcat {hexs(a, b)}")
        elif op in ("strcmp", "strncasecmp", "strcasecmp", "strncmp"):
            a = rnd_text(r, 0, 40)
            if r.random() < 0.5:
                # a case/byte variant of a, so comparisons are interesting
                b = bytearray(a)
                for _ in range(r.randrange(1, 4)):
                    if b:
                        i = r.randrange(len(b))
                        b[i] = r.choice(ALPHA)
                b = bytes(b)
            else:
                b = rnd_text(r, 0, 40)
            if op in ("strncmp", "strncasecmp"):
                count = r.randrange(0, 50)
                lines.append(f"strings {op} {hexs(a, b, struct.pack('<H', count))}")
            else:
                lines.append(f"strings {op} {hexs(a, b)}")
        elif op == "atoi":
            style = r.randrange(6)
            if style == 0:
                s = str(r.randrange(-2**31, 2**31)).encode()
            elif style == 1:
                s = ("0x%X" % r.randrange(2**32)).encode()
            elif style == 2:
                s = b"'" + bytes([r.randrange(32, 127)])
            elif style == 3:
                s = rnd_text(r, 0, 10) + str(r.randrange(1000)).encode()
            elif style == 4:
                s = b"-" + b"9" * r.randrange(1, 12)
            else:
                s = str(r.randrange(-10**9, 10**9)).encode() + rnd_text(r, 0, 3)
            lines.append(f"strings atoi {hexs(s)}")
        elif op == "atof":
            style = r.randrange(5)
            if style == 0:
                s = ("%.6f" % (r.randrange(-10000, 10000) / r.randrange(1, 1000))).encode()
            elif style == 1:
                s = ("%de%d" % (r.randrange(-100, 100), r.randrange(-20, 20))).encode()
            elif style == 2:
                s = rnd_text(r, 0, 5) + b"3.25xyz"
            elif style == 3:
                s = b"-" + b"9" * r.randrange(1, 40)
            else:
                s = (".%d" % r.randrange(10**6)).encode()
            lines.append(f"strings atof {hexs(s)}")
        else:  # memsearch
            data = rnd_bytes(r, 0, 200)
            search = r.randrange(256)
            lines.append(f"strings memsearch {hexs(data, bytes([search]))}")
    return lines


# -------------------------------------------------------------- byteorder

def gen_byteorder(r: random.Random, n: int):
    lines = []
    for _ in range(n):
        op = r.choice(["shortswap", "longswap", "floatswap"])
        ln = {"shortswap": 2, "longswap": 4, "floatswap": 4}[op]
        val = rnd_bytes(r, ln, ln + 1)
        lines.append(f"byteorder {op} {val.hex()}")
    return lines


# --------------------------------------------------------------------- msg

def gen_msg(r: random.Random, n: int):
    lines = []
    for _ in range(n):
        script = []
        writes = r.randrange(1, 9)
        for _ in range(writes):
            w = r.choice(["wchar", "wbyte", "wshort", "wlong", "wfloat",
                          "wcoord", "wangle", "wstring"])
            if w == "wchar":
                script += [w, "%02x" % r.randrange(256)]
            elif w == "wbyte":
                script += [w, "%02x" % r.randrange(256)]
            elif w == "wshort":
                script += [w, "%04x" % r.randrange(2**16)]
            elif w == "wlong":
                script += [w, "%08x" % r.randrange(2**32)]
            elif w in ("wfloat", "wcoord", "wangle"):
                script += [w, "%08x" % r.randrange(2**32)]
            else:
                script += [w, nul_terminated(r, 0, 30).hex()]
        reads = r.randrange(1, 9)
        for _ in range(reads):
            script.append(r.choice(["rchar", "rbyte", "rshort", "rlong",
                                    "rfloat", "rstring", "rcoord", "rangle"]))
        # the harnesses hex-decode every token after group and op, the
        # sub-op names included
        script = [t.encode().hex() if t[0] in "wr" and t.isalpha() else t
                  for t in script]
        lines.append("msg run " + " ".join(script))
    return lines


# ------------------------------------------------------------------- parse

PARSE_CHARS = list(b"{}()'\":/ \\a.b0Z\t") + [0x0A]


def gen_parse(r: random.Random, n: int):
    lines = []
    for _ in range(n):
        op = r.choice(["com_parse", "va", "skippath", "stripext", "fileext",
                       "filebase", "defext"])
        if op == "com_parse":
            ln = r.randrange(0, 200)
            text = bytes(r.choice(PARSE_CHARS) for _ in range(ln))
            # keep tokens under the 1024 com_token buffer
            lines.append(f"parse com_parse {tok(text)}")
        elif op == "va":
            nconv = r.randrange(0, 5)
            fmt = bytearray()
            args = []
            for _ in range(nconv):
                kind = r.choice(["s", "d", "u", "o", "x", "X", "c", "i", "p"])
                width = r.choice(["", "2", "5", "8", "-6", "03"])
                if kind == "s":
                    args.append(nul_terminated(r, 0, 20))
                elif kind == "c":
                    args.append(bytes([r.randrange(32, 127)]))
                else:
                    args.append(struct.pack("<i", r.randrange(-2**31, 2**31)))
                fmt += ("%" + width + kind).encode()
                if r.random() < 0.5:
                    # '%' is filtered out of the filler: a '%' in random
                    # text creates a conversion spec neither side generated
                    # and glibc handles inconsistently (it returns -1 for
                    # some and emits them literally for others, depending on
                    # context), so the two sides could never agree. Every
                    # generated spec itself is unaffected.
                    fmt += rnd_text(r, 0, 6).replace(b"%", b"x")
            if r.random() < 0.3:
                fmt += b"%%"
            lines.append("parse va " + " ".join([tok(bytes(fmt))] + [tok(a) for a in args]))
        elif op == "defext":
            path = gen_path(r)
            ext = r.choice([b".txt", b".md2", b".pak", b".0", b".", b".cfg", b""])
            lines.append(f"parse defext {hexs(path, ext)}")
        else:
            lines.append(f"parse {op} {gen_path(r).hex()}")
    return lines


def gen_path(r: random.Random) -> bytes:
    parts = []
    for _ in range(r.randrange(1, 5)):
        part = rnd_text(r, 1, 8)
        # strip characters that would end the path early
        part = part.replace(b"/", b"x").replace(b".", b"x")
        parts.append(part)
    p = b"/".join(parts)
    if r.random() < 0.7:
        p += b"." + rnd_text(r, 1, 4).replace(b"/", b"x").replace(b".", b"x")
    return p + b"\x00"


# ---------------------------------------------------------------- filesystem

def fs_name(r: random.Random, names: list) -> bytes:
    """A file name for COM_FindFile / COM_LoadFile: one of the names in id's
    pak0.pak, a near miss of one (case, prefix, truncation), or random text
    (a miss, which the original answers with -1 / NULL)."""
    if names and r.random() < 0.6:
        base = r.choice(names)
        k = r.choice([0, 0, 0, 1, 2, 3, 4, 5, 6])
        if k == 0:
            return base
        if k == 1:
            return base.swapcase()
        if k == 2:
            return b"id1/" + base
        if k == 3:
            return b"/" + base
        if k == 4:
            return base[:-1]
        if k == 5:
            return base + b"x"
        return base[: r.randrange(len(base) + 1)] + rnd_text(r, 0, 4)
    return rnd_text(r, 0, 40)


def gen_filesystem(r: random.Random, n: int, names: list):
    # diff.py puts the pak's directory in place first (initdir) and checks
    # every name of the pak itself; these cases add misses and near misses
    lines = []
    for _ in range(n):
        name = fs_name(r, names)
        if r.random() < 0.5:
            lines.append(f"filesystem findfile {tok(name)}")
        else:
            lines.append(f"filesystem loadfile {tok(name)} {tok(bytes([r.randrange(5)]))}")
    return lines


# ------------------------------------------------------------------ models

# loads above this size are not generated (the full set is checked once, in
# order, by diff.py; a generated load repeats a file, so it stays small)
MODELS_SMALL = 20000


def gen_models(r: random.Random, n: int, names: list, small: list, lumps: list):
    """models cases: loads of pak models (small ones, repeated), near misses
    of model names (not in the search path: NULL), and lookups of gfx.wad's
    lumps (hits, by name as stored and in other case). Misses are never
    generated for the WAD: W_GetLumpinfo stops the run on a missing lump."""
    lines = []
    for _ in range(n):
        k = r.random()
        if k < 0.4 and small:
            lines.append(f"models load {r.choice(small).hex()}")
        elif k < 0.7:
            base = r.choice(names)
            miss = r.choice([base.swapcase(), base[:-1], base + b"x", b"maps/" + base])
            lines.append(f"models load {miss.hex()}")
        else:
            lump = r.choice(lumps)
            name = lump if r.random() < 0.5 else lump.upper()
            lines.append(f"models lookup {b'gfx.wad'.hex()} {name.hex()}")
    return lines


# ---------------------------------------------------------------- sound

SOUND_SPEEDS = [11025, 22050, 44100]
SOUND_SAMPLES = [1024, 2048, 4096]
SOUND_DIRS = ["misc", "weapons", "items", "player", "ambience", "zombie", "knight"]


def f32(x: float) -> str:
    """a float as the 8 hex digits of its IEEE bit pattern (the harness's form)"""
    return f"{struct.unpack('<I', struct.pack('<f', x))[0]:08x}"


def riff_chunk(cid: bytes, payload: bytes) -> bytes:
    pad = b"\0" if len(payload) % 2 else b""
    return cid + struct.pack("<I", len(payload)) + payload + pad


def wav_bytes(r: random.Random, rate: int, width: int, channels: int, nsamp: int, loop=None) -> bytes:
    """A well-formed RIFF/WAVE file: fmt, optional cue + LIST(mark) loop
    chunks, data. loop = (loopstart, looplen) in frames, or None."""
    frames = nsamp * channels
    if width == 1:
        data = bytes(r.randrange(256) for _ in range(frames))
    else:
        data = b"".join(struct.pack("<h", r.randrange(-32768, 32768)) for _ in range(frames))
    fmt = struct.pack("<HHIIHH", 1, channels, rate, rate * channels * width, channels * width, width * 8)
    body = riff_chunk(b"fmt ", fmt)
    if loop is not None:
        loopstart, looplen = loop
        # cue: count, then one point; its sample offset (+32 from the chunk) is the loop start
        cue = struct.pack("<I", 1) + struct.pack("<IIIIII", 0, 0, struct.unpack("<I", b"data")[0], 0, 0, loopstart)
        body += riff_chunk(b"cue ", cue)
        # LIST: "adtl", 12 filler bytes, the loop length at +24, "mark" at +28
        lst = b"adtl" + bytes(12) + struct.pack("<I", looplen) + b"mark"
        body += riff_chunk(b"LIST", lst)
    body += riff_chunk(b"data", data)
    return b"RIFF" + struct.pack("<I", 4 + len(body)) + b"WAVE" + body


def listener(r: random.Random) -> list:
    """the listener: origin, forward, right, up (12 floats)"""
    th = r.uniform(0.0, 6.283)
    c, s_ = math.cos(th), math.sin(th)
    return [r.uniform(-400.0, 400.0), r.uniform(-400.0, 400.0), r.uniform(-64.0, 64.0),
            c, s_, 0.0, s_, -c, 0.0, 0.0, 0.0, 1.0]


def gen_sound(r: random.Random, n: int, pak_sounds: list):
    """sound cases: a device (speed, bits, channels, buffer size), sounds
    (generated WAVs, some looped, some stereo or missing, plus id's own
    sound/*.wav from the pak), and a script of starts, static and local
    sounds, stops, listener updates, DMA positions and dumps.
    pak_sounds: [(name, wav bytes)] from the shareware pak."""
    lines = []
    for _ in range(n):
        ops = [f"seed {r.randrange(1, 1 << 31)}"]
        if r.random() < 0.5:
            ops.append(f"set volume {f32(r.choice([0.7, 1.0, r.uniform(0.0, 1.5)]))}")
        if r.random() < 0.3:
            ops.append(f"set _snd_mixahead {f32(r.uniform(0.01, 0.25))}")
        if r.random() < 0.3:
            ops.append(f"set precache {f32(float(r.randrange(2)))}")
        if r.random() < 0.2:
            ops.append(f"set loadas8bit {f32(float(r.randrange(2)))}")
        if r.random() < 0.05:
            ops.append(f"set nosound {f32(1.0)}")
        speed = r.choice(SOUND_SPEEDS)
        bits = r.choice([8, 16])
        channels = r.choice([1, 1, 1, 2])
        samples = r.choice(SOUND_SAMPLES)

        sounds = []
        for _ in range(r.randrange(1, 5)):
            name = f"{r.choice(SOUND_DIRS)}/s{r.randrange(10**6)}.wav"
            rate = r.choice([speed, speed, speed // 2, speed * 2, 8000, 16000, 11025, 44100])
            width = r.choice([1, 2])
            nsamp = r.randrange(64, 3000)
            loop = None
            if r.random() < 0.4:
                loopstart = r.randrange(0, nsamp // 4 + 1)
                loop = (loopstart, r.randrange(1, nsamp - loopstart + 1))
            chans = 2 if r.random() < 0.1 else 1
            wav = wav_bytes(r, rate, width, chans, nsamp, loop)
            sounds.append((name, wav if r.random() < 0.95 else None))
        for name, wav in r.sample(pak_sounds, min(len(pak_sounds), r.randrange(0, 3))):
            sounds.append((name, wav))
        names = [name for name, _ in sounds]
        for name, wav in sounds:
            body = "-" if wav is None else wav.hex()
            ops.append(f"sfx {name.encode().hex()} {body}")
        ops.append(f"cfg {speed} {bits} {channels} {samples}")

        pos = 0
        for _ in range(r.randrange(3, 14)):
            k = r.random()
            ent = r.randrange(0, 6)
            name = r.choice(names).encode().hex()
            origin = " ".join(f32(r.uniform(-400.0, 400.0)) for _ in range(3))
            vol = f32(r.choice([1.0, 0.0, r.uniform(0.0, 1.5)]))
            att = f32(float(r.choice([0, 1, 2, 3])))
            if k < 0.30:
                ops.append(f"start {ent} {r.choice([-1, 0, 1, 2, 3])} {name} {origin} {vol} {att}")
            elif k < 0.40:
                ops.append(f"static {name} {origin} {vol} {att}")
            elif k < 0.45:
                ops.append(f"local {name}")
            elif k < 0.50:
                ops.append(f"stop {ent} {r.choice([-1, 0, 1, 2, 3])}")
            elif k < 0.53:
                ops.append(f"stopall {r.randrange(2)}")
            elif k < 0.55:
                ops.append("clear")
            elif k < 0.58:
                ops.append(f"viewentity {r.randrange(0, 6)}")
            elif k < 0.60:
                ops.append(f"block {r.randrange(2) if r.random() < 0.3 else 0}")
            elif k < 0.63:
                ops.append(f"precache {name}")
            elif k < 0.75:
                pos = (pos + r.randrange(0, samples // 2)) % samples
                ops.append(f"pos {pos}")
            elif k < 0.90:
                ops.append("update " + " ".join(f32(v) for v in listener(r)))
            elif k < 0.93:
                ops.append("extra")
            else:
                ops.append("dump")
        # the mix: the DMA moves on, the listener is placed, and the output is dumped
        for _ in range(r.randrange(1, 3)):
            pos = (pos + r.randrange(samples // 4, samples)) % samples
            ops.append(f"pos {pos}")
            ops.append("update " + " ".join(f32(v) for v in listener(r)))
            ops.append("dump")
        lines.append("sound " + " ; ".join(ops))
    return lines


# ------------------------------------------------------------------
# engine:mathlib
#
# Floats travel as four little-endian bytes, so the interesting bit
# patterns are generated on purpose: ordinary magnitudes, both signed
# zeros, denormals, wide exponents, and random finite bit patterns.
# The generator never emits infinities or NaNs, though:
# gcc and rustc/LLVM pick different operand orders for addss/subss/
# mulss when BOTH operands are NaN (which NaN payload survives), and
# they fold invalid operations (inf*0, inf-inf) to different constant
# NaNs at compile time -- compiler codegen differences a faithful port
# cannot control. With finite inputs every generated expression has a
# determinate answer on both sides: the only NaNs that can arise are
# the single-operand kind (inf-inf from overflow, 0*inf), whose payload
# is the hardware default QNaN on both compilers, and operations with
# one NaN operand are order-independent. The ops with contract limits
# (anglemod, qlog2, gcd, floordivmod, boxplaneside signbits) draw from
# restricted pools -- see the harness header for the full list.


def rnd_f32(r: random.Random) -> bytes:
    kind = r.randrange(9)
    if kind == 0:
        v = 0.0
    elif kind == 1:
        v = -0.0
    elif kind == 2:
        v = r.uniform(-1e6, 1e6)
    elif kind == 3:
        # wide exponents, including denormals at the bottom end and
        # values large enough to overflow a product to infinity
        # (exponent capped at 126 so the value itself packs into f32)
        v = math.ldexp(r.random(), r.randrange(-50, 127))
    elif kind == 4:
        v = r.choice([1.0, -1.0, 0.5, -0.5, 2.0, -2.0,
                      3.14159265358979, -3.14159265358979])
    elif kind == 5:
        v = r.uniform(-1e30, 1e30)
    elif kind == 6:
        v = r.uniform(-1e38, 1e38)
    else:
        while True:
            bits = r.randrange(1 << 32)
            if bits & 0x7F800000 != 0x7F800000:  # finite patterns only
                break
        v = struct.unpack("<f", struct.pack("<I", bits))[0]
    return struct.pack("<f", v)


def rnd_vec(r: random.Random) -> bytes:
    return rnd_f32(r) + rnd_f32(r) + rnd_f32(r)


def gen_mathlib(r: random.Random, n: int):
    lines = []
    for _ in range(n):
        op = r.choice([
            "projectpoint", "perpendicular", "rotatepoint", "anglemod",
            "boxplaneside", "anglevectors", "vectorcompare", "vectorma",
            "dotproduct", "vectorsubtract", "vectoradd", "vectorcopy",
            "crossproduct", "length", "vectornormalize", "vectorinverse",
            "vectorscale", "qlog2", "rconcatrots", "rconcattrans",
            "floordivmod", "gcd", "invert24to16",
        ])
        if op == "projectpoint":
            lines.append(f"mathlib projectpoint {tok(rnd_vec(r))} {tok(rnd_vec(r))}")
        elif op == "perpendicular":
            lines.append(f"mathlib perpendicular {tok(rnd_vec(r))}")
        elif op == "rotatepoint":
            lines.append(
                f"mathlib rotatepoint {tok(rnd_vec(r))} {tok(rnd_vec(r))} "
                f"{tok(rnd_f32(r))}")
        elif op == "anglemod":
            # (int)(a * (65536/360.0)) must stay inside 32 bits, and the
            # C cast of NaN is undefined: no NaNs, magnitudes <= 1e7
            a = r.choice([
                r.uniform(-1e7, 1e7), r.uniform(-1e7, 1e7),
                r.uniform(-1000.0, 1000.0),
                r.choice([0.0, -0.0, 359.9, -359.9, 360.0, -360.0, 720.0,
                          1e-7, -1e-7, 1e7, -1e7]),
            ])
            lines.append(f"mathlib anglemod {tok(struct.pack('<f', a))}")
        elif op == "boxplaneside":
            # signbits 0..7 only: 8..255 call BOPS_Error -> Sys_Error
            lines.append(
                f"mathlib boxplaneside {tok(rnd_vec(r))} {tok(rnd_vec(r))} "
                f"{tok(rnd_vec(r))} {tok(rnd_f32(r))} "
                f"{tok(bytes([r.randrange(8)]))}")
        elif op == "anglevectors":
            lines.append(f"mathlib anglevectors {tok(rnd_vec(r))}")
        elif op == "vectorcompare":
            lines.append(f"mathlib vectorcompare {tok(rnd_vec(r))} {tok(rnd_vec(r))}")
        elif op == "vectorma":
            lines.append(
                f"mathlib vectorma {tok(rnd_vec(r))} {tok(rnd_f32(r))} "
                f"{tok(rnd_vec(r))}")
        elif op == "dotproduct":
            lines.append(f"mathlib dotproduct {tok(rnd_vec(r))} {tok(rnd_vec(r))}")
        elif op == "vectorsubtract":
            lines.append(f"mathlib vectorsubtract {tok(rnd_vec(r))} {tok(rnd_vec(r))}")
        elif op == "vectoradd":
            lines.append(f"mathlib vectoradd {tok(rnd_vec(r))} {tok(rnd_vec(r))}")
        elif op == "vectorcopy":
            lines.append(f"mathlib vectorcopy {tok(rnd_vec(r))}")
        elif op == "crossproduct":
            lines.append(f"mathlib crossproduct {tok(rnd_vec(r))} {tok(rnd_vec(r))}")
        elif op == "length":
            lines.append(f"mathlib length {tok(rnd_vec(r))}")
        elif op == "vectornormalize":
            lines.append(f"mathlib vectornormalize {tok(rnd_vec(r))}")
        elif op == "vectorinverse":
            lines.append(f"mathlib vectorinverse {tok(rnd_vec(r))}")
        elif op == "vectorscale":
            lines.append(f"mathlib vectorscale {tok(rnd_vec(r))} {tok(rnd_f32(r))}")
        elif op == "qlog2":
            # negatives loop forever in the C original (val >>= 1 stays
            # negative): non-negative values only
            lines.append(f"mathlib qlog2 {tok(struct.pack('<i', r.randrange(0, 1 << 31)))}")
        elif op == "rconcatrots":
            m1 = b"".join(rnd_f32(r) for _ in range(9))
            m2 = b"".join(rnd_f32(r) for _ in range(9))
            lines.append(f"mathlib rconcatrots {tok(m1)} {tok(m2)}")
        elif op == "rconcattrans":
            m1 = b"".join(rnd_f32(r) for _ in range(12))
            m2 = b"".join(rnd_f32(r) for _ in range(12))
            lines.append(f"mathlib rconcattrans {tok(m1)} {tok(m2)}")
        elif op == "floordivmod":
            # denominators > 0 (<= 0 is a Sys_Error contract violation);
            # quotients kept well inside 32 bits
            numer = r.choice([float(r.randrange(-10**6, 10**6)),
                              r.uniform(-1e6, 1e6)])
            denom = r.choice([float(r.randrange(1, 10**6)),
                              r.uniform(0.5, 1e6)])
            lines.append(
                f"mathlib floordivmod {tok(struct.pack('<d', numer))} "
                f"{tok(struct.pack('<d', denom))}")
        elif op == "gcd":
            # mixed signs can recurse forever (GCD(-3, 2) loops): both
            # non-negative
            lines.append(
                f"mathlib gcd {tok(struct.pack('<i', r.randrange(0, 1 << 31)))} "
                f"{tok(struct.pack('<i', r.randrange(0, 1 << 31)))}")
        else:  # invert24to16
            # fixed16_t is int: every value is fine (val < 256 returns
            # 0xFFFFFFFF; the divide path stays inside 24 bits)
            lines.append(f"mathlib invert24to16 {tok(struct.pack('<i', r.randrange(-2**31, 2**31)))}")
    return lines


GENERATORS = {
    "strings": gen_strings,
    "byteorder": gen_byteorder,
    "msg": gen_msg,
    "parse": gen_parse,
    "mathlib": gen_mathlib,
}


def generate(domain: str, group: str, seed: int, n: int, pak_names=()) -> list:
    r = random.Random(seed)
    if group == "filesystem":
        return gen_filesystem(r, n, list(pak_names))
    return GENERATORS[group](r, n)


if __name__ == "__main__":
    # debug: gen.py <group> <seed> <n>
    group, seed, n = sys.argv[1], int(sys.argv[2]), int(sys.argv[3])
    for line in generate("common", group, seed, n):
        print(line)