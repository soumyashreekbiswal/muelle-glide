//! Muelle Glide's hook: the part that runs inside the app windows.
//!
//! Muelle keeps Windows' own transitions off on every app window so that its
//! Genie is the only minimize animation. The same switch also takes away the
//! maximize, restore and close animations. So this turns it back on right
//! before Windows changes the window, and makes sure it is off for a minimize:
//!
//! - `HCBT_MINMAX` comes inside `ShowWindow`, before a maximize or a restore.
//! - `WM_WINDOWPOSCHANGING` comes before a window goes from the screen, whether
//!   its program destroys it at once or, as browsers do, hides it first.
//!
//! It runs in other programs, so it allocates nothing, never waits, and calls
//! nothing that can fail but Win32, whose errors it ignores.

#![no_std]
#![crate_type = "cdylib"]

use core::{
    ffi::c_void,
    mem::transmute,
    ptr::null_mut,
    sync::atomic::{AtomicPtr, Ordering},
};

type Hwnd = *mut c_void;
type SetAttribute = unsafe extern "system" fn(Hwnd, u32, *const c_void, u32) -> i32;

#[link(name = "user32")]
unsafe extern "system" {
    fn CallNextHookEx(hook: *mut c_void, code: i32, w: usize, l: isize) -> isize;
    fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
    fn GetAncestor(hwnd: Hwnd, flags: u32) -> Hwnd;
    fn GetWindow(hwnd: Hwnd, command: u32) -> Hwnd;
    fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
    fn InternalGetWindowText(hwnd: Hwnd, text: *mut u16, max: i32) -> i32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn PostMessageW(hwnd: Hwnd, message: u32, w: usize, l: isize) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

const HC_ACTION: i32 = 0;
const HCBT_MINMAX: i32 = 1;
const GA_ROOT: u32 = 2;
const GW_OWNER: u32 = 4;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const WS_EX_APPWINDOW: u32 = 0x4_0000;
const WS_EX_NOACTIVATE: u32 = 0x800_0000;
const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;

const WM_WINDOWPOSCHANGING: u32 = 0x46;
const SWP_HIDEWINDOW: u32 = 0x80;

/// `glide.rs` has the same two.
const HELPER_CLASS: [u16; 12] = wide(b"MuelleGlide\0");
const ANIMATING: u32 = 0x8001;

/// `CWPSTRUCT`, for the one message read here.
#[repr(C)]
struct Sent {
    position: *const Position,
    w: usize,
    message: u32,
    window: Hwnd,
}

/// `WINDOWPOS`
#[repr(C)]
struct Position {
    window: Hwnd,
    after: Hwnd,
    place: [i32; 4],
    flags: u32,
}

const fn wide<const N: usize>(text: &[u8; N]) -> [u16; N] {
    let mut out = [0; N];
    let mut index = 0;
    while index < N {
        out[index] = text[index] as u16;
        index += 1;
    }
    out
}

/// # Safety
///
/// Called by Windows as a `WH_CBT` hook procedure, with its arguments.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn muelle_glide_proc(code: i32, w: usize, l: isize) -> isize {
    // SAFETY: Win32 calls on a window handle from Windows; all tolerate a
    // stale one. The hook call is passed on unchanged.
    unsafe {
        if code == HCBT_MINMAX {
            let window = w as Hwnd;
            match l & 0xFFFF {
                // SW_SHOWMINIMIZED, SW_MINIMIZE, SW_SHOWMINNOACTIVE, SW_FORCEMINIMIZE
                2 | 6 | 7 | 11 if is_app_window(window) => set_transitions(window, false),
                // SW_SHOWNORMAL, SW_SHOWMAXIMIZED, SW_SHOWNOACTIVATE, SW_RESTORE.
                // One coming back from minimized is Muelle's.
                1 | 3 | 4 | 9 if IsIconic(window) == 0 && is_app_window(window) => animate(window),
                _ => {}
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}

/// Sees every message sent to the thread's windows, so all but one have to
/// leave after a single comparison.
///
/// # Safety
///
/// Called by Windows as a `WH_CALLWNDPROC` hook procedure, with its arguments.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn muelle_glide_sent_proc(code: i32, w: usize, l: isize) -> isize {
    // SAFETY: `l` is the message Windows is about to deliver, and this one
    // carries a `WINDOWPOS`. The hook call is passed on unchanged.
    unsafe {
        let sent = l as *const Sent;
        if code == HC_ACTION && (*sent).message == WM_WINDOWPOSCHANGING {
            let (window, position) = ((*sent).window, (*sent).position);
            if !position.is_null()
                && (*position).flags & SWP_HIDEWINDOW != 0
                // A minimized one shows nothing to animate.
                && IsIconic(window) == 0
                && is_app_window(window)
            {
                animate(window);
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}

/// Lets Windows animate what it does to `window` next. The helper turns that
/// off again afterwards; without it the window stays as Muelle left it.
unsafe fn animate(window: Hwnd) {
    // SAFETY: Tolerates a stale window; the message is only posted.
    unsafe {
        let helper = FindWindowW(HELPER_CLASS.as_ptr(), null_mut());
        if !helper.is_null() && PostMessageW(helper, ANIMATING, window as usize, 0) != 0 {
            set_transitions(window, true);
        }
    }
}

/// The windows Muelle lists, and so turns the transitions of off
/// (`is_app_window` in its `tracker.rs`): any other keeps its own.
unsafe fn is_app_window(window: Hwnd) -> bool {
    // SAFETY: Read-only queries.
    unsafe {
        if GetAncestor(window, GA_ROOT) != window || IsWindowVisible(window) == 0 {
            return false;
        }
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if style & WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        let secondary =
            style & WS_EX_NOACTIVATE != 0 || !GetWindow(window, GW_OWNER).is_null();
        if secondary && style & WS_EX_APPWINDOW == 0 {
            return false;
        }
        let mut title = [0; 2];
        InternalGetWindowText(window, title.as_mut_ptr(), 2) > 0
    }
}

unsafe fn set_transitions(window: Hwnd, enabled: bool) {
    static FOUND: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
    // SAFETY: The address is `DwmSetWindowAttribute`, of that signature, in a
    // library the program itself keeps loaded. The value outlives the call.
    unsafe {
        let mut address = FOUND.load(Ordering::Relaxed);
        if address.is_null() {
            const DWMAPI: [u16; 11] = wide(b"dwmapi.dll\0");
            let module = GetModuleHandleW(DWMAPI.as_ptr());
            if module.is_null() {
                return;
            }
            address = GetProcAddress(module, c"DwmSetWindowAttribute".as_ptr().cast());
            if address.is_null() {
                return;
            }
            FOUND.store(address, Ordering::Relaxed);
        }
        let set = transmute::<*mut c_void, SetAttribute>(address);
        let disabled = i32::from(!enabled);
        set(window, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const disabled).cast(), 4);
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    // Nothing here panics; the compiler asks for it.
    loop {}
}
