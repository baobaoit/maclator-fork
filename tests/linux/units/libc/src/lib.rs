//! What `signals.rs` uses of the `libc` crate, with macOS's values. Signal masks and dispositions are only
//! recorded, so that a test can look at them; no real signal is involved.
#![allow(non_camel_case_types, clippy::missing_safety_doc)]

use std::cell::Cell;
use std::sync::Mutex;

pub use std::ffi::c_void;
pub type sigset_t = u32;

#[repr(C)]
pub struct siginfo_t {
    words: [u64; 13],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct sigaction {
    pub sa_sigaction: usize,
    pub sa_mask: sigset_t,
    pub sa_flags: i32,
}

pub const SIGINT: i32 = 2;
pub const SIGILL: i32 = 4;
pub const SIGTRAP: i32 = 5;
pub const SIGFPE: i32 = 8;
pub const SIGKILL: i32 = 9;
pub const SIGBUS: i32 = 10;
pub const SIGSEGV: i32 = 11;
pub const SIGTERM: i32 = 15;
pub const SIGSTOP: i32 = 17;
pub const SIGINFO: i32 = 29;
pub const SIGUSR1: i32 = 30;
pub const SIGUSR2: i32 = 31;

pub const EPERM: i32 = 1;
pub const EINTR: i32 = 4;
pub const ENOMEM: i32 = 12;
pub const EFAULT: i32 = 14;
pub const EINVAL: i32 = 22;

pub const SA_ONSTACK: i32 = 0x01;
pub const SA_RESTART: i32 = 0x02;
pub const SA_RESETHAND: i32 = 0x04;
pub const SA_NOCLDSTOP: i32 = 0x08;
pub const SA_NODEFER: i32 = 0x10;
pub const SA_NOCLDWAIT: i32 = 0x20;
pub const SA_SIGINFO: i32 = 0x40;

pub const SS_ONSTACK: i32 = 1;
pub const SS_DISABLE: i32 = 4;
pub const MINSIGSTKSZ: usize = 32768;

pub const SIG_BLOCK: i32 = 1;
pub const SIG_UNBLOCK: i32 = 2;
pub const SIG_SETMASK: i32 = 3;

thread_local! {
    static MASK: Cell<sigset_t> = const { Cell::new(0) };
    static RAISED: Cell<i32> = const { Cell::new(0) };
}
static ACTIONS: Mutex<[Option<sigaction>; 32]> = Mutex::new([None; 32]);

// ---- for the tests ----

/// The host's disposition of a signal, if it was ever set.
pub fn installed(signal: i32) -> Option<sigaction> {
    ACTIONS.lock().unwrap()[signal as usize]
}
/// The last signal this thread raised.
pub fn raised() -> i32 {
    RAISED.with(|r| r.replace(0))
}

// ---- the C functions ----

pub unsafe fn pthread_sigmask(how: i32, new: *const sigset_t, old: *mut sigset_t) -> i32 {
    MASK.with(|mask| {
        if !old.is_null() {
            *old = mask.get();
        }
        if !new.is_null() {
            mask.set(match how {
                SIG_BLOCK => mask.get() | *new,
                SIG_UNBLOCK => mask.get() & !*new,
                SIG_SETMASK => *new,
                _ => return EINVAL,
            });
        }
        0
    })
}
pub unsafe fn sigaction(signal: i32, new: *const sigaction, _old: *mut sigaction) -> i32 {
    ACTIONS.lock().unwrap()[signal as usize] = Some(*new);
    0
}
pub unsafe fn sigemptyset(set: *mut sigset_t) -> i32 {
    *set = 0;
    0
}
pub unsafe fn sigfillset(set: *mut sigset_t) -> i32 {
    *set = !0;
    0
}
pub unsafe fn raise(signal: i32) -> i32 {
    RAISED.with(|r| r.set(signal));
    0
}
pub unsafe fn __error() -> *mut i32 {
    thread_local!(static ERRNO: Cell<i32> = const { Cell::new(0) });
    ERRNO.with(Cell::as_ptr)
}
pub unsafe fn arc4random() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(7);
    NEXT.fetch_add(0x9e37_79b9, Ordering::Relaxed)
}
