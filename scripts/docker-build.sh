#!/bin/bash
# Builds Maclator on an Intel Mac without installing Rust: the Rust part is cross-compiled in Docker, the rest uses
# the Xcode Command Line Tools. Installs nothing outside the repository.
#   scripts/docker-build.sh          app/out/Maclator.app, with maclator, the GPU bridge and Hello.app inside
#   scripts/docker-build.sh engine   only target/x86_64-apple-darwin/release/maclator
#   scripts/docker-build.sh check    tests/linux/check.sh in a container
# Docker must be able to see this directory (colima shares only your home directory by default).
# To remove what it leaves in Docker:
#   docker rmi maclator-build rust:1-bookworm; docker volume rm maclator-sdk maclator-target maclator-cargo
set -euo pipefail
cd "$(dirname "$0")/.."
WHAT=${1:-app}
case $WHAT in app | engine | check) ;; *) echo "usage: $0 [app|engine|check]" >&2; exit 2 ;; esac
IMAGE=maclator-build
TARGET=x86_64-apple-darwin
BIN=$PWD/target/$TARGET/release/maclator
command -v docker > /dev/null || { echo "Docker is required" >&2; exit 1; }

docker build -t $IMAGE scripts/docker
run() { docker run --rm -v "$PWD":/src:ro -v maclator-cargo:/usr/local/cargo/registry "$@"; }

if [ "$WHAT" = check ]; then
  # On a copy, because the checks write into the tree.
  run $IMAGE bash -c 'mkdir /work && tar -C /src --exclude=./target --exclude=./app/.build --exclude=./app/out -cf - . |
    tar -C /work -xf - && cd /work && tests/linux/check.sh'
  exit
fi

# Only the SDK's library stubs are needed. They go through a volume, as Docker may not be able to see /Library.
SDK=$(xcrun --show-sdk-path)
(cd "$SDK" && find usr/lib -name '*.tbd' -print0 | tar --no-fflags --no-mac-metadata --null -cf - -T - SDKSettings.json) |
  docker run --rm -i -v maclator-sdk:/sdk $IMAGE tar -xf - -C /sdk --no-same-owner

run -v maclator-sdk:/sdk:ro -v maclator-target:/target -e CARGO_TARGET_DIR=/target -w /src $IMAGE \
  cargo build --locked --release --target $TARGET -p maclator
mkdir -p "$(dirname "$BIN")"
docker run --rm -v maclator-target:/target:ro $IMAGE cat /target/$TARGET/release/maclator > "$BIN.new"
chmod 755 "$BIN.new"
mv "$BIN.new" "$BIN"
"$BIN" --version
echo "built $BIN"

[ "$WHAT" = engine ] || MACLATOR_BIN=$BIN app/build.sh --bundle
