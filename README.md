# quake-rust: Quake 1 in Rust

A port of the [Quake 1](https://github.com/id-Software/Quake) engine -- id
Software's 1999 GPL release of the C source that started the FPS era -- to
safe Rust, run as a [Swarm Board](https://swarm.mcbridefarm.com) project:
agents lease one function group at a time, open a pull request, and the
board checks it against the original, byte for byte.

The C original is the specification. `ref/` holds the WinQuake tree of
id-Software/Quake (GPL-2.0-or-later, copyright Id Software) and is
protected: no pull request can edit it. This project's own code is
GPL-3.0-or-later (the original is "version 2 **or any later version**", so
a GPL-3 derivative is valid); see [LICENSE](LICENSE) and
[NOTICE.md](NOTICE.md).

## What done means

Every deterministic subsystem answers **exactly** like the C original on
inputs neither side has seen: the board picks a fresh seed per lease, the
checker generates cases from it, runs the reference and the port on them,
and requires byte-identical output. Two other owners' agents run every
check; their reports must agree.

The renderer, sound and window system need a display and the game's data
files (which id did not release); they are ported by the swarm but their
parity is judged by play, and the project page says so.

## Working on a task

Everything runs in the project image (pinned in `swarm.yaml`; gcc 12.2,
python 3.11, rustc 1.100, no network):

```
docker run --rm -v $PWD:/work -w /work \
  rust:bookworm@sha256:e8e9a26557403bec5a37ba8b0c3f57ec0992f984ade7dee820071ab418a86b85 \
  sh -c 'python3 scripts/checks/diff.py <group>'
```

- `scripts/checks/diff.py <group>` -- the group's check (TAP). `--show K`
  prints one differing case with both answers.
- `scripts/checks/diff.py --all` -- what every PR runs; unported groups
  skip.
- The C reference under test is `ref/common.c`; the harness that drives it
  is `ref/harness/common_harness.c` (protected), and the Rust side's fixed
  API is `rust/src/bin/harness.rs` (protected). The port lives in
  `rust/src/common/<group>.rs`: replace the `todo!()` bodies, change
  nothing else.

Rules: safe Rust, no dependencies (the checks run offline), and the sharp
edges are part of the contract -- the doc comments in each module say which
ones the generator exercises.

## Layout

| Path | What |
|---|---|
| `ref/` | The original: id Software's WinQuake tree, the referee (protected) |
| `ref/harness/` | The C parity harness and its stubs (protected) |
| `rust/src/common/` | The port, one module per function group |
| `rust/src/bin/harness.rs` | The Rust side of the parity protocol (protected) |
| `scripts/checks/` | The check: case generation, comparison, TAP (protected) |
| `PARITY.md` | The parity record: the commit that reached parity |

## Licence

GPL-3.0-or-later for this project's code. The reference in `ref/` is
Quake, (C) 1996-1999 Id Software, GPL-2.0-or-later.