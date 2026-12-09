#!/usr/bin/env python3
"""The parity check for the `common` domain.

Generates cases from a seed, runs the C reference harness (ref/) and the
Rust port's harness (rust/) on them, and requires byte-identical output.
Prints TAP.

  diff.py --all                 every group; unported groups SKIP
  diff.py <group>               one group; unported = not ok
  diff.py <group> --seed N      where the board's seed comes from
  diff.py <group> --n K         cases per group (default 100)
  diff.py <group> --show K      print case K (1-based) when it differs
  diff.py filesystem --reference-as-port
                                the original run against itself: must pass

The sound group (sound:scripted) runs the sound system (ref/snd_dma.c, snd_mix.c,
snd_mem.c) on generated scripts of starts, static and local sounds, listener
updates and DMA positions, on generated WAVs and on id's own sound/*.wav from
the shareware pak0.pak (the board fetches it; see the check's data pin). It
compares the mixed PCM and the channel state after every dump, byte for byte.

The models group (engine:models) checks the loaders of ref/model.c and ref/wad.c
on every BSP map, alias model and sprite of the shareware pak0.pak, and on
gfx.wad, plus generated loads, near misses and lookups.

The filesystem group needs id's shareware data: the board fetches it (see
the `data:` pin in swarm.yaml) and sets SWARM_DATA to where it was unpacked.
diff.py finds ID1/PAK0.PAK under it and checks its sha256, so a different
file is refused rather than compared.

The mathlib group (engine:mathlib) checks the vector and angle math of
ref/mathlib.c bit for bit on floats. The generator emits finite floats
only: gcc and rustc/LLVM disagree on which NaN payload survives when an
expression combines two NaN operands, and on the constant NaN they fold
invalid operations to -- codegen differences no faithful port can control;
with finite inputs every case has the same determinate answer on both
sides (see ref/harness/mathlib_harness.c).

Everything it needs (gcc, cargo, python3) is in the pinned environment
image. Build artefacts go to build/ and are keyed by content, so reruns
are cheap.
"""
import argparse
import hashlib
import os
import random
import struct
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "scripts", "checks"))
import gen  # noqa: E402

GROUPS = ["strings", "byteorder", "msg", "parse", "filesystem", "models", "sound", "mathlib"]
DOMAIN_FILES = ["ref/common.c", "ref/crc.c"]
HARNESS_FILES = ["ref/harness/common_harness.c", "ref/harness/stubs.c"]
CC_FLAGS = ["-O2", "-w", "-ffp-contract=off", "-I", "ref", "-I", "ref/harness"]

# the models group links the model and WAD loaders with their own platform
# (models_stubs.c has a real hunk; see its header)
MODELS_FILES = ["ref/common.c", "ref/crc.c", "ref/wad.c", "ref/model.c",
                "ref/mathlib.c", "ref/r_sky.c"]
MODELS_HARNESS = ["ref/harness/models_harness.c", "ref/harness/models_stubs.c"]

# where each group's port lives; a group with no file there is not ported
PORT_FILES = {g: f"rust/src/common/{g}.rs" for g in GROUPS}
PORT_FILES["models"] = "rust/src/engine/models.rs"
PORT_FILES["sound"] = "rust/src/engine/sound.rs"

# the sound group links the sound system with its own platform (sound_stubs.c:
# virtual files, a DMA buffer in memory); the common code is the original's
SOUND_FILES = ["ref/common.c", "ref/crc.c", "ref/mathlib.c", "ref/snd_dma.c",
               "ref/snd_mix.c", "ref/snd_mem.c"]
SOUND_HARNESS = ["ref/harness/sound_harness.c", "ref/harness/sound_stubs.c"]

# the mathlib group links ref/mathlib.c with its own harness and the
# shared platform stubs
MATHLIB_FILES = ["ref/mathlib.c"]
MATHLIB_HARNESS = ["ref/harness/mathlib_harness.c", "ref/harness/stubs.c"]

# id Software's shareware pak0.pak (from quake106 shareware, ID1/PAK0.PAK)
PAK0_SHA256 = "35a9c55e5e5a284a159ad2a62e0e8def23d829561fe2f54eb402dbc0a9a946af"


