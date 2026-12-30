//! Guest signal delivery: what the guest's registers, stack and mask look like before, in and after a handler.

use crate::{engine, signals};
use libc::*;
use maclator_core::cpu::Cpu;
use std::sync::{Mutex, MutexGuard};

const PC: u64 = 0x4000;
const HANDLER: u64 = 0x1000;
const TRAMPOLINE: u64 = 0x2000;
/// `infostyle` of a sigreturn from an SA_SIGINFO-style frame, and of siglongjmp leaving the alternate stack.
const UC_FLAVOR: i32 = 30;
const UC_RESET_ALT_STACK: i32 = 0x8000_0000u32 as i32;

/// Dispositions are the process's, so tests take turns.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

struct Guest {
    cpu: Box<Cpu>,
    stack: Vec<u64>,
    before: ([u64; 32], u64),
    _turn: MutexGuard<'static, ()>,
}

/// The two things a handler needs to return.
#[derive(Clone, Copy)]
struct Frame {
    ucontext: u64,
    token: u64,
}

fn bit(signal: i32) -> u32 {
    1 << (signal - 1)
}

fn mask() -> u32 {
    let mut m = 0;
    unsafe { pthread_sigmask(SIG_SETMASK, std::ptr::null(), &mut m) };
    m
}

fn handle(signal: i32, mask: u32, flags: i32) {
    let mut action = [0u8; 24];
    action[..8].copy_from_slice(&HANDLER.to_le_bytes());
    action[8..16].copy_from_slice(&TRAMPOLINE.to_le_bytes());
    action[16..20].copy_from_slice(&mask.to_le_bytes());
    action[20..].copy_from_slice(&flags.to_le_bytes());
    signals::sigaction(signal, action.as_ptr() as u64, 0).unwrap();
}

/// Call the host handler that `signals.rs` installed, as the kernel would.
fn send(signal: i32) {
    let handler = installed(signal).expect("no host handler").sa_sigaction;
    let handler: extern "C" fn(i32, *mut siginfo_t, *mut c_void) = unsafe { std::mem::transmute(handler) };
    handler(signal, std::ptr::null_mut(), std::ptr::null_mut());
}

impl Guest {
    fn new() -> Guest {
        let turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        signals::enter_thread();
        let stack = vec![0u64; 1 << 20];
        let mut cpu = Cpu::new();
        for i in 0..31 {
            cpu.x[i] = i as u64 * 3;
        }
        cpu.x[31] = (stack.as_ptr() as u64 + stack.len() as u64 * 8) & !15;
        cpu.pc = PC;
        engine::take_requests();
        Guest { before: (cpu.x, cpu.pc), cpu, stack, _turn: turn }
    }

    /// Deliver what is pending; the guest is then about to run the handler for `signal`.
    fn enter_handler(&mut self, signal: i32) -> Frame {
        signals::poll(&mut self.cpu).unwrap();
        assert_eq!((self.cpu.pc, self.cpu.x[0], self.cpu.x[2]), (TRAMPOLINE, HANDLER, signal as u64));
        Frame { ucontext: self.cpu.x[4], token: self.cpu.x[5] }
    }

    fn sigreturn(&mut self, frame: Frame) -> Result<(), i32> {
        signals::sigreturn(&mut self.cpu, frame.ucontext, UC_FLAVOR, frame.token)
    }

    fn is_back(&self) -> bool {
        (self.cpu.x, self.cpu.pc) == self.before
    }

    /// Leave a handler as siglongjmp does: registers and mask restored, no sigreturn.
    fn jump_back(&mut self) {
        (self.cpu.x, self.cpu.pc) = self.before;
        signals::set_mask(0);
    }
}

#[test]
fn a_handler_runs_and_returns() {
    let mut g = Guest::new();
    handle(SIGINT, bit(SIGTERM), 0);
    signals::poll(&mut g.cpu).unwrap();
    assert!(g.is_back(), "nothing is pending yet");

    send(SIGINT);
    assert_eq!(engine::take_requests(), 1, "translated code must be asked to come back");
    let frame = g.enter_handler(SIGINT);
    assert_eq!(mask(), bit(SIGINT) | bit(SIGTERM));

    assert_eq!(g.sigreturn(Frame { token: frame.token ^ 1, ..frame }), Err(EINVAL));
    g.sigreturn(frame).unwrap();
    assert!(g.is_back());
    assert_eq!(mask(), 0);
    assert_eq!(g.sigreturn(frame), Err(EINVAL), "a frame is good for one return");
}

#[test]
fn a_blocked_signal_waits() {
    let mut g = Guest::new();
    handle(SIGINT, 0, 0);
    signals::set_mask(bit(SIGINT));
    send(SIGINT);
    signals::poll(&mut g.cpu).unwrap();
    assert!(g.is_back());
    signals::set_mask(0);
    let frame = g.enter_handler(SIGINT);
    g.sigreturn(frame).unwrap();
}

