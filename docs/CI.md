# Testing without an Intel Mac

Maclator is made for Intel Macs, but most of it can be tested without one: the translator on Linux, and the whole
program on an Apple Silicon Mac through Rosetta 2.

| Where | Command | Time | What it covers |
|---|---|---|---|
| x86-64 Linux: a PC, a cloud session, GitHub Actions | `tests/linux/check.sh` | 1–2 min | the macOS code type-checks; unit tests; JIT self-tests, also with each optimisation off; arm64 programs print what they print natively, also while signals arrive |
| Apple Silicon Mac: GitHub Actions, CircleCI or your own | `tests/mac/check.sh` | minutes, plus the queue | the macOS build; the interpreter against a real arm64 CPU; arm64 macOS programs with signals, threads and child processes; the translation cache; the GPU bridge and the launcher compile |
| Intel Mac: GitHub Actions or your own | `tests/mac/check.sh` | about 6 min | the macOS build; unit tests; JIT self-tests on a real Intel CPU; what would be started for an app; the GPU bridge and the launcher compile |
| Intel Mac | by hand | – | speed, Metal, real apps |

On every push to `main` and `claude/**` branches and on pull requests, GitHub Actions runs the Linux and the Intel part.
The Apple Silicon part only runs when someone starts it: [on GitHub](#starting-it-on-github) or
[on CircleCI](#circleci-when-github-has-no-mac-free).

## On Linux

```bash
tests/linux/check.sh                    # everything
tests/linux/check.sh selftests          # one part: types units selftests programs scripts
tests/linux/compare.py main .           # is this tree's translated code faster than main's?
tests/linux/compare.py . .,MACLATOR_JIT_LOOP_CACHE=0     # what one optimisation brings
```

`check.sh` needs Rust and a C compiler, and installs the arm64 C compiler with `apt-get` if it is missing.

`tests/linux` builds `crates/maclator/src/jit` unchanged. `src/stubs.rs` replaces the macOS modules that the JIT calls,
and `src/guest.rs` loads static arm64 Linux programs and answers their system calls. If a change to the JIT refers to
something new outside `jit/`, the build fails until `stubs.rs` has it. `units/` compiles `signals.rs`, `bundle.rs` and
`slices.rs` against a small imitation of macOS's `libc` and runs their tests; tests of other modules that don't depend
on macOS can go there too.

The programs are twelve small kernels, zlib, SQLite and Lua. The last three are compiled from the C sources inside
their Rust crates, so nothing third-party is in this repository.

**Speed:** single runs on a shared machine differ by 10% and more, so don't time programs one after the other.
`compare.py` runs all versions at once on one core and compares them within each round. Look at the "same again" column
first: it is the reference against itself, and differences of that size mean nothing. A difference under 5% in one
kernel can also come from where its code happens to be placed in memory.

**Not covered:** loading Mach-O files, dyld, system calls, the translation cache (`aot.rs`), threads, the GPU.

## On Apple Silicon

`maclator` is an x86-64 program, so Rosetta translates it, including the code that its JIT generates. The arm64 shared
cache that guests need is the Mac's own, in `/System/Volumes/Preboot/Cryptexes/OS/System/Library/dyld`, so
`scripts/fetch-sysroot.sh` and `ipsw` are not needed.

What differs from an Intel Mac:
- **Speed** says nothing here.
- **Address space:** Rosetta keeps the addresses of the arm64 commpage for itself, so Maclator redirects accesses to
  them (`commpage.rs`). On an Intel Mac it normally maps them in place.
- **Host features:** if Rosetta doesn't report FMA, the native FMA code is not used. `--selftest-jit fma` prints
  `native_fma=`; the Linux run always covers it.
- **Escapes go unnoticed:** the Mac can run arm64 programs itself, so a child process that should have gone through
  Maclator but didn't still works.

```bash
tests/mac/check.sh                      # everything
tests/mac/check.sh build hello signals  # some of it; the names are at the top of the script
```

Apple keeps Rosetta for general use only through macOS 27, so the workflow names its macOS versions instead of using
`macos-latest`.

### Starting it on GitHub

In the Actions tab, choose "Mac", then "Run workflow", the branch, and where the ARM tests shall run:

- **first free**: asks for a `macos-26` and a `macos-15` machine at once, keeps the one that comes first and cancels the
  other. GitHub cancels a job that gets no machine within 15 minutes, which has been common since November 2026; then it
  asks again, four times in all, so it can take an hour to give up. [`first-free.sh`](../tests/mac/first-free.sh) does
  this on a Linux machine, and shows the result of each step. The Intel part runs beside it.
- **macos-26** or **macos-15**: only that one, once.
- **no**: only the Intel part.

GitHub shows the button only when the workflow file is on the `main` branch. From a terminal:
`gh workflow run mac.yml --ref BRANCH -f arm='first free'`. A push doesn't stop what was started by hand; starting the
same choice again for the same branch does.

### CircleCI, when GitHub has no Mac free

[`.circleci/config.yml`](../.circleci/config.yml) runs the same script. CircleCI's free plan has 30,000 credits a month
for Macs, and this machine costs 200 a minute: 150 minutes in all. So a push runs nothing there, and a run stops after
30 minutes.

To set it up once, sign in to [circleci.com](https://circleci.com) with GitHub, choose "Set Up Project" for the
repository, and let it use the config file of a branch that has it. As the trigger, choose the one for the label `run-ci`
on a pull request. CircleCI offers to write a starter config: decline, because it would replace the Mac job with a Linux
one.

To run the checks, add the label `run-ci` to a pull request. Later pushes to it don't start another run: remove the label
and add it again. Without a pull request, choose the project and the branch in CircleCI, then "Trigger Pipeline", and add
the parameter `mac` (boolean) with the value `true`. CircleCI's API can start it too (`POST /api/v2/project/.../pipeline/run`, with a personal API
token); the project's address and definition ID for that are in its settings.

## On GitHub's Intel Macs

GitHub is rarely short of Intel machines, so every push gets a first answer from macOS here. This job runs the checks that don't start an arm64 program: Intel Macs don't have Apple's arm64 system libraries, and this public
repository can't provide them. GitHub is going to give up its Intel machines, so every check here also runs on Apple
Silicon.

## From a phone or a cloud session

1. Ask for the change. The session edits the code and runs `tests/linux/check.sh` (and `compare.py` if the change is
   about speed) on its own machine; [AGENTS.md](../AGENTS.md) tells it to.
2. It pushes to a `claude/**` branch, which starts the Linux and the Intel part.
3. If the change touches macOS code, let it start the Apple Silicon part, or start it yourself in the Actions tab.
4. The results are in the Actions tab, one line per kind of test. The session can read them too, and fix what failed.

Before a release, someone still has to start a few real apps on an Intel Mac.
