#!/bin/bash
# Every check for a Mac. On Apple Silicon, Maclator runs under Rosetta 2, and the arm64 system libraries that its
# guests need are the Mac's own. An Intel Mac doesn't have those, so it only does the checks without guests.
# See docs/CI.md for what this does and doesn't show.
#   tests/mac/check.sh          all of it
#   tests/mac/check.sh NAME...  only these (see ALL and INTEL below); most need `build` to have run before
# MAX_MINUTES=30 stops after that time. Works with the bash 3.2 that macOS has.
set -uo pipefail
cd "$(dirname "$0")/../.." || exit
ALL="machine build units interpreter selftests hello guests faults signals children plan cache bench gpu"
INTEL="machine build units selftests plan gpu"
export PATH="$PATH:$HOME/.cargo/bin"
export CARGO_TERM_COLOR=never
TARGET=x86_64-apple-darwin
MACLATOR=target/$TARGET/release/maclator
SYSROOT=/System/Volumes/Preboot/Cryptexes/OS/System/Library/dyld
WORK=$PWD/target/mac
GUESTS=$WORK/guests

# limit SECONDS COMMAND...: stop the command and everything it started after that time.
limit() {
  perl -e '
    my $seconds = shift;
    my $child = fork;
    if (!$child) { setpgrp(0, 0); exec @ARGV or exit 127 }
    my $stop = sub { kill KILL => -$child; waitpid $child, 0; exit shift };
    $SIG{ALRM} = sub { print "stopped after $seconds s\n"; $stop->(124) };
    $SIG{INT} = $SIG{TERM} = sub { $stop->(130) };
    $| = 1;
    alarm $seconds;
    waitpid $child, 0;
    exit($? & 127 ? 128 + ($? & 127) : $? >> 8)' "$@"
}

need_maclator() { [ -x "$MACLATOR" ] || { echo "maclator isn't built: run tests/mac/check.sh build"; return 1; }; }

