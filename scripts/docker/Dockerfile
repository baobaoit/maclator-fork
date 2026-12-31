# Cross-builds the x86-64 macOS `maclator` on Linux and runs tests/linux/check.sh. Used by scripts/docker-build.sh.
FROM rust:1-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends \
      clang python3 gcc-aarch64-linux-gnu libc6-dev-arm64-cross \
    && rm -rf /var/lib/apt/lists/*
RUN rustup target add x86_64-apple-darwin \
    && git config --system --add safe.directory '*'
# Rust's own copy of LLVM's Mach-O linker: Debian's is too old and not on PATH.
RUN ln -s "$(rustc --print sysroot)/lib/rustlib/x86_64-unknown-linux-gnu/bin/gcc-ld/ld64.lld" /usr/local/bin/ld64.lld \
    && ld64.lld --version
# The Apple SDK's library stubs are mounted at /sdk; they are never part of the image.
# -no_adhoc_codesign: maclator must stay unsigned, macOS kills a signed one at exec (see app/build.sh).
RUN printf '%s\n' '#!/bin/sh' \
      'exec clang -target x86_64-apple-macos11.0 -isysroot /sdk -mlinker-version=711 --ld-path=/usr/local/bin/ld64.lld -Wl,-no_adhoc_codesign "$@"' \
      > /usr/local/bin/mac-clang && chmod +x /usr/local/bin/mac-clang
ENV CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER=/usr/local/bin/mac-clang \
    SDKROOT=/sdk