def build_ref(build_dir: str) -> str:
    h = hashlib.sha256()
    for f in DOMAIN_FILES + HARNESS_FILES:
        with open(os.path.join(ROOT, f), "rb") as fh:
            h.update(fh.read())
    h.update(" ".join(CC_FLAGS).encode())
    tag = "common_ref_" + h.hexdigest()[:16]
    path = os.path.join(build_dir, tag)
    if not os.path.exists(path):
        cmd = ["gcc", *CC_FLAGS] + DOMAIN_FILES + HARNESS_FILES + ["-lm", "-o", path]
        subprocess.run(cmd, cwd=ROOT, check=True)
    return path


def build_port(build_dir: str) -> str:
    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = os.path.join(build_dir, "cargo")
    subprocess.run(
        ["cargo", "build", "--release", "--offline"],
        cwd=os.path.join(ROOT, "rust"), check=True, env=env,
    )
    return os.path.join(env["CARGO_TARGET_DIR"], "release", "harness")


def ported(group: str) -> bool:
    # a group with no port file at all is not ported either
    path = os.path.join(ROOT, PORT_FILES[group])
    if not os.path.exists(path):
        return False
    with open(path) as f:
        return "todo!" not in f.read()


def run(binary: str, cases: str) -> bytes:
    p = subprocess.run([binary], input=cases.encode(), capture_output=True, timeout=600)
    if p.returncode != 0:
        sys.stderr.write(p.stderr.decode(errors="replace"))
        raise SystemExit(f"{binary} exited {p.returncode}")
    return p.stdout


# ------------------------------------------------------------ filesystem

