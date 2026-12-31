//! Test only: an ordinary pink app window (or, with "dock", a stand-in for
//! Muelle's window). Closes by itself after a minute and a half.
//! "hides": hides when told to close and ends a second later, as browsers do.
#![windows_subsystem = "windows"]
use std::ffi::c_void;
use std::ptr::{null, null_mut};

type H = *mut c_void;

#[repr(C)]
struct Class {
    style: u32,
    proc: unsafe extern "system" fn(H, u32, usize, isize) -> isize,
    extra: [i32; 2],
    instance: H,
    icon: H,
    cursor: H,
    brush: H,
    menu: *const u16,
    name: *const u16,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn CreateWindowExW(e: u32, c: *const u16, t: *const u16, s: u32, x: i32, y: i32, w: i32, h: i32, p: H, m: H, i: H, l: H) -> H;
    fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut [u64; 6], h: H, a: u32, b: u32) -> i32;
    fn DispatchMessageW(m: *const [u64; 6]) -> isize;
    fn PostQuitMessage(code: i32);
    fn SetTimer(h: H, id: usize, ms: u32, p: H) -> usize;
    fn GetSystemMetrics(i: i32) -> i32;
    fn SetProcessDPIAware() -> i32;
    fn SetWindowPos(h: H, after: H, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
}
#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateSolidBrush(color: u32) -> H;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> H;
}

unsafe extern "system" fn proc(h: H, m: u32, w: usize, l: isize) -> isize {
    unsafe {
        match m {
            // "slow": an app that takes long to lay itself out at a new size.
            0x05 if std::env::args().any(|a| a == "slow") => {
                std::thread::sleep(std::time::Duration::from_millis(700));
                DefWindowProcW(h, m, w, l)
            }
            0x10 if std::env::args().any(|a| a == "hides") => {
                // SWP_HIDEWINDOW, NOACTIVATE, NOZORDER, NOMOVE, NOSIZE
                SetWindowPos(h, null_mut(), 0, 0, 0, 0, 0x97);
                SetTimer(h, 1, 1_000, null_mut());
                0
            }
            0x02 | 0x113 => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn main() {
    let dock = std::env::args().any(|a| a == "dock");
    let class = wide(if dock { "GlideTestDock" } else { "GlideTarget" });
    unsafe {
        SetProcessDPIAware();
        LoadLibraryW(wide("dwmapi.dll").as_ptr());
        RegisterClassW(&Class {
            style: 0,
            proc,
            extra: [0; 2],
            instance: null_mut(),
            icon: null_mut(),
            cursor: null_mut(),
            brush: CreateSolidBrush(0xC800FF),
            menu: null(),
            name: class.as_ptr(),
        });
        let (x, y) = (GetSystemMetrics(0) / 2 - 400, GetSystemMetrics(1) / 2 - 250);
        // The stand-in dock is never shown; the target is topmost, to be measured.
        let (ex, style) = if dock { (0x80, 0x8000_0000) } else { (8, 0x10CF_0000) };
        let window = CreateWindowExW(ex, class.as_ptr(), wide("Glide test").as_ptr(), style, x, y, 800, 500, null_mut(), null_mut(), null_mut(), null_mut());
        SetTimer(window, 1, 90_000, null_mut());
        let mut message = [0; 6];
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}
