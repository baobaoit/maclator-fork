#!/bin/bash
# Every check that doesn't need a Mac, in a minute or two. Needs x86-64 Linux; see docs/CI.md.
#   tests/linux/check.sh          all of it
#   tests/linux/check.sh NAME...  only: types units selftests programs scripts
set -uo pipefail
cd "$(dirname "$0")/../.."
export CARGO_TERM_COLOR=never CARGO_TARGET_DIR=$PWD/target/linux
MAC=x86_64-apple-darwin
RUN=$CARGO_TARGET_DIR/release/maclator-linux
GUEST=$CARGO_TARGET_DIR/guest
LOGS=$CARGO_TARGET_DIR/logs
SWITCHES="FMA CSEL_CHAIN PACKED_FLAGS OPERANDS LOOP_CACHE"
[ "$(uname -sm)" = "Linux x86_64" ] || { echo "this needs x86-64 Linux; on a Mac use maclator itself (docs/DEBUGGING.md)" >&2; exit 2; }
[ $# -gt 0 ] || set -- types units selftests programs scripts
rm -rf "$LOGS"; mkdir -p "$LOGS"

need_cross_compiler() {
  command -v aarch64-linux-gnu-gcc > /dev/null && return
  local sudo=; [ "$(id -u)" = 0 ] || sudo=sudo
  echo "installing the arm64 C compiler"
  $sudo apt-get install -y gcc-aarch64-linux-gnu libc6-dev-arm64-cross > "$LOGS/apt" 2>&1 ||
    { $sudo apt-get update && $sudo apt-get install -y gcc-aarch64-linux-gnu libc6-dev-arm64-cross; } > "$LOGS/apt" 2>&1 ||
    { tail -5 "$LOGS/apt"; return 1; }
}

build_harness() { cargo build --locked --release --manifest-path tests/linux/Cargo.toml; }

# The macOS program itself: compiled as far as that goes without Apple's linker.
types() {
  rustup target list --installed | grep -q $MAC || rustup target add $MAC || return
  cargo check --locked --tests --target $MAC -p maclator
}

units() {
  cargo test --locked --release -p maclator-core && cargo test --locked --manifest-path tests/linux/units/Cargo.toml
}

# Translated code against the interpreter, instruction by instruction.
selftest() { # CLASS COUNT
  local out; out=$("$RUN" selftest "$1" "$2" 2>&1) || { echo "$out"; return 1; }
  echo "$out" | tail -n 1
  # A class that compares nothing passes too, so look at the counts.
  [[ $out != *mismatch=[1-9]* && $out != *missed=[1-9]* && $out == *ok=[1-9]* ]]
}
export -f selftest; export RUN
selftests() {
  build_harness || return
  {
    printf '%s\n' "dpimm 40000" "dpreg 40000" "ldst 40000" "branch 20000" "0E000000:0E000000 30000" "blocks 20000" \
      "fuse 30000" "fuse2 40000" "fma 30000" "branchcache 20000" "operandcache 20000" "cselchain 10000" \
      "loopcache 10000" "wake 300"
    for switch in $SWITCHES; do
      printf "MACLATOR_JIT_$switch=0 %s\n" "blocks 5000" "fuse2 5000" "fma 3000" "cselchain 1000" "loopcache 1000"
    done
  } | xargs -P "$(nproc)" -I{} bash -c '
      line="{}"; [[ $line != *=* ]] || { export "${line%% *}"; label="${line%% *} "; line=${line#* }; }
      out=$(selftest $line) && echo "ok   ${label:-}$out" || { echo "FAIL ${label:-}$line: $out"; exit 1; }'
}

# arm64 programs must print what they print natively: alone, and with a signal every 0.2 ms.
program() { # NAME ARG...
  local name=$1; shift
  "$GUEST/$name.native" "$@" > "$LOGS/$name.expected" || return
  for signals in "" "--signals 200"; do
    MACLATOR_STATS=1 "$RUN" run $signals "$GUEST/$name.arm" "$@" > "$LOGS/$name.out" 2> "$LOGS/$name.err" &&
      cmp "$LOGS/$name.expected" "$LOGS/$name.out" || { echo "FAIL $name $signals"; tail -n 5 "$LOGS/$name.err"; return 1; }
    echo "ok   $name $signals $(tail -n 1 "$LOGS/$name.err")"
  done
}
programs() {
  need_cross_compiler && build_harness && make -s -j"$(nproc)" -C tests/linux/guest OUT="$GUEST" || return
  local failed=0 pids=()
  program kernels & pids+=($!)
  program zlib & pids+=($!)
  program sqlite & pids+=($!)
  program lua tests/linux/guest/bench.lua & pids+=($!)
  for pid in "${pids[@]}"; do wait "$pid" || failed=1; done
  return $failed
}

scripts() {
  local failed=0 f
  while read -r f; do
    case $f in
      *.py) python3 -c 'import ast, sys; ast.parse(open(sys.argv[1]).read(), sys.argv[1])' "$f" || failed=1 ;;
      *) if head -n 1 "$f" | grep -q '^#!.*sh$'; then bash -n "$f" || failed=1; fi ;;
    esac
  done < <(git ls-files scripts gpu bench tests app/build.sh | grep -v '\.[chmS]$')
  return $failed
}

failed=()
for name in "$@"; do
  case $name in types | units | selftests | programs | scripts) ;; *) echo "no check named $name" >&2; exit 2 ;; esac
  started=$SECONDS
  if "$name" > "$LOGS/$name" 2>&1; then
    grep "^ok " "$LOGS/$name"; echo "PASS $name ($((SECONDS - started)) s)"
  else
    grep -v "^ok \|Compiling\|^warning" "$LOGS/$name" | tail -n 40; echo "FAIL $name (all output: $LOGS/$name)"; failed+=("$name")
  fi
done
[ ${#failed[@]} = 0 ] || { echo "failed: ${failed[*]}"; exit 1; }