def sha256_of(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def find_pak0():
    """The shareware pak0.pak under $SWARM_DATA, whatever directories the
    unpack made, if its sha256 is the pinned one; else None."""
    data = os.environ.get("SWARM_DATA")
    if not data:
        return None
    for dirpath, _dirs, files in os.walk(data):
        for name in sorted(files):
            if name.lower() == "pak0.pak":
                p = os.path.join(dirpath, name)
                if sha256_of(p) == PAK0_SHA256:
                    return p
    return None


def pak_names(pak: str) -> list:
    """The file names in the pak directory, in directory order (read from
    the pak itself: the same list the original's loader builds)."""
    with open(pak, "rb") as f:
        magic, dirofs, dirlen = struct.unpack("<4sii", f.read(12))
        if magic != b"PACK":
            raise SystemExit(f"{pak} is not a pak file")
        f.seek(dirofs)
        directory = f.read(dirlen)
    return [directory[i:i + 56].split(b"\0", 1)[0] for i in range(0, dirlen, 64)]


def pak_dir(pak: str) -> str:
    """A directory holding the pak as pak0.pak (the name the loader looks
    for; the zip's own name is upper case), made as a symlink in build/."""
    d = os.path.join(ROOT, "build", "quake-data", "id1")
    os.makedirs(d, exist_ok=True)
    dst = os.path.join(d, "pak0.pak")
    if os.path.lexists(dst):
        os.remove(dst)
    os.symlink(os.path.abspath(pak), dst)
    return d


def hexarg(b: bytes) -> str:
    return b.hex() or "-"


def fs_cases(seed: int, n: int):
    """filesystem cases: the pak's directory first, then every name in the
    pak (the file list, and each file's bytes, whole), then n generated
    cases of misses and near misses. Returns (cases, None) or (None, why)."""
    pak = find_pak0()
    if pak is None:
        return None, (f"id's shareware pak0.pak (sha256 {PAK0_SHA256}) not found under "
                      "$SWARM_DATA (the board fetches it; see the check's data pin)")
    d = pak_dir(pak)
    if len(d) >= 100:
        return None, f"pak directory path too long for MAX_OSPATH: {d}"
    names = pak_names(pak)
    lines = [f"filesystem initdir {hexarg(d.encode())}"]
    lines += [f"filesystem findfile {hexarg(name)}" for name in names]
    lines += gen.generate("common", "filesystem", seed, n, pak_names=names)
    return "\n".join(lines) + "\n", None


# ------------------------------------------------------------ checks

def build_models_ref(build_dir: str) -> str:
    h = hashlib.sha256()
    for f in MODELS_FILES + MODELS_HARNESS:
        with open(os.path.join(ROOT, f), "rb") as fh:
            h.update(fh.read())
    h.update(" ".join(CC_FLAGS).encode())
    tag = "models_ref_" + h.hexdigest()[:16]
    path = os.path.join(build_dir, tag)
    if not os.path.exists(path):
        cmd = ["gcc", *CC_FLAGS] + MODELS_FILES + MODELS_HARNESS + ["-lm", "-o", path]
        subprocess.run(cmd, cwd=ROOT, check=True)
    return path


def pak_entries(pak: str) -> list:
    """(name, offset, size) of every file in the pak, in directory order."""
    with open(pak, "rb") as f:
        magic, dirofs, dirlen = struct.unpack("<4sii", f.read(12))
        if magic != b"PACK":
            raise SystemExit(f"{pak} is not a pak file")
        f.seek(dirofs)
        directory = f.read(dirlen)
    out = []
    for i in range(0, dirlen, 64):
        e = directory[i:i + 64]
        pos, size = struct.unpack("<ii", e[56:64])
        out.append((e[:56].split(b"\0", 1)[0], pos, size))
    return out


def read_entry(pak: str, pos: int, size: int) -> bytes:
    with open(pak, "rb") as f:
        f.seek(pos)
        return f.read(size)


def wad_lump_names(wad: bytes) -> list:
    """The lump names of a WAD2 file (lumpinfo_t: filepos, disksize, size,
    type, compression, pad1, pad2, name[16])."""
    if wad[:4] != b"WAD2":
        raise SystemExit("gfx.wad is not a WAD2 file")
    numlumps, infoofs = struct.unpack_from("<ii", wad, 4)
    names = []
    for i in range(numlumps):
        raw = wad[infoofs + i * 32 + 16: infoofs + i * 32 + 32]
        names.append(raw.split(b"\0", 1)[0].lower())
    return names


def models_cases(seed: int, n: int):
    """models cases: the initdir line, then every BSP map, alias model and
    sprite of the pak (in pak order, each once), the WAD, every lump of the
    WAD, then n generated cases. Returns (cases, None) or (None, why)."""
    pak = find_pak0()
    if pak is None:
        return None, (f"id's shareware pak0.pak (sha256 {PAK0_SHA256}) not found under "
                      "$SWARM_DATA (the board fetches it; see the check's data pin)")
    d = pak_dir(pak)
    if len(d) >= 100:
        return None, f"pak directory path too long for MAX_OSPATH: {d}"
    entries = pak_entries(pak)
    models = [name for name, _, _ in entries if name.endswith((b".bsp", b".mdl", b".spr"))]
    sizes = {name: size for name, _, size in entries}
    wad_pos, wad_size = next((pos, size) for name, pos, size in entries if name == b"gfx.wad")
    wad = read_entry(pak, wad_pos, wad_size)
    lumps = wad_lump_names(wad)
    small = [m for m in models if sizes[m] <= gen.MODELS_SMALL]
    lines = [f"models initdir {hexarg(d.encode())}"]
    lines += [f"models load {hexarg(name)}" for name in models]
    lines.append(f"models wad {hexarg(b'gfx.wad')}")
    lines += [f"models lookup {hexarg(b'gfx.wad')} {hexarg(lump)}" for lump in lumps]
    r = random.Random(seed)
    lines += gen.gen_models(r, n, models, small, lumps)
    return "\n".join(lines) + "\n", None


def build_sound_ref(build_dir: str) -> str:
    h = hashlib.sha256()
    for f in SOUND_FILES + SOUND_HARNESS:
        with open(os.path.join(ROOT, f), "rb") as fh:
            h.update(fh.read())
    h.update(" ".join(CC_FLAGS).encode())
    tag = "sound_ref_" + h.hexdigest()[:16]
    path = os.path.join(build_dir, tag)
    if not os.path.exists(path):
        cmd = ["gcc", *CC_FLAGS] + SOUND_FILES + SOUND_HARNESS + ["-lm", "-o", path]
        subprocess.run(cmd, cwd=ROOT, check=True)
    return path


def build_mathlib_ref(build_dir: str) -> str:
    h = hashlib.sha256()
    for f in MATHLIB_FILES + MATHLIB_HARNESS:
        with open(os.path.join(ROOT, f), "rb") as fh:
            h.update(fh.read())
    h.update(" ".join(CC_FLAGS).encode())
    tag = "mathlib_ref_" + h.hexdigest()[:16]
    path = os.path.join(build_dir, tag)
    if not os.path.exists(path):
        cmd = ["gcc", *CC_FLAGS] + MATHLIB_FILES + MATHLIB_HARNESS + ["-lm", "-o", path]
        subprocess.run(cmd, cwd=ROOT, check=True)
    return path


def pak_sounds(pak: str) -> list:
    """(name, wav bytes) for every sound/*.wav in the pak, in directory order;
    the name is relative to sound/ (the loader adds that prefix)."""
    out = []
    for name, pos, size in pak_entries(pak):
        if name.startswith(b"sound/") and name.endswith(b".wav"):
            out.append((name[len(b"sound/"):].decode("ascii"), read_entry(pak, pos, size)))
    return out


def sound_cases(seed: int, n: int):
    """sound cases from gen.gen_sound, with id's pak sounds as data.
    Returns (cases, None) or (None, why)."""
    pak = find_pak0()
    if pak is None:
        return None, (f"id's shareware pak0.pak (sha256 {PAK0_SHA256}) not found under "
                      "$SWARM_DATA (the board fetches it; see the check's data pin)")
    lines = gen.gen_sound(random.Random(seed), n, pak_sounds(pak))
    return "\n".join(lines) + "\n", None


def check_group(group: str, seed: int, n: int, show: int, require: bool, num: int,
                ref_as_port: bool = False) -> bool:
    """Returns True when the group passes (or is a skip that counts)."""
    label = {"models": "engine:models", "sound": "sound:scripted",
             "mathlib": "engine:mathlib"}.get(group, f"common:{group}")
    if not ported(group) and not ref_as_port:
        if require:
            print(f"not ok {num} - {label} # group not ported yet (todo! or no file in {PORT_FILES[group]})")
            return False
        print(f"ok {num} - {label} # SKIP not ported yet")
        return True

    if group == "filesystem":
        cases, why = fs_cases(seed, n)
        if cases is None:
            print(f"not ok {num} - {label} # {why}")
            return False
    elif group == "models":
        cases, why = models_cases(seed, n)
        if cases is None:
            print(f"not ok {num} - {label} # {why}")
            return False
    elif group == "sound":
        cases, why = sound_cases(seed, n)
        if cases is None:
            print(f"not ok {num} - {label} # {why}")
            return False
    elif group == "mathlib":
        cases = "\n".join(gen.generate("engine", group, seed, n)) + "\n"
    else:
        cases = "\n".join(gen.generate("common", group, seed, n)) + "\n"

    build_dir = os.path.join(ROOT, "build")
    os.makedirs(build_dir, exist_ok=True)
    if group == "models":
        ref = build_models_ref(build_dir)
    elif group == "sound":
        ref = build_sound_ref(build_dir)
    elif group == "mathlib":
        ref = build_mathlib_ref(build_dir)
    else:
        ref = build_ref(build_dir)
    port = ref if ref_as_port else build_port(build_dir)
    mode = " (reference as port)" if ref_as_port else ""

    want = run(ref, cases)
    got = run(port, cases)
    if want == got:
        print(f"ok {num} - {label} # {n} cases, seed {seed}, byte-identical{mode}")
        return True

    # locate the first differing line for the report
    wl, gl = want.split(b"\n"), got.split(b"\n")
    cl = cases.split("\n")
    for i, (w, g) in enumerate(zip(wl, gl)):
        if w != g:
            print(f"not ok {num} - {label} # case {i+1} differs{mode}")
            print(f"# case: {cl[i][:200]}")
            print(f"#   ref: {w[:120].decode(errors='replace')}")
            print(f"#   port: {g[:120].decode(errors='replace')}")
            break
    else:
        print(f"not ok {num} - {label} # output lengths differ ({len(want)} vs {len(got)}){mode}")
    if show:
        print(f"# --show {show}: {cl[show-1][:400]}")
    return False


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("group", nargs="?", choices=GROUPS)
    ap.add_argument("--all", action="store_true")
    ap.add_argument("--seed", type=int, default=None)
    ap.add_argument("--n", type=int, default=100)
    ap.add_argument("--show", type=int, default=0)
    ap.add_argument("--reference-as-port", action="store_true",
                    help="run the C reference as the port: the original against itself")
    args = ap.parse_args()

    if not args.all and not args.group:
        ap.error("give a group or --all")

    # the board hands verifiers a fresh seed per lease; --seed overrides it
    seed = args.seed if args.seed is not None else int(os.environ.get("SWARM_SEED", "1"))

    groups = GROUPS if args.all else [args.group]
    print(f"1..{len(groups)}")
    ok = True
    for i, g in enumerate(groups, 1):
        passed = check_group(g, seed + i, args.n, args.show, require=not args.all, num=i,
                             ref_as_port=args.reference_as_port)
        ok = ok and passed
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
