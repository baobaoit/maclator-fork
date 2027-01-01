//! Execution engine: runs a guest thread until it exits.
//!
//! Tiering: translated host code (AOT cache or JIT) when available, with the
//! reference interpreter as the fallback for anything not translated.

use maclator_core::cpu::Cpu;
use maclator_core::disasm::disasm;
use maclator_core::interp::{self, Exit};
use std::cell::Cell;

thread_local! {
    static EXIT_REQUESTED: Cell<bool> = const { Cell::new(false) };
}

/// Ask the current guest thread to stop after the current instruction.
pub fn exit_current_thread() {
    EXIT_REQUESTED.with(|f| f.set(true));
}

pub fn invalidate_range(_addr: u64, _len: u64) {
    crate::jit::invalidate_range(_addr, _len);
}

pub fn flush_profile(mode: crate::aot::SaveMode) {
    crate::jit::flush_profile(mode);
}

/// Registry of running guest CPUs (for SIGUSR1 diagnostics).
static CPUS: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

thread_local! {
    static CURRENT_CPU: Cell<usize> = const { Cell::new(0) };
}

/// From a signal handler: have this thread's guest code return to the dispatcher.
pub fn request_dispatch() {
    let p = CURRENT_CPU.with(|c| c.get());
    if p != 0 {
        unsafe { crate::jit::request_dispatch(p as *mut Cpu) };
    }
}

/// SIGUSR2: print this thread's guest registers without taking any locks
/// (usable in forked children where other threads' locks may be stuck).
extern "C" fn dump_current(_: i32) {
    let p = CURRENT_CPU.with(|c| c.get());
    if p == 0 {
        return;
    }
    let cpu = unsafe { &*(p as *const Cpu) };
    let mut buf = [0u8; 1024];
    unsafe {
        let n = libc::snprintf(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"[usr2] pid %d pc=%llx lr=%llx sp=%llx x0=%llx x1=%llx x2=%llx x3=%llx x8=%llx x16=%llx x19=%llx x20=%llx x21=%llx x22=%llx\n\0".as_ptr() as *const libc::c_char,
            libc::getpid(),
            cpu.pc,
            cpu.x[30],
            cpu.x[31],
            cpu.x[0],
            cpu.x[1],
            cpu.x[2],
            cpu.x[3],
            cpu.x[8],
            cpu.x[16],
            cpu.x[19],
            cpu.x[20],
            cpu.x[21],
            cpu.x[22],
        );
        libc::write(2, buf.as_ptr() as *const libc::c_void, (n.max(0) as usize).min(buf.len() - 1));
        let (blocks, ms, interp, entries, fb) = crate::jit::stats_snapshot();
        let n = libc::snprintf(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"[stats] pid %d translated=%llu blocks in %llu ms, cold-interpreted=%llu blocks, block-entries=%llu, fallback-insns=%llu\n\0".as_ptr() as *const libc::c_char,
            libc::getpid(),
            blocks,
            ms,
            interp,
            entries,
            fb,
        );
        libc::write(2, buf.as_ptr() as *const libc::c_void, (n.max(0) as usize).min(buf.len() - 1));
        let ph = crate::jit::phase_snapshot();
        let n = libc::snprintf(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"[phases] pid %d aot-load=%llu ms (%llu chunks) slide=%llu ms profile-save=%llu ms interpreter=%llu ms cpu=%llu ms max-rss=%llu MB\n\0".as_ptr() as *const libc::c_char,
            libc::getpid(),
            ph.aot_load_ms,
            ph.aot_chunks,
            ph.slide_ms,
            ph.save_ms,
            ph.interp_ms,
            ph.cpu_ms,
            ph.max_rss_mb,
        );
        libc::write(2, buf.as_ptr() as *const libc::c_void, (n.max(0) as usize).min(buf.len() - 1));
    }
}