#[test]
fn handlers_left_by_siglongjmp_do_not_add_up() {
    let mut g = Guest::new();
    handle(SIGINT, 0, 0);
    for _ in 0..5000 {
        send(SIGINT);
        g.enter_handler(SIGINT);
        g.jump_back();
    }
    send(SIGINT);
    let frame = g.enter_handler(SIGINT);
    g.sigreturn(frame).unwrap();
    assert!(g.is_back());
}

#[test]
fn an_outer_handler_returns_after_an_inner_one_was_left() {
    let mut g = Guest::new();
    handle(SIGINT, 0, 0);
    handle(SIGUSR1, 0, 0);
    send(SIGINT);
    let outer = g.enter_handler(SIGINT);
    let outer_sp = g.cpu.x[31];
    g.cpu.pc = 0x5000;
    send(SIGUSR1);
    let inner = g.enter_handler(SIGUSR1);
    assert!(g.cpu.x[31] < outer_sp, "nested on the same stack");
    g.sigreturn(outer).unwrap();
    assert!(g.is_back());
    assert_eq!(g.sigreturn(inner), Err(EINVAL), "it was above the outer one");
}

#[test]
fn the_alternate_stack_is_used_and_released() {
    let mut g = Guest::new();
    let alternate = vec![0u64; 1 << 16];
    let range = alternate.as_ptr() as u64..alternate.as_ptr() as u64 + alternate.len() as u64 * 8;
    let mut stack = [0u8; 24];
    stack[..8].copy_from_slice(&range.start.to_le_bytes());
    stack[8..16].copy_from_slice(&(range.end - range.start).to_le_bytes());
    signals::sigaltstack(stack.as_ptr() as u64, 0).unwrap();
    handle(SIGUSR2, 0, SA_ONSTACK);
    for _ in 0..3 {
        send(SIGUSR2);
        g.enter_handler(SIGUSR2);
        assert!(range.contains(&g.cpu.x[31]));
        assert_eq!(signals::sigaltstack(stack.as_ptr() as u64, 0), Err(EPERM), "in use");
        // macOS's siglongjmp tells the kernel that the stack is free again.
        signals::sigreturn(&mut g.cpu, 0, UC_RESET_ALT_STACK, 0).unwrap();
        g.jump_back();
    }
}

#[test]
fn resethand_and_default_action() {
    let mut g = Guest::new();
    handle(SIGTERM, 0, SA_RESETHAND);
    send(SIGTERM);
    let frame = g.enter_handler(SIGTERM);
    assert_eq!(installed(SIGTERM).unwrap().sa_sigaction, 0, "back to the default");
    g.sigreturn(frame).unwrap();

    handle(SIGTERM, 0, 0);
    send(SIGTERM);
    signals::sigaction(SIGTERM, [0u8; 24].as_ptr() as u64, 0).unwrap();
    signals::poll(&mut g.cpu).unwrap();
    assert!(g.is_back());
    assert_eq!(raised(), SIGTERM, "the default action is the host's");
}

#[test]
fn only_restartable_calls_restart() {
    let mut g = Guest::new();
    handle(SIGINT, 0, SA_RESTART);
    assert!(!signals::should_restart(3), "nothing is pending");
    send(SIGINT);
    for call in [3, 4, 7, 27, 29, 30, 120, 121, 396, 397, 400, 401, 403, 404, 411, 412] {
        assert!(signals::should_restart(call), "{call}");
    }
    for call in [111, 410, 230, 363] {
        assert!(!signals::should_restart(call), "{call}"); // sigsuspend, poll, kevent
    }
    g.enter_handler(SIGINT);
}

#[test]
fn thread_suspension_stays_out_of_the_guests_hands() {
    let mut g = Guest::new();
    let suspend = crate::suspend::SIG_SUSPEND;
    handle(suspend, 0, 0);
    assert!(installed(suspend).is_none(), "the guest's handler must not replace Maclator's");
    handle(SIGINT, !0, 0);
    send(SIGINT);
    let frame = g.enter_handler(SIGINT);
    assert_eq!(mask() & bit(suspend), 0, "a handler's mask must not block it");
    g.sigreturn(frame).unwrap();
}

#[test]
fn helper_threads_take_no_signals_but_do_not_pass_that_on() {
    let _g = Guest::new();
    signals::set_mask(bit(SIGUSR1));
    {
        let _blocked = signals::block_in_this_thread();
        for signal in 1..32 {
            let open = matches!(signal, SIGILL | SIGTRAP | SIGFPE | SIGBUS | SIGSEGV | SIGINFO);
            assert_eq!(mask() & bit(signal) == 0, open, "signal {signal}");
        }
        assert_eq!(signals::mask_to_inherit(), bit(SIGUSR1));
    }
    assert_eq!(mask(), bit(SIGUSR1));
    signals::set_mask(bit(SIGTERM));
    assert_eq!(signals::mask_to_inherit(), bit(SIGTERM));
}
