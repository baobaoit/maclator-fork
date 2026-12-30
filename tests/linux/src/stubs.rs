//! The parts of `crates/maclator` that the JIT refers to, reduced to what it needs on Linux. If a change to the
//! JIT stops this from compiling, add the missing name here.

// The entry and exit code is written with macOS's leading underscores.
std::arch::global_asm!(
    ".globl maclator_jit_enter", "maclator_jit_enter: jmp _maclator_jit_enter",
    ".globl maclator_jit_exit", "maclator_jit_exit: jmp _maclator_jit_exit",
);

/// No translation cache.
pub mod aot {
    use std::sync::atomic::AtomicU64;
    pub static STATS_LOAD_NS: AtomicU64 = AtomicU64::new(0);
    pub static STATS_SAVE_NS: AtomicU64 = AtomicU64::new(0);
    pub static STATS_CHUNKS: AtomicU64 = AtomicU64::new(0);
    pub struct ForkLocks;
    pub enum SaveMode { Snapshot, Exit }
    pub fn lock_for_fork() -> ForkLocks { ForkLocks }
    pub fn ensure_loaded() {}
    pub fn lazy_lookup(_pc: u64) -> Option<u64> { None }
    pub fn note_translated(_pc: u64) {}
    pub fn save_profile(_mode: SaveMode) {}
}

pub mod cache {
    pub static STATS_SLIDE_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
}

pub mod guestmem {
    /// Not fault-safe, unlike the real one.
    pub fn read(addr: u64, out: &mut [u8]) -> bool {
        unsafe { std::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len()) };
        true
    }
}

pub mod symbols {
    pub fn describe(addr: u64) -> String { format!("{addr:#x}") }
}

pub mod suspend {
    pub fn checkpoint() {}
}

pub mod engine {
    use maclator_core::{cpu::Cpu, interp::Exit};

    pub fn interp_loop(_cpu: &mut Cpu) { unimplemented!("no interpreter-only mode") }

    /// Returns whether the thread goes on.
    pub fn handle_exit(cpu: &mut Cpu, exit: Exit) -> bool {
        match exit {
            Exit::Svc(_) => crate::guest::system_call(cpu),
            other => panic!("guest stopped at {:#x}: {other:?}", cpu.pc),
        }
        true
    }
}

/// Stands in for `signals.rs`: a timer signal plays the guest's signals, and "delivering" one only records how
/// long it waited. The real `signals.rs` is tested in `units/`.
pub mod signals {
    use maclator_core::cpu::Cpu;
    use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering::*};

    static CPU: AtomicPtr<Cpu> = AtomicPtr::new(std::ptr::null_mut());
    static PENDING: AtomicBool = AtomicBool::new(false);
    static SENT_AT: AtomicU64 = AtomicU64::new(0);
    static SENT: AtomicU64 = AtomicU64::new(0);
    static SEEN: AtomicU64 = AtomicU64::new(0);
    static LONGEST: AtomicU64 = AtomicU64::new(0);

    fn now_ns() -> u64 {
        let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
        t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
    }

    extern "C" fn receive(_signal: i32) {
        if PENDING.swap(true, AcqRel) {
            return; // the last one is still waiting: signals don't queue
        }
        SENT_AT.store(now_ns(), Relaxed);
        SENT.fetch_add(1, Relaxed);
        #[cfg(feature = "signals")]
        unsafe { crate::jit::request_dispatch(CPU.load(Relaxed)) };
    }

    pub fn start(cpu: &mut Cpu, interval_us: i64) {
        CPU.store(cpu, Relaxed);
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = receive as extern "C" fn(i32) as usize;
            action.sa_flags = libc::SA_RESTART;
            libc::sigaction(libc::SIGALRM, &action, std::ptr::null_mut());
            let step = libc::timeval { tv_sec: interval_us / 1_000_000, tv_usec: interval_us % 1_000_000 };
            libc::setitimer(libc::ITIMER_REAL, &libc::itimerval { it_interval: step, it_value: step }, std::ptr::null_mut());
        }
    }

    pub fn poll(_cpu: &mut Cpu) -> Result<(), i32> {
        if PENDING.load(Acquire) {
            LONGEST.fetch_max(now_ns() - SENT_AT.load(Relaxed), Relaxed);
            SEEN.fetch_add(1, Relaxed);
            PENDING.store(false, Release);
        }
        Ok(())
    }

    pub fn report() {
        let sent = SENT.load(Relaxed);
        if sent > 0 {
            eprintln!("signals: sent={sent} seen={} longest_wait={:.3}ms", SEEN.load(Relaxed), LONGEST.load(Relaxed) as f64 / 1e6);
        }
    }
}