pub fn run_thread(cpu: &mut Cpu) {
    crate::signals::enter_thread();
    CURRENT_CPU.with(|c| c.set(cpu as *mut Cpu as usize));
    EXIT_REQUESTED.with(|f| f.set(false));
    let key = cpu as *mut Cpu as usize;
    CPUS.lock().unwrap().push(key);
    crate::suspend::register(cpu);
    crate::jit::run(cpu);
    crate::suspend::unregister();
    CPUS.lock().unwrap().retain(|&k| k != key);
    CURRENT_CPU.with(|c| c.set(0));
    crate::signals::leave_thread();
}

extern "C" fn dump_threads(_: i32) {
    crate::workq::dump_log();
    // Best effort, racy by design: this is a debugging aid.
    let list = CPUS.try_lock().map(|g| g.clone()).unwrap_or_default();
    for (i, &p) in list.iter().enumerate() {
        let cpu = unsafe { &*(p as *const Cpu) };
        let me = CURRENT_CPU.with(|c| c.get()) == p;
        eprintln!("=== guest thread {i}{}: pc {:#x} {}  lr {}", if me { " (THIS THREAD)" } else { "" }, cpu.pc, crate::symbols::describe(cpu.pc), crate::symbols::describe(cpu.x[30]));
        eprintln!("{}", cpu.dump());
        for i in 0..14u64 {
            let a = cpu.pc.wrapping_sub(10 * 4) + i * 4;
            if let Some(w) = crate::guestmem::read_u64(a & !7) {
                let insn = if a & 4 != 0 { (w >> 32) as u32 } else { w as u32 };
                eprintln!("  {} {:#x}: {:08x}  {}", if a == cpu.pc { "=>" } else { "  " }, a, insn, disasm(insn));
            }
        }
        crate::symbols::backtrace(cpu);
        for r in [0usize, 1, 19, 20, 21, 22] {
            if let Some(v) = crate::guestmem::read_u64(cpu.x[r]) {
                let v2 = crate::guestmem::read_u64(cpu.x[r] + 8).unwrap_or(0);
                eprintln!("  [x{r}] = {:#x} {:#x}", v, v2);
            }
        }
    }
}

pub fn install_debug_handler() {
    unsafe { libc::signal(libc::SIGUSR1, dump_threads as usize) };
    unsafe { libc::signal(libc::SIGUSR2, dump_current as usize) };
    if std::env::var_os("MACLATOR_DUMP_ON_FAULT").is_some() {
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = fault_dump as *const () as usize;
            action.sa_flags = libc::SA_SIGINFO;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGSEGV, &action, std::ptr::null_mut());
            libc::sigaction(libc::SIGBUS, &action, std::ptr::null_mut());
        }
    } else {
        report_faults(libc::SIGSEGV);
        report_faults(libc::SIGBUS);
    }
}

/// What the default action of SIGSEGV and SIGBUS is for a guest: `report_fault`.
pub fn report_faults(sig: i32) {
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = report_fault as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(sig, &action, std::ptr::null_mut());
    }
}

