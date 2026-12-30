//! Runs the JIT and dispatcher of `crates/maclator` on x86-64 Linux, unchanged, so that translated code can be
//! tested and measured without a Mac. `stubs.rs` stands in for the macOS modules they use, and `guest.rs` runs
//! static arm64 Linux programs. The loader, dyld, system calls, translation cache and GPU are not covered.
//!
//!   maclator-linux selftest CLASS COUNT                      as `maclator --selftest-jit`
//!   maclator-linux run [--signals MICROS] PROGRAM [ARG...]   run a static arm64 Linux program
//!
//! `--signals` sends a signal at that interval and reports how long each one waited for the dispatcher.
//! `MACLATOR_STATS=1` prints the translator's counters at exit.
#![allow(dead_code)]

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("this harness needs x86-64 Linux");

#[allow(warnings)]
#[path = "../../../crates/maclator/src/jit/mod.rs"]
mod jit;
mod guest;
mod stubs;

// What `crate::...` means to the JIT.
use stubs::{aot, cache, engine, guestmem, signals, suspend, symbols};

fn usage() -> ! {
    eprintln!("usage: maclator-linux selftest CLASS COUNT\n       maclator-linux run [--signals MICROS] PROGRAM [ARG...]");
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("selftest") if args.len() == 3 => jit::selftest::run_selftest(&args[1], args[2].parse().unwrap_or_else(|_| usage())),
        Some("run") => {
            let mut rest = &args[1..];
            let mut interval = 0;
            if rest.first().is_some_and(|a| a == "--signals") {
                interval = rest.get(1).and_then(|v| v.parse().ok()).unwrap_or_else(|| usage());
                rest = &rest[2..];
            }
            if rest.is_empty() {
                usage();
            }
            let mut cpu = guest::load(rest);
            if interval > 0 {
                signals::start(&mut cpu, interval);
            }
            jit::run(&mut cpu); // the program ends in `exit`
        }
        _ => usage(),
    }
}

/// The guest called exit.
fn finish(code: i32) -> ! {
    if std::env::var_os("MACLATOR_STATS").is_some() {
        let (blocks, translate_ms, interpreted, entries, fallback) = jit::stats_snapshot();
        eprintln!("blocks={blocks} translate={translate_ms}ms interpreted={interpreted} dispatcher={entries} fallback={fallback}");
    }
    signals::report();
    std::process::exit(code)
}
