//! Loads a static arm64 Linux program and answers the few system calls that glibc's start-up and simple
//! single-threaded programs make.

use maclator_core::cpu::Cpu;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

const PAGE: u64 = 4096;
const HEAP_SIZE: u64 = 1 << 30;
const STACK_SIZE: u64 = 16 << 20;

static HEAP: AtomicU64 = AtomicU64::new(0);
static BREAK: AtomicU64 = AtomicU64::new(0);

fn map(addr: u64, len: u64) -> u64 {
    let fixed = if addr != 0 { libc::MAP_FIXED_NOREPLACE } else { 0 };
    let flags = libc::MAP_ANONYMOUS | libc::MAP_PRIVATE | libc::MAP_NORESERVE | fixed;
    let p = unsafe { libc::mmap(addr as *mut _, len as usize, libc::PROT_READ | libc::PROT_WRITE, flags, -1, 0) };
    assert!(p != libc::MAP_FAILED, "can't map {len:#x} bytes at {addr:#x}: {}", std::io::Error::last_os_error());
    p as u64
}

/// Load `args[0]` and set up its stack as Linux does. Guest addresses are host addresses, as in Maclator.
pub fn load(args: &[String]) -> Box<Cpu> {
    let elf = std::fs::read(&args[0]).unwrap_or_else(|e| panic!("{}: {e}", args[0]));
    let u16_at = |o: usize| u16::from_le_bytes(elf[o..o + 2].try_into().unwrap());
    let u32_at = |o: usize| u32::from_le_bytes(elf[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(elf[o..o + 8].try_into().unwrap());
    const EXEC: u16 = 2;
    const AARCH64: u16 = 183;
    assert!(elf.starts_with(b"\x7fELF\x02\x01") && u16_at(16) == EXEC && u16_at(18) == AARCH64, "{}: not a static arm64 ELF program", args[0]);
    let (entry, headers, count) = (u64_at(24), u64_at(32) as usize, u16_at(56) as usize);

    let (mut mapped_to, mut headers_addr) = (0, 0);
    for i in 0..count {
        let h = headers + i * 56;
        const LOAD: u32 = 1;
        if u32_at(h) != LOAD {
            continue;
        }
        let (offset, addr, file_size, size) = (u64_at(h + 8), u64_at(h + 16), u64_at(h + 32), u64_at(h + 40));
        if offset == 0 {
            headers_addr = addr + headers as u64;
        }
        let start = (addr & !(PAGE - 1)).max(mapped_to);
        let end = (addr + size).next_multiple_of(PAGE);
        if end > start {
            map(start, end - start);
            mapped_to = end;
        }
        let bytes = &elf[offset as usize..][..file_size as usize];
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len()) };
    }
    let heap = map(0, HEAP_SIZE);
    HEAP.store(heap, Relaxed);
    BREAK.store(heap, Relaxed);

    // argc, argv, envp and the auxiliary vector at sp, with the strings above them.
    let sp = map(0, STACK_SIZE) + STACK_SIZE - 0x10000;
    let mut next = sp + 0x4000;
    let mut string = |s: &str| {
        let addr = next;
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), addr as *mut u8, s.len()) }; // zeroes follow
        next += s.len() as u64 + 1;
        assert!(next < sp + 0x10000, "arguments too long");
        addr
    };
    let mut stack = vec![args.len() as u64];
    stack.extend(args.iter().map(|a| string(a)));
    stack.extend([0, string("LC_ALL=C"), 0]);
    let random = string("0123456789abcdef");
    const HWCAP_FP_ASIMD_ATOMICS: u64 = 1 | 1 << 1 | 1 << 8;
    for (key, value) in [
        (libc::AT_PHDR, headers_addr), (libc::AT_PHENT, 56), (libc::AT_PHNUM, count as u64), (libc::AT_PAGESZ, PAGE),
        (libc::AT_ENTRY, entry), (libc::AT_UID, 0), (libc::AT_EUID, 0), (libc::AT_GID, 0), (libc::AT_EGID, 0),
        (libc::AT_HWCAP, HWCAP_FP_ASIMD_ATOMICS), (libc::AT_CLKTCK, 100), (libc::AT_SECURE, 0), (libc::AT_RANDOM, random),
        (libc::AT_NULL, 0),
    ] {
        stack.extend([key, value]);
    }
    assert!(stack.len() < 0x4000 / 8, "too many arguments");
    unsafe { std::ptr::copy_nonoverlapping(stack.as_ptr(), sp as *mut u64, stack.len()) };

    let mut cpu = Cpu::new();
    cpu.x[31] = sp;
    cpu.pc = entry;
    cpu
}

