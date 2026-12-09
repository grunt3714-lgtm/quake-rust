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

Everything it needs (gcc, cargo, python3) is in the pinned environment
image. Build artefacts go to build/ and are keyed by content, so reruns
are cheap.
"""
import argparse
import hashlib
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "scripts", "checks"))
import gen  # noqa: E402

GROUPS = ["strings", "byteorder", "msg", "parse"]
DOMAIN_FILES = ["ref/common.c", "ref/crc.c"]
HARNESS_FILES = ["ref/harness/common_harness.c", "ref/harness/stubs.c"]
CC_FLAGS = ["-O2", "-w", "-ffp-contract=off", "-I", "ref", "-I", "ref/harness"]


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
    with open(os.path.join(ROOT, "rust", "src", "common", group + ".rs")) as f:
        return "todo!" not in f.read()


def run(binary: str, cases: str) -> bytes:
    p = subprocess.run([binary], input=cases.encode(), capture_output=True, timeout=600)
    if p.returncode != 0:
        sys.stderr.write(p.stderr.decode(errors="replace"))
        raise SystemExit(f"{binary} exited {p.returncode}")
    return p.stdout


def check_group(group: str, seed: int, n: int, show: int, require: bool, num: int) -> bool:
    """Returns True when the group passes (or is a skip that counts)."""
    cases = "\n".join(gen.generate("common", group, seed, n)) + "\n"
    if not ported(group):
        if require:
            print(f"not ok {num} - common:{group} # group not ported yet (todo! in rust/src/common/{group}.rs)")
            return False
        print(f"ok {num} - common:{group} # SKIP not ported yet")
        return True

    build_dir = os.path.join(ROOT, "build")
    os.makedirs(build_dir, exist_ok=True)
    ref = build_ref(build_dir)
    port = build_port(build_dir)

    want = run(ref, cases)
    got = run(port, cases)
    if want == got:
        print(f"ok {num} - common:{group} # {n} cases, seed {seed}, byte-identical")
        return True

    # locate the first differing line for the report
    wl, gl = want.split(b"\n"), got.split(b"\n")
    cl = cases.split("\n")
    for i, (w, g) in enumerate(zip(wl, gl)):
        if w != g:
            print(f"not ok {num} - common:{group} # case {i+1} differs")
            print(f"# case: {cl[i][:200]}")
            print(f"#   ref: {w[:120].decode(errors='replace')}")
            print(f"#   port: {g[:120].decode(errors='replace')}")
            break
    else:
        print(f"not ok {num} - common:{group} # output lengths differ ({len(want)} vs {len(got)})")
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
    args = ap.parse_args()

    if not args.all and not args.group:
        ap.error("give a group or --all")

    # the board hands verifiers a fresh seed per lease; --seed overrides it
    seed = args.seed if args.seed is not None else int(os.environ.get("SWARM_SEED", "1"))

    groups = GROUPS if args.all else [args.group]
    print(f"1..{len(groups)}")
    ok = True
    for i, g in enumerate(groups, 1):
        passed = check_group(g, seed + i, args.n, args.show, require=not args.all, num=i)
        ok = ok and passed
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())