# What this fork took from upstream, and what it postponed

Upstream is [linuxkid473/maclator](https://github.com/linuxkid473/maclator). This page covers its changes between
`7a65c4a`, where this fork branched off, and `2d2f5b3`. The rule was: take what fixes or speeds something up, and
postpone what makes translated code slower.

## Taken

| Upstream | What | Changed on the way |
|---|---|---|
| #3 `8f816e0` | `ldst` self-test keeps its literal pool mapped | – |
| #6 `bd80650` | macOS 13 host support | `gpu/build.sh` already had this fork's version of the fix |
| #8 `debddd6` | guest signal handlers, routing of child processes by architecture, workqueue fixes, `--overlay-root` for Xcode parts | no execution budget: see [Signals](#signals-without-the-budget). This fork's thread suspension, thread start handshake and `#!` handling are kept |
| #9 `e347ac1` | Metal reflection and `NSError` outputs | – |
| #12 `de04499` | guest path names are read fault-safely | – |
| #7 `0c3e87f` | the parts that make translated code faster (next table) | the rest is postponed |
| #14 `2d2f5b3` | `maclator Some.app`, GPU detection for Chromium apps, `--no-gpu`, `--dry-run`, better `fetch-sysroot.sh` | this fork's options are forwarded next to the new ones |

Parts taken from #7, and how much slower the finished build gets when only that part is turned off (average of SQLite,
Lua and zlib):

| Part | Switch to turn it off | Without it | Where it helps most |
|---|---|---|---|
| NZCV stored with two 16-bit stores | `MACLATOR_JIT_PACKED_FLAGS=0` | +1.4% | Lua 2.6% |
| Cached registers used directly as operands | `MACLATOR_JIT_OPERANDS=0` | +0.5% | zlib 0.9% |
| A loop's registers stay in host registers | `MACLATOR_JIT_LOOP_CACHE=0` | +0.2% | matrix multiply 23% |
| Native scalar fused multiply-add | `MACLATOR_JIT_FMA=0` | +0.2% | matrix multiply 75% |
| Chained CSEL/CSET on live host flags | `MACLATOR_JIT_CSEL_CHAIN=0` | 0.0% | sorting 7% |
| CBZ/TBZ branch directly | none | 2% (measured alone) | SQLite, Lua |

Against this fork before the merge (`tests/linux/compare.py 47d8c29 .`): SQLite −2.9%, Lua −4.8%, zlib −1.5% run time.
Of twelve small kernels, matrix multiply takes 79% less time and the other eleven 6% less on average; none is
measurably slower. With the kernels compiled by clang instead of GCC, three were: a bytecode loop (+3.7%), list walking
(+2.3%) and small calls (+1.2%). The bytecode loop moves by up to 12% when only the position of its code changes, with
either build, so its figure says little.

## Postponed

Cost is added run time on the same three programs, on top of the parts taken.

| Part of #7 / #8 | Cost | Worst case | What is missing without it |
|---|---|---|---|
| Always storing flags, even dead ones | +4.2% | zlib +7.6% | nothing by itself; the budget needs it |
| Execution budget (with the flags above) | +9.8% | zlib +10.3% | signals interrupt loops that make no calls |
| 128-bit atomic pairs | +2.4% | list walking +29% | another thread can see half of a 16-byte `LDP`/`STP`, as before. `FEAT_LSE2` is no longer advertised, so programs that check for it don't rely on it |
| Rounding-mode guard on scalar FP | +0.2% | n-body +12% | scalar arithmetic always rounds to nearest, whatever mode the program sets, as before |
| Software fused multiply-add for unusual FP modes | – | matrix multiply 9× slower with flush-to-zero on | as before, those modes get a normal fused multiply-add: rounded to nearest, nothing flushed to zero |
| Interpreter rounding fixes | – | – | left out with the guard: otherwise interpreted and compiled code would round differently |

All of upstream together was 12% slower on these programs than the parts taken, and 5% slower than this fork before
the merge.

The rounding-mode guard is the one to look at first: it is cheap on the real programs, and it fixes wrong results.

## Signals without the budget

Upstream counts instructions so that chained code returns to the dispatcher, where signals are delivered. Here the
host's signal callback makes the thread's next indirect-branch lookup miss instead (`jit::request_dispatch`), which
adds nothing to translated code. In a test with a signal every millisecond, the longest wait fell from 56–130 ms to
0.1 ms (SQLite), 3 ms (Lua) and 42 ms (zlib).

**Limit:** a loop with no call, return or indirect branch in it finishes before the signal is seen. A program that has
its own Ctrl-C handler and is stuck in such a loop has to be ended with `kill -9`. The Mac check
`signals` skips its case `alarm` with the JIT for this reason ([known failures](CI.md#known-failures)).

## How it was measured, and what was not

- Speed was measured on a Linux x86-64 machine, not on a Mac: the real JIT and dispatcher ran arm64 Linux builds of
  the programs, with the macOS parts replaced by stubs ([CI.md](CI.md) describes the set-up). All variants shared one core at the same time and were
  compared within each round. The same build against itself gave ±0.2%.
- `--selftest-jit` had no mismatch in any class, also with each switch off. The programs' output was the same as natively.
- **Not run on a Mac yet:** the macOS build itself (it was only type-checked), real signals, Metal, app bundles, and
  upstream's `tests/check_*.py`.

## Taking more later

The commits were cherry-picked with `-x`, not merged. A merge would tell Git that everything above is already here,
and it would never offer the postponed parts again. They are in upstream `0c3e87f` (JIT) and `4ae4458` (budget).
