//! Muelle Glide: gives windows back their smooth maximize, restore and close
//! while Muelle's Genie effect is on. A program of its own, so Muelle's
//! updates leave it alone.
//!
//! It works only while Muelle runs with the Genie on (and Windows' animation
//! effects are on); otherwise nothing is hooked and it sleeps. It waits for
//! events: Muelle's settings file changing, Muelle closing, another window
//! coming to the front. The only thing it looks for on a clock is Muelle
//! starting, every few seconds while it is not running.
//!
//! `glide_hook.dll` (see `hook.rs`) goes on the threads of app windows one by
//! one, never on the whole desktop, as Muelle's own does and for the same
//! reason: an anti-cheat can crash a game that is sent a hook. Games, 32-bit
//! programs and those run as administrator are left alone.
//!
//! `muelle-glide.exe --quit` closes it.

#![windows_subsystem = "windows"]

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    fs,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::SystemTime,
};

type Handle = *mut c_void;
type Hwnd = *mut c_void;
type HookProc = unsafe extern "system" fn(i32, usize, isize) -> isize;
type EventProc = unsafe extern "system" fn(Handle, u32, Hwnd, i32, i32, u32, u32);
type WindowProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;
type SetAttribute = unsafe extern "system" fn(Hwnd, u32, *const c_void, u32) -> i32;

#[repr(C)]
struct WindowClass {
    style: u32,
    procedure: Option<WindowProc>,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    brush: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct Message {
    hwnd: Hwnd,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    x: i32,
    y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, message: u32, w: usize, l: isize) -> isize;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn EnumWindows(each: unsafe extern "system" fn(Hwnd, isize) -> i32, param: isize) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> Hwnd;
    fn GetWindowThreadProcessId(hwnd: Hwnd, process: *mut u32) -> u32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn KillTimer(hwnd: Hwnd, id: usize) -> i32;
    fn MsgWaitForMultipleObjectsEx(
        count: u32,
        handles: *const Handle,
        timeout: u32,
        wake: u32,
        flags: u32,
    ) -> u32;
    fn PeekMessageW(message: *mut Message, hwnd: Hwnd, first: u32, last: u32, remove: u32) -> i32;
    fn PostMessageW(hwnd: Hwnd, message: u32, w: usize, l: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn SetTimer(hwnd: Hwnd, id: usize, milliseconds: u32, procedure: *const c_void) -> usize;
    fn SetWinEventHook(
        first: u32,
        last: u32,
        module: Handle,
        procedure: EventProc,
        process: u32,
        thread: u32,
        flags: u32,
    ) -> Handle;
    fn SetWindowsHookExW(kind: i32, procedure: HookProc, module: Handle, thread: u32) -> Handle;
    fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, flags: u32) -> i32;
    fn UnhookWinEvent(hook: Handle) -> i32;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CloseHandle(handle: Handle) -> i32;
    fn CreateMutexW(security: *const c_void, owner: i32, name: *const u16) -> Handle;
    fn FindCloseChangeNotification(change: Handle) -> i32;
    fn FindFirstChangeNotificationW(folder: *const u16, subfolders: i32, filter: u32) -> Handle;
    fn FindNextChangeNotification(change: Handle) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn GetLastError() -> u32;
    fn GetProcAddress(module: Handle, name: *const u8) -> Handle;
    fn IsWow64Process(process: Handle, wow64: *mut i32) -> i32;
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> Handle;
    fn OpenThread(access: u32, inherit: i32, thread: u32) -> Handle;
    fn QueryFullProcessImageNameW(p: Handle, flags: u32, name: *mut u16, size: *mut u32) -> i32;
    fn WaitForSingleObject(handle: Handle, timeout: u32) -> u32;
}

/// `hook.rs` has the same two.
const CLASS: &str = "MuelleGlide";
const ANIMATING: u32 = 0x8001;

const WM_DESTROY: u32 = 0x02;
const WM_CLOSE: u32 = 0x10;
const WM_QUIT: u32 = 0x12;
const WM_SETTINGCHANGE: u32 = 0x1A;
const WM_TIMER: u32 = 0x113;
const HWND_BROADCAST: Hwnd = 0xFFFF as Hwnd;
const WH_CALLWNDPROC: i32 = 4;
const WH_CBT: i32 = 5;
const EVENT_SYSTEM_FOREGROUND: u32 = 3;
const WINEVENT_SKIPOWNPROCESS: u32 = 2;
const SYNCHRONIZE: u32 = 0x10_0000;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const WAIT_TIMEOUT: u32 = 0x102;
const WAIT_FAILED: u32 = 0xFFFF_FFFF;
const INFINITE: u32 = 0xFFFF_FFFF;
const DWMWA_TRANSITIONS_FORCEDISABLED: u32 = 3;

