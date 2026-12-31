"""Tests the built helper on windows of its own, beside the real Muelle.

    python live.py [stage ...]      all but "installed" if none is named

Needs `build.ps1 -Test`, Muelle running with Genie on, and no helper running
yet (except for "installed", which checks the one that is). Whether a window
glides or snaps is measured on the screen, from the pink of the test window: how
wide it is and, as it closes, how strong.
"""
import ctypes as C
import pathlib
import random
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from ctypes import wintypes as W

BIN = pathlib.Path(__file__).resolve().parent.parent / "bin"
WM_CLOSE, WM_SYSCOMMAND = 0x10, 0x112
MAX, RESTORE, MIN, CLOSE = 0xF030, 0xF120, 0xF020, 0xF060  # SC_*, as the caption buttons send
ANIMATED, SNAP = "ANIMATED", "SNAP"

u, g, k = C.WinDLL("user32"), C.WinDLL("gdi32"), C.WinDLL("kernel32")


class BITMAPINFOHEADER(C.Structure):
    _fields_ = [("size", W.DWORD), ("width", W.LONG), ("height", W.LONG), ("planes", W.WORD),
                ("bits", W.WORD), ("compression", W.DWORD), ("image", W.DWORD), ("x", W.LONG),
                ("y", W.LONG), ("used", W.DWORD), ("important", W.DWORD)]


class MODULEENTRY32W(C.Structure):
    _fields_ = [("size", W.DWORD), ("id", W.DWORD), ("process", W.DWORD), ("global_use", W.DWORD),
                ("process_use", W.DWORD), ("base", C.c_void_p), ("length", W.DWORD),
                ("handle", W.HMODULE), ("name", C.c_wchar * 256), ("path", C.c_wchar * 260)]


def declare(function, result, *arguments):
    function.restype, function.argtypes = result, arguments


declare(u.FindWindowExW, W.HWND, W.HWND, W.HWND, W.LPCWSTR, W.LPCWSTR)
declare(u.FindWindowW, W.HWND, W.LPCWSTR, W.LPCWSTR)
declare(u.GetDC, W.HDC, W.HWND)
declare(u.GetForegroundWindow, W.HWND)
declare(u.GetWindowThreadProcessId, W.DWORD, W.HWND, C.POINTER(W.DWORD))
declare(u.IsIconic, W.BOOL, W.HWND)
declare(u.IsZoomed, W.BOOL, W.HWND)
declare(u.PostMessageW, W.BOOL, W.HWND, W.UINT, W.WPARAM, W.LPARAM)
declare(u.ReleaseDC, C.c_int, W.HWND, W.HDC)
declare(u.SendMessageTimeoutW, C.c_ssize_t, W.HWND, W.UINT, W.WPARAM, W.LPARAM, W.UINT, W.UINT, W.LPVOID)
declare(u.SetForegroundWindow, W.BOOL, W.HWND)
declare(u.SetProcessDpiAwarenessContext, W.BOOL, W.HANDLE)
declare(u.ShowWindowAsync, W.BOOL, W.HWND, C.c_int)
declare(g.BitBlt, W.BOOL, W.HDC, C.c_int, C.c_int, C.c_int, C.c_int, W.HDC, C.c_int, C.c_int, W.DWORD)
declare(g.CreateCompatibleDC, W.HDC, W.HDC)
declare(g.CreateDIBSection, W.HANDLE, W.HDC, W.LPVOID, W.UINT, C.POINTER(C.c_void_p), W.HANDLE, W.DWORD)
declare(g.DeleteDC, W.BOOL, W.HDC)
declare(g.DeleteObject, W.BOOL, W.HANDLE)
declare(g.SelectObject, W.HANDLE, W.HDC, W.HANDLE)
declare(k.CloseHandle, W.BOOL, W.HANDLE)
declare(k.CreateToolhelp32Snapshot, W.HANDLE, W.DWORD, W.DWORD)
declare(k.GetProcessHandleCount, W.BOOL, W.HANDLE, C.POINTER(W.DWORD))
declare(k.GetProcessTimes, W.BOOL, W.HANDLE, *[C.POINTER(C.c_uint64)] * 4)
declare(k.Module32FirstW, W.BOOL, W.HANDLE, C.POINTER(MODULEENTRY32W))
declare(k.Module32NextW, W.BOOL, W.HANDLE, C.POINTER(MODULEENTRY32W))