need_guests() { # the arm64 test programs
  need_maclator || return
  [ -z "$(find tests/guest bench/bench.c -newer "$WORK/guests-built" 2>&1 | head -n 1)" ] && return
  mkdir -p "$GUESTS"
  local name
  for name in hello timer forktest thread_create bad_name_pointers exec_only fault spawn_options; do
    clang -arch arm64 -O2 -w "tests/guest/$name.c" -o "$GUESTS/$name" || return
  done
  clang -arch arm64 -O2 -pthread tests/guest/signals_async.c tests/guest/signals_registers.S -o "$GUESTS/signals" &&
    clang -arch arm64 -O2 -w bench/bench.c -o "$GUESTS/bench" &&
    codesign -f -s - "$GUESTS"/* && touch "$WORK/guests-built"
}

need_bridge() { # the Metal bridge
  [ -z "$(find gpu tests/guest/metaltri.m -newer "$WORK/gpu-built" 2>&1 | head -n 1)" ] && return
  OUT=$WORK/gpu gpu/build.sh && touch "$WORK/gpu-built"
}

x86_features() {
  arch -x86_64 sysctl machdep.cpu.brand_string machdep.cpu.features machdep.cpu.leaf7_features \
    hw.optional.avx1_0 hw.optional.avx2_0 hw.optional.fma
}

# ---- the checks ----

machine() {
  if [ -n "${CI:-}" ] && ! command -v rustup > /dev/null; then
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal || return
  fi
  if [ "$(uname -m)" = x86_64 ]; then
    sw_vers; uname -m; sysctl -n hw.ncpu hw.memsize; x86_features
    return 0
  fi
  if ! arch -x86_64 /usr/bin/true 2> /dev/null; then
    local install="sudo softwareupdate --install-rosetta --agree-to-license"
    [ -n "${CI:-}" ] || { echo "Rosetta 2 is missing. To install it: $install"; return 1; }
    $install && arch -x86_64 /usr/bin/true || return
  fi
  sw_vers; uname -m; sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize
  echo "--- what an x86-64 program sees under Rosetta"
  x86_features
  echo "--- arm64 system libraries"
  lipo -archs /usr/lib/dyld
  ls -lh "$SYSROOT" | head -n 40
  [ -f "$SYSROOT/dyld_shared_cache_arm64e" ]
}

build() {
  rustup target add $TARGET && cargo build --locked --release --target $TARGET -p maclator || return
  file "$MACLATOR"
  "$MACLATOR" --version
}

units() { cargo test --locked --release --target $TARGET -p maclator -p maclator-core; }

# The interpreter against this machine's CPU.
interpreter() { cargo run --locked --release -p difftest -- all 20000; }

# Translated code against the interpreter.
selftests() {
  need_maclator || return
  local failed=0 class count out
  while read -r class count; do
    if out=$("$MACLATOR" --selftest-jit "$class" "$count" 2>&1 < /dev/null) &&
      [[ $out != *mismatch=[1-9]* && $out != *missed=[1-9]* && $out == *ok=[1-9]* ]]; then
      tail -n 1 <<< "$out"
    else
      echo "FAIL $class:"; tail -n 5 <<< "$out"; failed=1
    fi
  done <<< "dpimm 40000
dpreg 40000
ldst 40000
branch 20000
0E000000:0E000000 30000
fuse 30000
fuse2 40000
blocks 20000
fma 30000
branchcache 20000
operandcache 20000
cselchain 10000
loopcache 10000
wake 300"
  return $failed
}

hello() {
  need_guests || return
  local out
  out=$("$MACLATOR" --no-aot "$GUESTS/hello" one two) || { echo "exit $?: $out"; return 1; }
  echo "$out"
  [[ $out == *"hello from arm64! argc=3"* ]]
}

# These programs check themselves, so they must end as they do without Maclator.
guests() {
  need_guests || return
  local failed=0 name native guest
  for name in timer forktest thread_create bad_name_pointers exec_only; do
    native=0; limit 60 "$GUESTS/$name" > "$WORK/native.txt" 2>&1 || native=$?
    guest=0; limit 120 "$MACLATOR" --no-aot "$GUESTS/$name" > "$WORK/guest.txt" 2>&1 || guest=$?
    echo "$name: exit native=$native maclator=$guest"
    if [ $native != $guest ]; then
      failed=1
      echo "--- native"; tail -n 20 "$WORK/native.txt"; echo "--- maclator"; tail -n 40 "$WORK/guest.txt"
    fi
  done
  return $failed
}

# A crash ends the program with the same signal as without Maclator, and says so first.
faults() {
  need_guests || return
  local failed=0 name native guest
  for name in read default thread raise ignored; do
    native=0; limit 60 "$GUESTS/fault" $name > /dev/null 2>&1 || native=$?
    guest=0; limit 60 "$MACLATOR" --no-aot "$GUESTS/fault" $name > "$WORK/guest.txt" 2>&1 || guest=$?
    echo "$name: exit native=$native maclator=$guest: $(grep '^maclator: crashed, SIG' "$WORK/guest.txt")"
    [ $native = $guest ] && [ "$(grep -c '^maclator: crashed, SIG' "$WORK/guest.txt")" = 1 ] || failed=1
  done
  return $failed
}

signals() {
  need_guests || return
  local failed=0 check="python3 tests/check_guest_signals.py --deadline 60"
  $check --runtime "$MACLATOR" --guest "$GUESTS/signals" --sysroot "$SYSROOT" --output "$WORK/signals-jit" --skip alarm || failed=1
  $check --runtime "$MACLATOR" --guest "$GUESTS/signals" --sysroot "$SYSROOT" --output "$WORK/signals-interp" --interp || failed=1
  return $failed
}

children() {
  need_guests || return
  local failed=0
  python3 tests/check_spawn_formats.py --runtime "$MACLATOR" --sysroot "$SYSROOT" --output "$WORK/spawn-formats" || failed=1
  python3 tests/check_spawn_options.py "$MACLATOR" --guest "$GUESTS/spawn_options" --sysroot "$SYSROOT" || failed=1
  return $failed
}

# What `maclator Some.app` would start. For Chromium apps that depends on whether the bridge is there.
plan() { need_maclator && need_bridge && MACLATOR_GPU_DIR=$WORK/gpu python3 tests/check_launch_plan.py "$MACLATOR"; }

# Later runs use the code that earlier ones left in the cache.
cache() {
  need_guests || return
  local run out directory
  directory=$(mktemp -d "$WORK/cache.XXXXXX") || return
  for run in first second third; do
    out=$( { time "$MACLATOR" --cache-dir "$directory" "$GUESTS/hello"; } 2>&1) || { echo "$run run: exit $?: $out"; return 1; }
    [[ $out == *"hello from arm64!"* ]] || { echo "$run run: $out"; return 1; }
    echo "$run run: $(grep real <<< "$out")"
    sleep 5 # the cache is built in the background
  done
  ls -lh "$directory" | head
}

# Only that it completes: the times mean nothing here.
bench() { need_guests && "$MACLATOR" --no-aot "$GUESTS/bench"; }

gpu() { # the Metal bridge and the launcher app compile
  local failed=0
  need_bridge || failed=1
  (cd app && swift build --arch x86_64) || failed=1
  return $failed
}

# What a check leaves out because of a known problem, for the results. The list is in docs/CI.md, "Known failures".
skipped_in() {
  case $1 in
    signals) echo "case alarm with the JIT: a loop without calls doesn't notice a signal" ;;
  esac
}

seconds_for() {
  case $1 in
    build | units | gpu | signals) echo 900 ;;
    interpreter | selftests | guests | bench) echo 600 ;;
    *) echo 300 ;;
  esac
}

# ---- running them ----

if [ "${1:-}" = --run ]; then "$2"; exit; fi

case $(uname -sm) in
  "Darwin arm64") ;;
  "Darwin x86_64") ALL=$INTEL ;;
  *) echo "this needs a Mac; on Linux use tests/linux/check.sh" >&2; exit 2 ;;
esac
[ $# -gt 0 ] || set -- $ALL
for name in "$@"; do
  case " $ALL " in *" $name "*) ;; *) echo "no check named $name for this Mac; there are: $ALL" >&2; exit 2 ;; esac
done
mkdir -p "$WORK"
summary="" failed=0
for name in "$@"; do
  seconds=$(seconds_for "$name") started=$SECONDS
  if [ -n "${MAX_MINUTES:-}" ]; then
    left=$((MAX_MINUTES * 60 - SECONDS))
    if [ $left -le 0 ]; then summary="$summary"$'\n'"FAIL $name (not run: out of time)"; failed=1; continue; fi
    [ $left -ge "$seconds" ] || seconds=$left
  fi
  echo "==== $name"
  if limit "$seconds" "$PWD/tests/mac/check.sh" --run "$name" < /dev/null 2>&1; then
    result="PASS $name"
  else
    result="FAIL $name"; failed=1
    [ -z "${GITHUB_ACTIONS:-}" ] || echo "::error title=$name::tests/mac/check.sh $name failed"
  fi
  summary="$summary"$'\n'"$result ($((SECONDS - started)) s)"
  skipped=$(skipped_in "$name")
  [ -z "$skipped" ] || summary="$summary"$'\n'"SKIP $name, $skipped"
done
echo "==== results$summary"
exit $failed