/// Windows' animation is over about 250 ms after the command.
const SETTLE_TIMER: usize = 1;
const SETTLE_MS: u32 = 400;
/// How often to look for Muelle while it is not running.
const LOOK_MS: u32 = 5_000;

/// The folders game launchers install into, as in Muelle; lowercase.
const GAME_FOLDERS: [&str; 9] = [
    r"\steamapps\common\",
    r"\epic games\",
    r"\riot games\",
    r"\riot vanguard\",
    r"\xboxgames\",
    r"\ea games\",
    r"\ubisoft game launcher\games\",
    r"\gog galaxy\games\",
    r"\rockstar games\",
];
/// Windows' own panels and dialog hosts, which Muelle does not list.
const SYSTEM_HOSTS: [&str; 5] = [
    r"\windows\systemapps\",
    r"\windows\system32\pickerhost.exe",
    r"\windows\system32\filepickeruihost.exe",
    r"\windows\system32\openwith.exe",
    r"\windows\system32\credentialuibroker.exe",
];

/// The two procedures of `hook.rs`, on one thread.
struct Hook {
    hooks: [Handle; 2],
    /// Tells a thread that ended from another given the same id later.
    thread: Handle,
}

impl Hook {
    fn release(&self) {
        // SAFETY: Our own hooks and handle, released once, as it is dropped
        // from the list.
        unsafe {
            for hook in self.hooks {
                UnhookWindowsHookEx(hook);
            }
            CloseHandle(self.thread);
        }
    }
}

struct Glide {
    window: Hwnd,
    library: Handle,
    /// Each with the kind of hook it is for.
    procedures: [(i32, HookProc); 2],
    set_attribute: SetAttribute,
    /// Muelle's window class and settings file; other ones in tests.
    dock_class: Vec<u16>,
    config: PathBuf,
    /// Tests hook this process alone.
    only: Option<u32>,
    /// Muelle's process, null while it is not running.
    dock: Handle,
    dock_id: u32,
    genie: bool,
    config_seen: Option<(SystemTime, u64)>,
    /// Null while there is nothing to do.
    events: Handle,
    hooks: HashMap<u32, Hook>,
    /// Windows whose animation is running, to turn off again.
    settling: Vec<Hwnd>,
}

thread_local! {
    static GLIDE: RefCell<Option<Glide>> = const { RefCell::new(None) };
}

fn with_glide(action: impl FnOnce(&mut Glide)) {
    GLIDE.with(|cell| {
        if let Ok(mut glide) = cell.try_borrow_mut()
            && let Some(glide) = glide.as_mut()
        {
            action(glide);
        }
    });
}

fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Muelle's `"genie"` setting; on unless it says otherwise, as in Muelle.
fn genie_in(config: &str) -> bool {
    config
        .split_once("\"genie\"")
        .and_then(|(_, rest)| rest.trim_start().strip_prefix(':'))
        .is_none_or(|value| !value.trim_start().starts_with("false"))
}

/// Whether the program at `image` must never be sent the hook.
fn is_left_alone(image: &str) -> bool {
    let image = image.to_ascii_lowercase();
    GAME_FOLDERS.iter().any(|folder| image.contains(folder))
        || SYSTEM_HOSTS.iter().any(|host| image.contains(host))
}

fn animations_enabled() -> bool {
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut enabled = 1i32;
    // SAFETY: `enabled` is a valid BOOL the call writes to.
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0) };
    enabled != 0
}

impl Glide {
    /// Starts or stops with Muelle and its Genie. Cheap to repeat.
    fn refresh(&mut self) {
        if self.dock.is_null() {
            self.find_dock();
        }
        self.read_config();
        let wanted = !self.dock.is_null() && self.genie && animations_enabled();
        if wanted && self.events.is_null() {
            self.start();
        } else if !wanted && !self.events.is_null() {
            self.stop();
        }
    }

    fn find_dock(&mut self) {
        // SAFETY: Read-only queries; the handle is closed in `dock_closed`.
        unsafe {
            let window = FindWindowW(self.dock_class.as_ptr(), null());
            let mut process = 0;
            if window.is_null() || GetWindowThreadProcessId(window, &raw mut process) == 0 {
                return;
            }
            self.dock = OpenProcess(SYNCHRONIZE, 0, process);
            self.dock_id = process;
        }
    }