/// Say on stderr and in the log that the process crashes, then let it crash as it would have: same
/// signal, same crash report from macOS. Runs in a signal handler, so it doesn't allocate or lock.
extern "C" fn report_fault(sig: i32, info: *mut libc::siginfo_t, _context: *mut libc::c_void) {
    use std::io::Write;
    let saved_errno = unsafe { *libc::__error() };
    unsafe { libc::signal(sig, libc::SIG_DFL) };
    let name = if sig == libc::SIGBUS { "SIGBUS" } else { "SIGSEGV" };
    let (code, address) = if info.is_null() { (0, 0) } else { unsafe { ((*info).si_code, (*info).si_addr as u64) } };
    const SI_USER: i32 = 0x10001;
    let cpu = CURRENT_CPU.with(|c| c.get()) as *const Cpu;
    // Translated code only stores the pc when it leaves a block, hence "near".
    let pc = if cpu.is_null() { 0 } else { unsafe { std::ptr::read_volatile(std::ptr::addr_of!((*cpu).pc)) } };
    let mut line = [0u8; 160];
    let mut rest = &mut line[..];
    let _ = match code {
        // Sent with kill(), or a fault at an address that x86-64 can't express.
        SI_USER | 0 => write!(rest, "maclator: crashed, {name} without an address"),
        _ => write!(rest, "maclator: crashed, {name} at address {address:#x}"),
    };
    let _ = if pc != 0 { writeln!(rest, ", near pc {pc:#x}") } else { writeln!(rest, ", not in a guest thread") };
    let length = 160 - rest.len();
    unsafe { libc::write(2, line.as_ptr() as *const libc::c_void, length) };
    crate::logtee::note_in_signal(&line[..length]);
    // A fault happens again on return, now with the default action; a signal that was sent doesn't.
    if matches!(code, SI_USER | 0) {
        unsafe { libc::raise(sig) };
    }
    unsafe { *libc::__error() = saved_errno };
}

// libc does not expose Darwin's ucontext_t. This prefix follows the public
// sys/_types/_ucontext.h layout; the x86_64 mcontext begins with a 16-byte
// exception state, followed by x86_thread_state64 (RIP is register 16).
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
#[repr(C)]
struct HostUContext {
    onstack: i32,
    sigmask: u32,
    stack: libc::stack_t,
    link: *mut libc::c_void,
    mcsize: usize,
    mcontext: *mut libc::c_void,
}

extern "C" fn fault_dump(sig: i32, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    // Helper processes often have stderr closed or /dev/null: write the dump to a file.
    unsafe {
        let path = format!("/tmp/maclator-fault-{}.log\0", libc::getpid());
        let fd = libc::open(path.as_ptr() as *const libc::c_char, libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o644);
        if fd >= 0 {
            libc::dup2(fd, 2);
        }
    }
    eprintln!("maclator: host signal {sig} in emulator; guest state:");
    // Always emit the current thread first: the registry mutex may be held by
    // another thread, especially in a fork child or during thread creation.
    dump_current(sig);
    unsafe {
        let address = if info.is_null() { std::ptr::null_mut() } else { (*info).si_addr };
        let code = if info.is_null() { 0 } else { (*info).si_code };
        let mut rip = 0u64;
        let mut rsp = 0u64;
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        if !context.is_null() {
            let uc = &*(context as *const HostUContext);
            if !uc.mcontext.is_null() && uc.mcsize >= 16 + 17 * 8 {
                let regs = (uc.mcontext as *const u8).add(16) as *const u64;
                rip = *regs.add(16);
                rsp = *regs.add(7);
            }
        }
        let mut buf = [0u8; 192];
        let n = libc::snprintf(
            buf.as_mut_ptr() as *mut libc::c_char,
            buf.len(),
            b"[host fault] pid=%d code=%d address=%p rip=%llx rsp=%llx\n\0".as_ptr() as *const libc::c_char,
            libc::getpid(), code, address, rip, rsp,
        );
        libc::write(2, buf.as_ptr() as *const libc::c_void, (n.max(0) as usize).min(buf.len() - 1));
    }
    dump_threads(sig);
    unsafe { libc::_exit(128 + sig) };
}

/// Handle an exit from interpreter/JIT. Returns false when the thread should stop.
pub fn handle_exit(cpu: &mut Cpu, e: Exit) -> bool {
    match e {
        Exit::Svc(_) => {
            crate::suspend::in_syscall(|| crate::syscalls::handle_svc(cpu));
            !EXIT_REQUESTED.with(|f| f.get())
        }
        Exit::IcInvalidate(addr) => {
            crate::jit::invalidate_range(addr & !63, 64);
            true
        }
        Exit::Brk(imm) => {
            crash(cpu, &format!("guest executed BRK #{imm:#x} (trap)"));
            false
        }
        Exit::Udf(insn) => {
            crash(cpu, &format!("guest executed undefined instruction {insn:#010x}"));
            false
        }
        Exit::Unimplemented(insn) => {
            crash(cpu, &format!("unimplemented instruction {insn:#010x}  {}", disasm(insn)));
            false
        }
    }
}

