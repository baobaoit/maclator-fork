//! Displays with a fractional scale, such as 1920x1080 shown as 1600x900: apps get a shim that makes the
//! arm64 AppKit align to whole points, as the x86-64 one does. See docs/DISPLAY-SCALE.md.

const SHIM_NAME: &str = "libmclscale.dylib";
/// Internal option: `maclator --fractional-display` exits with 0 if a display has a fractional scale.
pub const QUERY: &str = "--fractional-display";

pub fn shim_path() -> Option<String> {
    crate::gpu::find(SHIM_NAME).map(|p| p.to_string_lossy().into_owned())
}

/// Add the shim to the environment of an app if it is needed. `MACLATOR_SCALE_SHIM=0` prevents it.
pub fn inject(envp: &mut Vec<String>, exe: &str) {
    if !exe.contains(".app/Contents/") || std::env::var("MACLATOR_SCALE_SHIM").is_ok_and(|v| v == "0") {
        return;
    }
    let Some(shim) = shim_path() else { return };
    // In another process, because the host's CoreGraphics must not connect to the window server in the
    // process where the guest's will.
    let Ok(me) = std::env::current_exe() else { return };
    let fractional = std::process::Command::new(me).arg(QUERY).env_remove("DYLD_INSERT_LIBRARIES").status().is_ok_and(|s| s.success());
    if fractional {
        crate::gpu::insert_library(envp, &shim);
    }
}

/// The exit status for `QUERY`.
pub fn query() -> i32 {
    type Mode = *mut libc::c_void;
    unsafe {
        let path = c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics";
        let cg = libc::dlopen(path.as_ptr(), libc::RTLD_NOW);
        if cg.is_null() {
            return 2;
        }
        let symbol = |name: &std::ffi::CStr| libc::dlsym(cg, name.as_ptr());
        let names = [c"CGGetActiveDisplayList", c"CGDisplayCopyDisplayMode", c"CGDisplayModeGetWidth", c"CGDisplayModeGetPixelWidth"];
        let [list, mode, width, pixels] = names.map(symbol);
        if [list, mode, width, pixels].iter().any(|p| p.is_null()) {
            return 2;
        }
        let list: extern "C" fn(u32, *mut u32, *mut u32) -> i32 = std::mem::transmute(list);
        let mode: extern "C" fn(u32) -> Mode = std::mem::transmute(mode);
        let width: extern "C" fn(Mode) -> usize = std::mem::transmute(width);
        let pixels: extern "C" fn(Mode) -> usize = std::mem::transmute(pixels);
        let (mut displays, mut count) = ([0u32; 32], 0u32);
        if list(32, displays.as_mut_ptr(), &mut count) != 0 {
            return 2;
        }
        let fractional = displays[..count as usize].iter().any(|&d| {
            let m = mode(d);
            !m.is_null() && width(m) != 0 && pixels(m) % width(m) != 0
        });
        if fractional { 0 } else { 1 }
    }
}