class Sampler:
    """Measures how wide the test window is on the screen, and how strong its
    pink is in the middle, as fast as GDI allows."""

    def __init__(self, width, y):
        self.width, self.y = width, y

    def run(self, seconds):
        self.samples, self.started = [], time.perf_counter()
        self.thread = threading.Thread(target=self._loop, args=(seconds,))
        self.thread.start()

    def _loop(self, seconds):
        screen = u.GetDC(None)
        memory = g.CreateCompatibleDC(screen)
        info = BITMAPINFOHEADER(size=40, width=self.width, height=-1, planes=1, bits=32)
        bits = C.c_void_p()
        bitmap = g.CreateDIBSection(memory, C.byref(info), 0, C.byref(bits), None, 0)
        old = g.SelectObject(memory, bitmap)
        while (now := time.perf_counter() - self.started) < seconds:
            g.BitBlt(memory, 0, 0, self.width, 1, screen, 0, self.y, 0x00CC0020)
            row = C.string_at(bits, self.width * 4)
            # BGRA, every fourth pixel: pink has much more red than green.
            pink = sum(1 for i in range(0, len(row), 16) if row[i + 2] - row[i + 1] > 110)
            middle = self.width // 2 * 4
            self.samples.append((now * 1000, pink * 4, row[middle + 2] - row[middle + 1]))
        g.SelectObject(memory, old)
        g.DeleteObject(bitmap)
        g.DeleteDC(memory)
        u.ReleaseDC(None, screen)