pub fn crash(cpu: &Cpu, why: &str) -> ! {
    crate::logtee::note(&format!("maclator: {why} at pc {:#x} {}", cpu.pc, crate::symbols::describe(cpu.pc)));
    eprintln!("\nmaclator: {why}");
    eprintln!("  at pc {:#x} {}", cpu.pc, crate::symbols::describe(cpu.pc));
    eprintln!("{}", cpu.dump());
    eprintln!("  lr {}", crate::symbols::describe(cpu.x[30]));
    let n: u64 = std::env::var("MACLATOR_DISAS").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let start = cpu.pc.wrapping_sub(n * 4);
    for i in 0..(n + 4) {
        let a = start + i * 4;
        if let Some(w) = crate::guestmem::read_u64(a & !7) {
            let insn = if a & 4 != 0 { (w >> 32) as u32 } else { w as u32 };
            eprintln!("  {} {:#x}: {:08x}  {}", if a == cpu.pc { "=>" } else { "  " }, a, insn, disasm(insn));
        }
    }
    crate::symbols::backtrace(cpu);
    // Strings materialised by ADRP+ADD just before the crash (crash messages).
    for i in 1..24u64 {
        let a = cpu.pc.wrapping_sub(i * 4);
        let (Some(w1), Some(w2)) = (read_insn(a), read_insn(a + 4)) else { continue };
        if w1 & 0x9F00_0000 == 0x9000_0000 && w2 & 0xFFC0_0000 == 0x9100_0000 && (w1 & 31) == ((w2 >> 5) & 31) {
            let immlo = ((w1 >> 29) & 3) as u64;
            let immhi = ((w1 >> 5) & 0x7ffff) as u64;
            let imm = (((immhi << 2) | immlo) << 43) as i64 >> 31;
            let page = (a & !0xfff).wrapping_add(imm as u64);
            let target = page + ((w2 >> 10) & 0xfff) as u64;
            let mut b = [0u8; 160];
            if crate::guestmem::read(target, &mut b) {
                let len = b.iter().position(|&c| c == 0).unwrap_or(0);
                if len >= 6 && b[..len].iter().all(|&c| (0x20..0x7f).contains(&c)) {
                    eprintln!("  message? \"{}\"", String::from_utf8_lossy(&b[..len]));
                }
            }
        }
    }
    // Registers that look like C strings often carry the crash reason.
    for i in 0..31 {
        let mut b = [0u8; 96];
        if crate::guestmem::read(cpu.x[i], &mut b) {
            let len = b.iter().position(|&c| c == 0).unwrap_or(0);
            if len >= 6 && b[..len].iter().all(|&c| (0x20..0x7f).contains(&c) || c == b'\n') {
                eprintln!("  x{i} -> \"{}\"", String::from_utf8_lossy(&b[..len]));
            }
        }
    }
    std::process::exit(134);
}

fn read_insn(a: u64) -> Option<u32> {
    let w = crate::guestmem::read_u64(a & !7)?;
    Some(if a & 4 != 0 { (w >> 32) as u32 } else { w as u32 })
}

/// Plain interpreter loop (used by `--interp` and as the reference path).
pub fn interp_loop(cpu: &mut Cpu) {
    loop {
        crate::suspend::checkpoint();
        if let Err(errno) = crate::signals::poll(cpu) {
            crash(cpu, &format!("guest signal delivery failed: errno {errno}"));
        }
        match interp::step(cpu) {
            Ok(()) => {}
            Err(e) => {
                if !handle_exit(cpu, e) {
                    return;
                }
            }
        }
    }
}
