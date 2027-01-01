//! The modules under test are the real files. `bundle.rs` and `slices.rs` bring their own tests; `signals.rs`
//! needs a few neighbours, below, and is tested here.
#![cfg(test)]
#![allow(dead_code)]

#[path = "../../../../crates/maclator/src/bundle.rs"]
mod bundle;
#[allow(warnings)]
#[path = "../../../../crates/maclator/src/signals.rs"]
mod signals;
#[path = "../../../../crates/maclator/src/slices.rs"]
mod slices;
mod signal_tests;

mod suspend {
    pub const SIG_SUSPEND: i32 = libc::SIGINFO;
}

mod engine {
    pub fn report_faults(_sig: i32) {}
    use std::cell::Cell;
    thread_local!(static REQUESTS: Cell<u32> = const { Cell::new(0) });
    pub fn request_dispatch() {
        REQUESTS.with(|r| r.set(r.get() + 1));
    }
    pub fn take_requests() -> u32 {
        REQUESTS.with(|r| r.replace(0))
    }
}

mod guestmem {
    pub fn read(addr: u64, out: &mut [u8]) -> bool {
        if addr != 0 {
            unsafe { std::ptr::copy_nonoverlapping(addr as *const u8, out.as_mut_ptr(), out.len()) };
        }
        addr != 0
    }
    pub fn write(addr: u64, bytes: &[u8]) -> bool {
        if addr != 0 {
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) };
        }
        addr != 0
    }
}
