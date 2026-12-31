//! `request_dispatch` must bring a thread out of code that would otherwise stay in chained blocks
//! until it finishes: this is how a guest sees a signal while it computes.

use super::*;
use std::sync::atomic::AtomicBool;

/// `count` requests, one per 2 ms, against a loop that calls a small function. The loop ends by
/// itself, so a request that has no effect is counted as missed instead of hanging the test.
pub fn run(count: usize) {
    let page = unsafe { libc::mmap(std::ptr::null_mut(), 4096, libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_ANON | libc::MAP_PRIVATE, -1, 0) };
    assert_ne!(page, libc::MAP_FAILED);
    let page = page as u64;
    // loop: bl f; sub x0, x0, #1; cbnz x0, loop; svc #0x80; f: add x1, x1, #1; ret
    let program = [0x9400_0004u32, 0xd100_0400, 0xb5ff_ffc0, 0xd400_1001, 0x9100_0421, 0xd65f_03c0];
    unsafe { for (i, &word) in program.iter().enumerate() { *((page as *mut u32).add(i)) = word; } }

    const CALLS: u64 = 8_000_000_000; // seconds; cut short once every request was seen
    let mut cpu = Cpu::new();
    cpu.pc = page;
    cpu.x[0] = CALLS;
    let ibtc = setup_cpu(&mut cpu);
    let (asked, done) = (AtomicBool::new(false), AtomicBool::new(false));
    let cell = std::ptr::addr_of_mut!(*cpu) as usize;
    let (mut woken, mut returns) = (0usize, 0usize);
    let requests = std::thread::scope(|scope| {
        let requester = scope.spawn(|| {
            let mut requests = 0usize;
            while requests < count && !done.load(Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(2));
                if asked.load(Ordering::Acquire) { continue; }
                asked.store(true, Ordering::Release);
                // What the signal handler does, from another thread.
                unsafe { request_dispatch(cell as *mut Cpu) };
                requests += 1;
            }
            requests
        });
        loop {
            // The dispatcher's order: table back first, then look for the reason.
            unsafe { AtomicU64::from_ptr(std::ptr::addr_of_mut!(cpu.ibtc)).store(ibtc, Ordering::Relaxed) };
            std::sync::atomic::fence(Ordering::SeqCst);
            if asked.swap(false, Ordering::AcqRel) {
                woken += 1;
                if woken == count { cpu.x[0] = cpu.x[0].min(1000); } // enough: finish the loop
            }
            if cpu.exit_reason == EXIT_SVC { break; }
            let host = lookup_or_translate(cpu.pc);
            ibtc_insert(cpu.pc, host);
            cpu.exit_reason = EXIT_CONTINUE;
            cpu.exit_data = 0;
            unsafe { maclator_jit_enter(&mut *cpu, host) };
            returns += 1;
            if cpu.exit_reason == EXIT_CONTINUE && cpu.exit_data != 0 {
                let target = lookup_or_translate(cpu.pc);
                chain_slot(cpu.exit_data, cpu.pc, target);
            }
        }
        done.store(true, Ordering::Release);
        requester.join().unwrap()
    });
    unsafe { libc::munmap(page as *mut _, 4096); }
    assert_eq!(cpu.x[0], 0, "the loop did not finish");
    println!("jit selftest [wake]: ok={woken} missed={} returns={returns}", count - woken.min(count));
    assert_eq!(requests, count, "the loop ended before every request was made: earlier ones were not seen");
    assert_eq!(woken, count, "a request to return to the dispatcher was missed");
    // Without a request the loop never comes back, or this test proves nothing.
    assert!(returns < count * 4 + 64, "the loop left translated code by itself");
}