/// arm64 Linux: number in x8, arguments in x0..x5, result or -errno in x0.
pub fn system_call(cpu: &mut Cpu) {
    let a = cpu.x;
    let or_errno = |r: i64| if r < 0 { -(std::io::Error::last_os_error().raw_os_error().unwrap() as i64) } else { r };
    let result = unsafe {
        match a[8] {
            56 => or_errno(libc::openat(a[0] as i32, a[1] as *const _, a[2] as i32 & 0xfff, a[3] as u32) as i64), // only the flags both share
            57 => or_errno(libc::close(a[0] as i32) as i64),
            62 => or_errno(libc::lseek(a[0] as i32, a[1] as i64, a[2] as i32)),
            63 => or_errno(libc::read(a[0] as i32, a[1] as *mut _, a[2] as usize) as i64),
            64 => or_errno(libc::write(a[0] as i32, a[1] as *const _, a[2] as usize) as i64),
            66 => or_errno(libc::writev(a[0] as i32, a[1] as *const _, a[2] as i32) as i64),
            79 => or_errno(stat(a[2], |s| libc::fstatat(a[0] as i32, a[1] as *const _, s, a[3] as i32)) as i64),
            80 => or_errno(stat(a[1], |s| libc::fstat(a[0] as i32, s)) as i64),
            93 | 94 => crate::finish(a[0] as i32),                                    // exit, exit_group
            96 | 172 | 178 => 1000,                                                   // set_tid_address, getpid, gettid
            99 | 134 | 135 | 226 | 233 => 0,                                          // set_robust_list, sigaction, sigprocmask, mprotect, madvise
            113 => or_errno(libc::clock_gettime(a[0] as i32, a[1] as *mut _) as i64),
            169 => or_errno(libc::gettimeofday(a[0] as *mut _, std::ptr::null_mut()) as i64),
            214 => {
                let heap = HEAP.load(Relaxed);
                if (heap..heap + HEAP_SIZE).contains(&a[0]) {
                    BREAK.store(a[0], Relaxed);
                }
                BREAK.load(Relaxed) as i64
            }
            215 => or_errno(libc::munmap(a[0] as *mut _, a[1] as usize) as i64),
            216 => or_errno(libc::mremap(a[0] as *mut _, a[1] as usize, a[2] as usize, a[3] as i32) as i64),
            222 => or_errno(libc::mmap(a[0] as *mut _, a[1] as usize, a[2] as i32 & (libc::PROT_READ | libc::PROT_WRITE), a[3] as i32, a[4] as i32, a[5] as i64) as i64),
            278 => {
                std::ptr::write_bytes(a[0] as *mut u8, 7, a[1] as usize); // getrandom: the same every time
                a[1] as i64
            }
            _ => -(libc::ENOSYS as i64),
        }
    };
    cpu.x[0] = result as u64;
}

/// `struct stat` has another layout on arm64; only the fields that C libraries look at are filled in.
unsafe fn stat(out: u64, call: impl FnOnce(&mut libc::stat) -> i32) -> i32 {
    let mut s: libc::stat = std::mem::zeroed();
    let r = call(&mut s);
    if r == 0 {
        let out = out as *mut u8;
        std::ptr::write_bytes(out, 0, 128);
        (out as *mut u64).write(s.st_dev);
        (out.add(8) as *mut u64).write(s.st_ino);
        (out.add(16) as *mut u32).write(s.st_mode);
        (out.add(20) as *mut u32).write(s.st_nlink as u32);
        (out.add(48) as *mut i64).write(s.st_size);
        (out.add(56) as *mut i32).write(4096);
    }
    r
}
