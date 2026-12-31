# Notes for coding agents

Maclator runs arm64 macOS programs on Intel Macs: an interpreter, an x86-64 JIT, a cache of translated code, and an
emulation of the macOS system calls. This is a fork of
[linuxkid473/maclator](https://github.com/linuxkid473/maclator).

## Before you push

```bash
tests/linux/check.sh              # everything that can be checked without a Mac, 1-2 minutes
tests/linux/compare.py main .     # also run this if you changed the translated code: is it slower than main's?
```

Both need x86-64 Linux, which a Claude cloud session is. Run all of `check.sh`: some bugs show up only in the
self-tests, others only in the programs. [docs/CI.md](docs/CI.md) describes the checks and how to read the speed
figures.

These checks don't run any macOS code. Loading programs, system calls, threads and the translation cache are only
tested by the Mac workflow, and speed, Metal and full apps only by hand on an Intel Mac. Say in your summary what
hasn't run on a Mac.

The Mac workflow runs `tests/mac/check.sh`: everything on Apple Silicon, and on Intel what doesn't start an arm64 program.
A pass on Intel alone says nothing about system calls, threads or the translation cache.

A push to `main` or a `claude/**` branch starts the Linux and the Intel part, and cancels an earlier run of that branch that
hasn't finished. **The Apple Silicon part never starts by itself**, so after a change to macOS code, say that it hasn't
run and offer to start it. Do so only when the user agrees:

- on GitHub, free but often without a machine for an hour: the workflow "Mac" by hand, with `arm` set to `first free`;
- on CircleCI, within minutes but with few free ones: the label `run-ci` on a pull request, or the parameter `mac`.

[docs/CI.md](docs/CI.md#on-apple-silicon) has the commands.

## Where things are

| Path | What |
|---|---|
| `crates/core` | CPU state and the interpreter, no macOS code |
| `crates/maclator/src/jit` | the translator: `emit.rs` generates the code, `mod.rs` dispatches, `*selftest.rs` test both |
| `crates/maclator/src` | loader, system calls, signals, threads, translation cache (`aot.rs`), GPU |
| `crates/difftest` | the interpreter against a real arm64 CPU; needs an Apple Silicon Mac |
| `gpu`, `app` | the Metal bridge and the launcher app, both need a Mac to build |
| `tests/linux`, `tests/mac` | the checks above |
| `docs` | start with [ARCHITECTURE](docs/ARCHITECTURE.md); [DEBUGGING](docs/DEBUGGING.md) has the flags, [DEVELOPMENT](docs/DEVELOPMENT.md) the known bugs by symptom |

## Rules for changes

- **Generated code changed:** raise `TRANSLATOR_VERSION` in `aot.rs`, or old cache files run with the new program.
  An optimisation that can be turned off with `MACLATOR_JIT_...=0` also needs a bit in `flags_word()` there, and its
  name in `SWITCHES` in `check.sh`.
- **No slower code:** this fork postpones changes that make translated code slower.
  [docs/UPSTREAM.md](docs/UPSTREAM.md) lists what was left out of upstream for that reason, and why; read it before
  you bring in more.
- **New instruction in the JIT:** after `check.sh`, run `target/linux/release/maclator-linux selftest MASK:VALUE 20000`
  for its encoding (hexadecimal) and look at `native=` in the output. An instruction that falls back to the
  interpreter always matches it.
- **`jit/` uses something new from another module:** add it to `tests/linux/src/stubs.rs`.
- **Apple's files:** this repository is public. Don't commit Apple's system libraries or the dyld shared cache, and
  don't upload them from a workflow.
- **Users notice it:** add a line under "Unreleased" in [CHANGELOG.md](CHANGELOG.md).