    fn dock_closed(&mut self) {
        // SAFETY: Our own handle, closed once.
        unsafe { CloseHandle(self.dock) };
        self.dock = null_mut();
        self.refresh();
    }

    /// Reads the settings again only if the file changed: the folder has
    /// others. One being written keeps the last answer until it is there.
    fn read_config(&mut self) {
        let Ok(data) = fs::metadata(&self.config) else {
            return;
        };
        let seen = data.modified().ok().map(|time| (time, data.len()));
        if seen.is_some() && seen == self.config_seen {
            return;
        }
        if let Ok(config) = fs::read_to_string(&self.config)
            && !config.is_empty()
        {
            self.genie = genie_in(&config);
            self.config_seen = seen;
        }
    }

    fn start(&mut self) {
        // SAFETY: Callbacks of this program, on this thread; released in `stop`.
        unsafe {
            self.events = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                on_foreground,
                0,
                0,
                WINEVENT_SKIPOWNPROCESS,
            );
            let mut open: Vec<Hwnd> = Vec::new();
            EnumWindows(collect_visible, (&raw mut open) as isize);
            for window in open {
                self.follow(window);
            }
        }
    }

    fn stop(&mut self) {
        // Muelle sets the windows right itself when its Genie goes off or it
        // closes: nothing left to turn off here.
        self.settling.clear();
        // SAFETY: Our own hooks, timer and handles, released once.
        unsafe {
            KillTimer(self.window, SETTLE_TIMER);
            UnhookWinEvent(self.events);
            self.events = null_mut();
            for (_, hook) in self.hooks.drain() {
                hook.release();
            }
            // Prompts the programs to let go of the library now.
            PostMessageW(HWND_BROADCAST, 0, 0, 0);
        }
    }

    /// Hooks `window`'s thread, unless its program is to be left alone. The
    /// hooks cover every window of the thread, those it opens later too, and
    /// decide themselves which ones count.
    fn follow(&mut self, window: Hwnd) {
        // SAFETY: Queries that tolerate a stale window; the procedures are in
        // `library`, loaded for as long as this program runs.
        unsafe {
            let mut process = 0;
            let thread = GetWindowThreadProcessId(window, &raw mut process);
            if thread == 0
                || process == GetCurrentProcessId()
                || process == self.dock_id
                || self.only.is_some_and(|only| only != process)
            {
                return;
            }
            let ended = |hook: &Hook| WaitForSingleObject(hook.thread, 0) != WAIT_TIMEOUT;
            if self.hooks.get(&thread).is_some_and(|hook| !ended(hook)) {
                return;
            }
            // Another program in front for the first time: drop those that closed.
            self.hooks.retain(|_, hook| {
                let keep = !ended(hook);
                if !keep {
                    hook.release();
                }
                keep
            });
            if !may_hook(process) {
                return;
            }
            let handle = OpenThread(SYNCHRONIZE, 0, thread);
            if handle.is_null() {
                return;
            }
            // Fails for programs run as administrator, which are left alone.
            let hooks = self.procedures.map(|(kind, procedure)| {
                SetWindowsHookExW(kind, procedure, self.library, thread)
            });
            let hook = Hook { hooks, thread: handle };
            if hooks.contains(&null_mut()) {
                hook.release();
                return;
            }
            self.hooks.insert(thread, hook);
        }
    }

    /// `window` is maximizing, going back to its size or closing (`hook.rs`).
    fn animating(&mut self, window: Hwnd) {
        if self.events.is_null() {
            return;
        }
        if !self.settling.contains(&window) {
            self.settling.push(window);
        }
        // SAFETY: A timer on our own window; setting it again restarts it.
        unsafe { SetTimer(self.window, SETTLE_TIMER, SETTLE_MS, null()) };
    }

    /// Leaves the windows as Muelle had them: their transitions off.
    fn settle(&mut self) {
        // The Genie may have been turned off meanwhile.
        self.refresh();
        for window in std::mem::take(&mut self.settling) {
            // SAFETY: The value outlives the call; a closed window makes it
            // fail harmlessly. A minimized one is Muelle's.
            unsafe {
                if IsIconic(window) == 0 {
                    let disabled = 1i32;
                    (self.set_attribute)(
                        window,
                        DWMWA_TRANSITIONS_FORCEDISABLED,
                        (&raw const disabled).cast(),
                        4,
                    );
                }
            }
        }
    }
}