class Bench:
    """One stage: its test window, the programs it started, and how it went."""

    def __init__(self, work, slow=False):
        self.work, self.running, self.passed = work, [], True
        self.sampler = Sampler(u.GetSystemMetrics(0), u.GetSystemMetrics(1) // 2)
        self.open(*(["slow"] if slow else []))

    def open(self, *arguments):
        self.app, self.window = self.start_target(*arguments)
        # Muelle lists it and turns its transitions off.
        time.sleep(2.7 if "slow" in arguments else 1.2)

    def start(self, path, *arguments, window=None):
        process = subprocess.Popen([str(path), *arguments])
        self.running.append(process)
        hwnd = None
        for _ in range(100):
            time.sleep(0.02)
            hwnd = window and window_of(process, window)
            if hwnd or not window:
                break
        return process, hwnd

    def start_target(self, *arguments):
        # From the temporary folder: Muelle does not remember those as recent apps.
        window = "GlideTestDock" if "dock" in arguments else "GlideTarget"
        return self.start(self.work / "glide-target.exe", *arguments, window=window)

    def start_helper(self, *arguments, every_app=False, settle=0.5):
        only = () if every_app else ("--only", str(self.app.pid))
        helper, _ = self.start(BIN / "muelle-glide.exe", *only, *arguments, window="MuelleGlide")
        time.sleep(settle)
        return helper

    def step(self, label, command, expect, seconds=0.6):
        """Sends a caption button's command; did the window glide or snap?"""
        self.sampler.run(seconds)
        time.sleep(0.05)
        at = (time.perf_counter() - self.sampler.started) * 1000
        u.PostMessageW(self.window, WM_SYSCOMMAND, command, 0)
        self.sampler.thread.join()
        # A closing window fades more than it shrinks.
        samples = [(t, strength if command == CLOSE else width)
                   for t, width, strength in self.sampler.samples]
        first, last = samples[0][1], samples[-1][1]
        low, high = sorted((first, last))
        between = [t - at for t, value in samples if low + 24 < value < high - 24]
        got = ANIMATED if len(between) > 2 else SNAP
        # A window that never changed size proves nothing.
        good = got == expect and high - low > 100
        self.passed &= good
        time_span = f"{between[0]:.0f}-{between[-1]:.0f} ms, " if between else ""
        print(f"  {'ok  ' if good else 'FAIL'} {label:<36} {got:<8} "
              f"{time_span}{len(between)} in-between  ({first} -> {last})")

    def check(self, label, value, expect=True):
        self.passed &= value == expect
        print(f"  {'ok  ' if value == expect else 'FAIL'} {label}: {value}")

    def back(self):
        """From minimized or maximized to its ordinary size."""
        for _ in range(4):
            if u.IsZoomed(self.window) or u.IsIconic(self.window):
                u.ShowWindowAsync(self.window, 9)
                time.sleep(0.7)

    def answers(self):
        return bool(u.SendMessageTimeoutW(self.window, 0, 0, 0, 2, 2000, None))

    def close(self):
        for process in reversed(self.running):
            if process.poll() is None:
                process.kill()
                process.wait()


def window_of(process, name):
    """Its own, not that of another copy still open."""
    hwnd, owner = None, W.DWORD()
    while hwnd := u.FindWindowExW(None, hwnd, name, None):
        u.GetWindowThreadProcessId(hwnd, C.byref(owner))
        if owner.value == process.pid:
            return hwnd
    return None


def hooked(process):
    snapshot = k.CreateToolhelp32Snapshot(8, process.pid)
    entry, found = MODULEENTRY32W(size=C.sizeof(MODULEENTRY32W)), False
    more = k.Module32FirstW(snapshot, C.byref(entry))
    while more and not found:
        found = entry.name.lower() == "glide_hook.dll"
        more = k.Module32NextW(snapshot, C.byref(entry))
    k.CloseHandle(snapshot)
    return found


def cpu_ms(process):
    times = [C.c_uint64() for _ in range(4)]
    k.GetProcessTimes(int(process._handle), *map(C.byref, times))
    return (times[2].value + times[3].value) / 1e4


def handles(process):
    count = W.DWORD()
    k.GetProcessHandleCount(int(process._handle), C.byref(count))
    return count.value


def before(b):
    """Muelle alone: the problem this solves."""
    b.step("maximize", MAX, SNAP)
    b.step("restore size", RESTORE, SNAP)
    b.step("minimize (Genie)", MIN, ANIMATED, 1.0)


def helper(b):
    """With the helper, and the Genie untouched."""
    b.start_helper()
    for turn in range(1, 4):
        b.step(f"maximize #{turn}", MAX, ANIMATED)
        b.step(f"restore size #{turn}", RESTORE, ANIMATED)
    time.sleep(0.4)
    b.step("minimize (Genie)", MIN, ANIMATED, 1.0)
    b.back()
    b.step("maximize after Genie", MAX, ANIMATED)
    b.step("minimize right after maximize", MIN, ANIMATED, 1.0)
    b.check("hook inside the test app", hooked(b.app))


def closing(b):
    """Windows close: destroyed at once, or hidden first as browsers do."""
    for label, arguments in ("destroyed at once", ()), ("hidden first", ("hides",)):
        b.app.kill()
        b.app.wait()
        b.open(*arguments)
        b.step(f"Muelle alone: {label}", CLOSE, SNAP)
        b.check("the app ended", b.app.wait(5), 0)
        b.open(*arguments)
        helper = b.start_helper()
        b.step(label, CLOSE, ANIMATED)
        b.check("the app ended", b.app.wait(5), 0)
        b.check("helper still running", helper.poll() is None)
        helper.kill()
        helper.wait()
    b.open()
    b.start_helper()
    b.step("maximize", MAX, ANIMATED)
    b.step("close right after maximize", CLOSE, ANIMATED)
    b.open()


def switches(b):
    """Follows Muelle's Genie switch, on a settings file of its own."""
    config = b.work / "config.json"
    config.write_text('{"genieSpeed": "fast", "genie": true}')
    b.start_helper("--config", str(config))
    b.step("Genie on: maximize", MAX, ANIMATED)
    config.write_text('{"genieSpeed": "fast", "genie": false}')
    time.sleep(0.5)
    b.step("Genie off: helper stands aside", RESTORE, SNAP)
    b.check("hook left the app", hooked(b.app), False)
    new = b.work / "config.tmp"  # as Muelle saves: a new file renamed over it
    new.write_text('{"genie": true}')
    new.replace(config)
    time.sleep(0.5)
    b.step("Genie on again: maximize", MAX, ANIMATED)
    second, _ = b.start(BIN / "muelle-glide.exe")
    b.check("a second copy closes itself", second.wait(5), 0)


def lifecycle(b):
    """Muelle closes and comes back (a stand-in for it), then the helper quits."""
    dock, _ = b.start_target("dock")
    helper = b.start_helper("--dock", "GlideTestDock")
    b.step("Muelle running: maximize", MAX, ANIMATED)
    dock.kill()
    dock.wait()
    time.sleep(0.5)
    b.step("Muelle closed: helper stands aside", RESTORE, SNAP)
    b.check("hook left the app", hooked(b.app), False)
    b.start_target("dock")
    time.sleep(5.4)
    b.step("Muelle back: maximize", MAX, ANIMATED)
    subprocess.run([str(BIN / "muelle-glide.exe"), "--quit"], timeout=5)
    b.check("--quit closes the helper", helper.wait(5), 0)
    time.sleep(0.4)
    b.check("hook left the app", hooked(b.app), False)
    b.step("helper gone: restore size", RESTORE, SNAP)


def folder(b):
    """Muelle is uninstalled, then installed again."""
    settings = b.work / "watched"
    settings.mkdir()
    config = settings / "config.json"
    config.write_text('{"genie": true}')
    helper = b.start_helper("--config", str(config))
    b.step("maximize", MAX, ANIMATED)
    config.unlink()
    settings.rmdir()
    used = cpu_ms(helper)
    time.sleep(3)
    b.check("idle without the settings folder", cpu_ms(helper) - used < 100)
    settings.mkdir()
    config.write_text('{"genie": false}')
    time.sleep(6)
    b.step("folder back, Genie off: stands aside", RESTORE, SNAP)
    config.write_text('{"genie": true }')
    time.sleep(0.5)
    b.step("Genie on again: maximize", MAX, ANIMATED)


def slow(b):
    """An app that takes 700 ms to lay itself out, longer than the helper waits."""
    b.start_helper()
    b.step("slow app: maximize", MAX, ANIMATED, 2.0)
    b.step("slow app: restore size", RESTORE, ANIMATED, 2.0)
    b.check("test app answers", b.answers())


def rapid(b):
    """150 maximize, restore and minimize commands in about ten seconds."""
    helper = b.start_helper()
    b.step("maximize", MAX, ANIMATED)
    b.step("restore size", RESTORE, ANIMATED)
    helper_had, app_had = handles(helper), handles(b.app)
    for _ in range(150):
        command = random.choice((MAX, RESTORE, MAX, RESTORE, MIN))
        u.PostMessageW(b.window, WM_SYSCOMMAND, command, 0)
        time.sleep(random.uniform(0.01, 0.12))
    time.sleep(1)
    b.back()
    b.check("test app answers", b.answers())
    b.check("helper still running", helper.poll() is None)
    b.check("nothing piles up", handles(helper) - helper_had < 5 and handles(b.app) - app_had < 15)
    b.step("maximize afterwards", MAX, ANIMATED)


def kills(b):
    """The helper dies in the middle of an animation."""
    fine = 0
    for turn in range(15):
        helper = b.start_helper(settle=0.12)
        u.PostMessageW(b.window, WM_SYSCOMMAND, RESTORE if turn % 2 else MAX, 0)
        time.sleep(random.uniform(0.002, 0.12))
        helper.kill()
        helper.wait()
        fine += b.answers() and b.app.poll() is None
    b.check("app fine after each of 15 kills", fine, 15)
    time.sleep(0.5)
    b.check("hook left the app", hooked(b.app), False)


def churn(b):
    """Apps open and close; follows every app on the PC, as in real use."""
    helper = b.start_helper(every_app=True)
    had, reached = handles(helper), 0
    for turn in range(25):
        app, window = b.start_target()
        u.SetForegroundWindow(window)
        time.sleep(0.15)
        u.PostMessageW(window, WM_SYSCOMMAND, MAX, 0)
        time.sleep(0.12)
        reached += hooked(app)
        if turn % 2:
            app.kill()
        else:
            u.PostMessageW(window, WM_CLOSE, 0, 0)
        app.wait(5)
    b.check("apps the hook reached, of 25", reached, 25)
    b.check("nothing piles up", handles(helper) - had < 6)
    b.check("helper still running", helper.poll() is None)


def installed(b):
    """The copy that is already running."""
    u.SetForegroundWindow(b.window)
    time.sleep(0.5)
    b.step("maximize", MAX, ANIMATED)
    b.step("restore size", RESTORE, ANIMATED)
    b.check("hook inside the test app", hooked(b.app))
    b.step("close", CLOSE, ANIMATED)
    b.open()


STAGES = {stage.__name__: stage for stage in
          (before, helper, closing, switches, lifecycle, folder, slow, rapid, kills, churn, installed)}


def main(names):
    names = names or [name for name in STAGES if name != "installed"]
    if unknown := [name for name in names if name not in STAGES]:
        return f"Unknown: {', '.join(unknown)}. Stages: {', '.join(STAGES)}"
    if not (BIN / "glide-target.exe").exists():
        return "Run build.ps1 -Test first."
    if not u.FindWindowW("MuelleWindow", None):
        return "Start Muelle first, with Genie on."
    if bool(u.FindWindowW("MuelleGlide", None)) != (names == ["installed"]):
        return 'Close the running helper first (--quit), or run only "installed" with it.'
    u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    failed = []
    for name in names:
        print(f"[{name}] {STAGES[name].__doc__}")
        with tempfile.TemporaryDirectory(prefix="glide-", ignore_cleanup_errors=True) as work:
            shutil.copy(BIN / "glide-target.exe", work)
            bench = Bench(pathlib.Path(work), slow=name == "slow")
            try:
                STAGES[name](bench)
                bench.check("test app still fine", bench.app.poll() is None)
            finally:
                bench.close()
        if not bench.passed:
            failed.append(name)
    print(f"FAILED: {', '.join(failed)}" if failed else f"ALL {len(names)} PASSED")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
