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


# ------------------------------------------------------------------ mathlib

# the argument layout of each op is in ref/harness/mathlib_harness.c
MATHLIB_OPS = ["dot", "length", "normalize", "inverse", "scale", "ma", "add", "sub",
               "cross", "compare", "anglemod", "angvec", "perp", "proj", "rotate",
               "concatrot", "concattr", "boxonplane", "log2", "gcd", "inv24", "fdivmod"]


def mfl(r: random.Random) -> float:
    """A finite float the engine's math sees, rounded to float32. No NaN or
    infinity: the original's answers there are not a contract."""
    k = r.random()
    if k < 0.05:
        x = r.choice([0.0, -0.0])
    elif k < 0.15:
        x = float(r.randint(-8, 8))
    elif k < 0.55:
        x = r.uniform(-1000.0, 1000.0)
    elif k < 0.65:
        x = r.uniform(-1e-3, 1e-3)
    elif k < 0.90:
        x = math.copysign(10 ** r.uniform(-6, 6), r.random() - 0.5)
    else:
        x = r.choice([0.5, -0.5, 1.0, -1.0, 45.0, 90.0, -90.0, 180.0, -180.0, 360.0])
    return struct.unpack("<f", struct.pack("<f", x))[0]


def mvec(r: random.Random) -> list:
    return [mfl(r) for _ in range(3)]


def mnonzero(r: random.Random) -> list:
    """a vector that is not zero (a normal or a direction the math divides by)"""
    v = mvec(r)
    if all(c == 0.0 for c in v):
        v[r.randrange(3)] = 1.0
    return v


def mp(*parts) -> str:
    """the hex tokens for floats (4 bytes), ints (4 bytes) and bytes, all little
    endian, as ref/harness/mathlib_harness.c reads them"""
    out = []
    for p in parts:
        if isinstance(p, float):
            out.append(struct.pack("<f", p).hex())
        elif isinstance(p, list):
            out.extend(struct.pack("<f", c).hex() for c in p)
        else:
            out.append(struct.pack("<i", p).hex())
    return " ".join(out)


def gen_mathlib(r: random.Random, n: int):
    lines = []
    for _ in range(n):
        op = r.choice(MATHLIB_OPS)
        if op in ("dot", "cross", "add", "sub", "compare"):
            args = mp(mvec(r), mvec(r))
        elif op == "proj":
            args = mp(mvec(r), mnonzero(r))
        elif op == "length" or op == "normalize" or op == "inverse" or op == "perp":
            args = mp(mvec(r))
        elif op == "scale":
            args = mp(mvec(r), mfl(r))
        elif op == "ma":
            args = mp(mvec(r), mfl(r), mvec(r))
        elif op == "anglemod":
            args = mp(mfl(r))
        elif op == "angvec":
            args = mp(mvec(r))
        elif op == "rotate":
            args = mp(mnonzero(r), mvec(r), mfl(r))
        elif op == "concatrot":
            args = mp([mfl(r) for _ in range(18)])
        elif op == "concattr":
            args = mp([mfl(r) for _ in range(24)])
        elif op == "boxonplane":
            mins = mvec(r)
            maxs = [m + abs(mfl(r)) for m in mins]
            typ = r.randrange(6)
            if typ < 3:
                normal = [0.0, 0.0, 0.0]
                normal[typ] = r.choice([1.0, -1.0])
            else:
                normal = mnonzero(r)
            signbits = sum(1 << j for j in range(3) if normal[j] < 0)
            dist = mfl(r)
            args = (mp(mins, maxs, dist, normal)
                    + " " + struct.pack("<I", typ).hex()[:2]
                    + " " + struct.pack("<I", signbits).hex()[:2])
        elif op == "log2":
            args = mp(r.randrange(0, 2 ** 31) if r.random() < 0.7 else r.randrange(0, 64))
        elif op == "gcd":
            args = mp(r.randrange(0, 100000), r.randrange(0, 100000))
        elif op == "inv24":
            # 0..255 answer 0xffffffff; above 512 the 16.16 result fits an int.
            # Half the cases sit where 2^40/val is just below a half-integer, so
            # the +0.5 rounding is tested at its boundary, not only at random.
            if r.random() < 0.3:
                v = r.randrange(0, 256)
            elif r.random() < 0.5:
                v = r.randrange(600, 2 ** 31)
            else:
                v = r.randrange(600, 2 ** 31)
                while not (0.495 <= (2 ** 40 / v) % 1.0 < 0.505):
                    v = r.randrange(600, 2 ** 31)
            args = mp(v)
        elif op == "fdivmod":
            numer = float(r.randint(-10 ** 9, 10 ** 9))
            denom = float(r.randint(1, 10 ** 6))
            args = " ".join([struct.pack("<d", numer).hex(), struct.pack("<d", denom).hex()])
        lines.append(f"mathlib {op} {args}")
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