/// Whether `process` is a 64-bit program that may be sent the hook. One that
/// cannot be read might be a game, and is not.
fn may_hook(process: u32) -> bool {
    // SAFETY: Read-only queries on a handle closed here.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return false;
        }
        let mut path = [0u16; 1024];
        let mut length = path.len() as u32;
        let mut wow64 = 1;
        let read = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &raw mut length) != 0
            && IsWow64Process(handle, &raw mut wow64) != 0;
        CloseHandle(handle);
        read && wow64 == 0 && !is_left_alone(&String::from_utf16_lossy(&path[..length as usize]))
    }
}

unsafe extern "system" fn collect_visible(window: Hwnd, list: isize) -> i32 {
    // SAFETY: `list` is the vector `Glide::start` passes for this call.
    unsafe {
        if IsWindowVisible(window) != 0 {
            (*(list as *mut Vec<Hwnd>)).push(window);
        }
    }
    1
}

unsafe extern "system" fn on_foreground(
    _hook: Handle,
    _event: u32,
    window: Hwnd,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if !window.is_null() {
        with_glide(|glide| glide.follow(window));
    }
}

unsafe extern "system" fn window_proc(window: Hwnd, message: u32, w: usize, l: isize) -> isize {
    match message {
        ANIMATING => with_glide(|glide| glide.animating(w as Hwnd)),
        WM_TIMER if w == SETTLE_TIMER => {
            // SAFETY: Our own timer and window.
            unsafe { KillTimer(window, SETTLE_TIMER) };
            with_glide(Glide::settle);
        }
        // "Animation effects" turned on or off in Windows' settings.
        WM_SETTINGCHANGE => with_glide(Glide::refresh),
        // SAFETY: Our own window, on its thread.
        WM_CLOSE => unsafe {
            DestroyWindow(window);
        },
        // SAFETY: Ends this thread's message loop.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: Standard forwarding.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    0
}

/// Watches the folder of Muelle's settings; null if it cannot (Muelle was
/// never run): the look for Muelle then covers it.
fn watch(config: &Path) -> Handle {
    const FILE_NAME_OR_LAST_WRITE: u32 = 0x11;
    let Some(folder) = config.parent() else {
        return null_mut();
    };
    // SAFETY: The path is null-terminated and outlives the call.
    let change =
        unsafe { FindFirstChangeNotificationW(wide(folder).as_ptr(), 0, FILE_NAME_OR_LAST_WRITE) };
    if change as isize == -1 { null_mut() } else { change }
}

fn create(arguments: &[String]) -> Option<Glide> {
    let option = |name: &str| {
        let index = arguments.iter().position(|argument| argument == name)?;
        arguments.get(index + 1).cloned()
    };
    let config = option("--config").map(PathBuf::from).or_else(|| {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join(r"Muelle\config.json"))
    })?;
    let library = std::env::current_exe().ok()?.with_file_name("glide_hook.dll");
    let class = wide(CLASS);
    // SAFETY: Loads our own library and Windows' and looks up functions of the
    // signatures declared above; registers and creates a window never shown.
    unsafe {
        let library = LoadLibraryW(wide(library).as_ptr());
        let dwmapi = LoadLibraryW(wide("dwmapi.dll").as_ptr());
        if library.is_null() || dwmapi.is_null() {
            return None;
        }
        let resize = GetProcAddress(library, c"muelle_glide_proc".as_ptr().cast());
        let sent = GetProcAddress(library, c"muelle_glide_sent_proc".as_ptr().cast());
        let set_attribute = GetProcAddress(dwmapi, c"DwmSetWindowAttribute".as_ptr().cast());
        if resize.is_null() || sent.is_null() || set_attribute.is_null() {
            return None;
        }
        RegisterClassW(&WindowClass {
            style: 0,
            procedure: Some(window_proc),
            class_extra: 0,
            window_extra: 0,
            instance: null_mut(),
            icon: null_mut(),
            cursor: null_mut(),
            brush: null_mut(),
            menu: null(),
            name: class.as_ptr(),
        });
        const WS_EX_TOOLWINDOW: u32 = 0x80;
        const WS_POPUP: u32 = 0x8000_0000;
        // Top-level, not message-only: those miss WM_SETTINGCHANGE.
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        (!window.is_null()).then(|| Glide {
            window,
            library,
            procedures: [
                (WH_CBT, std::mem::transmute::<Handle, HookProc>(resize)),
                (WH_CALLWNDPROC, std::mem::transmute::<Handle, HookProc>(sent)),
            ],
            set_attribute: std::mem::transmute::<Handle, SetAttribute>(set_attribute),
            dock_class: wide(option("--dock").unwrap_or_else(|| "MuelleWindow".into())),
            config,
            only: option("--only").and_then(|process| process.parse().ok()),
            dock: null_mut(),
            dock_id: 0,
            genie: true,
            config_seen: None,
            events: null_mut(),
            hooks: HashMap::new(),
            settling: Vec::new(),
        })
    }
}

fn run() {
    const QS_ALLINPUT: u32 = 0x4FF;
    const MWMO_INPUTAVAILABLE: u32 = 4;
    let mut change: Handle = null_mut();
    let mut config = PathBuf::new();
    with_glide(|glide| config.clone_from(&glide.config));
    loop {
        let mut dock: Handle = null_mut();
        with_glide(|glide| dock = glide.dock);
        if change.is_null() {
            change = watch(&config);
        }
        let handles: Vec<Handle> =
            [change, dock].into_iter().filter(|handle| !handle.is_null()).collect();
        let timeout = if dock.is_null() || change.is_null() { LOOK_MS } else { INFINITE };
        // SAFETY: Live handles of ours; standard message loop.
        unsafe {
            let woken = MsgWaitForMultipleObjectsEx(
                handles.len() as u32,
                handles.as_ptr(),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            match handles.get(woken as usize) {
                Some(&handle) if handle == change => {
                    // Muelle uninstalled: a deleted folder is never reported
                    // again, not even once it is back. Look for a new one.
                    if FindNextChangeNotification(change) == 0
                        || !config.parent().is_some_and(Path::is_dir)
                    {
                        FindCloseChangeNotification(change);
                        change = null_mut();
                    }
                    with_glide(Glide::refresh);
                }
                Some(_) => with_glide(Glide::dock_closed),
                None if woken == WAIT_TIMEOUT => with_glide(Glide::refresh),
                // Never expected; must not spin.
                None if woken == WAIT_FAILED => {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
                None => {}
            }
            let mut message = std::mem::zeroed::<Message>();
            while PeekMessageW(&raw mut message, null_mut(), 0, 0, 1) != 0 {
                if message.message == WM_QUIT {
                    return;
                }
                DispatchMessageW(&raw const message);
            }
        }
    }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.iter().any(|argument| argument == "--quit") {
        // SAFETY: Asks a running one to close.
        unsafe {
            let running = FindWindowW(wide(CLASS).as_ptr(), null());
            if !running.is_null() {
                PostMessageW(running, WM_CLOSE, 0, 0);
            }
        }
        return;
    }
    const ERROR_ALREADY_EXISTS: u32 = 183;
    // SAFETY: Held until this program ends, so only one runs.
    let already = unsafe {
        CreateMutexW(null(), 0, wide(r"Local\MuelleGlide").as_ptr());
        GetLastError() == ERROR_ALREADY_EXISTS
    };
    if already {
        return;
    }
    let Some(glide) = create(&arguments) else {
        std::process::exit(1);
    };
    GLIDE.set(Some(glide));
    with_glide(Glide::refresh);
    run();
    with_glide(|glide| {
        if !glide.events.is_null() {
            glide.stop();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_genie_switch() {
        assert!(genie_in(r#"{"genieSpeed": "fast", "genie": true}"#));
        assert!(!genie_in(r#"{"genie" : false, "genieSpeed": "fast"}"#));
        assert!(!genie_in("{\n  \"genie\": false\n}"));
        assert!(genie_in(r#"{"genieSpeed": "fast"}"#), "Muelle's default is on");
        assert!(genie_in(""));
    }

    #[test]
    fn games_and_system_panels_are_left_alone() {
        for image in [
            r"C:\Riot Games\VALORANT\live\VALORANT-Win64-Shipping.exe",
            r"D:\SteamLibrary\steamapps\common\Game\game.exe",
            r"C:\Windows\SystemApps\MicrosoftWindows.Client.CBS_cw5n1h2txyewy\SearchHost.exe",
            r"C:\Windows\System32\PickerHost.exe",
        ] {
            assert!(is_left_alone(image), "{image}");
        }
        for image in [
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Windows\explorer.exe",
            r"C:\Windows\System32\ApplicationFrameHost.exe",
            r"C:\Program Files (x86)\Steam\steam.exe",
        ] {
            assert!(!is_left_alone(image), "{image}");
        }
    }
}
