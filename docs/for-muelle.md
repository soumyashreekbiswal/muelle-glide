# Genie and a smooth maximize, together

Notes for bringing this into Muelle itself
([crafter-station/Muelle#440](https://github.com/crafter-station/Muelle/issues/440)).

![Before and after, in real time and then at quarter speed](before-after.gif)

## Problem

With Genie on, maximizing a window or restoring its size jumps, with no animation.
Muelle turns Windows' transitions off on each window
(`DWMWA_TRANSITIONS_FORCEDISABLED`), so that they do not play over the Genie. The
same switch covers maximize and restore, which the Genie does not animate.

So today it is one or the other: Genie without a maximize animation, or Windows'
animations without Genie.

To reproduce: turn Genie on, then maximize and restore any window. Muelle 0.1.60,
Windows 11 (build 26300), 1920×1200 at 125 %, 60 Hz.

## Solution

Draw nothing new. Turn Windows' own animation back on for one window, only while it
maximizes or restores, and off again afterwards. The Genie stays the only minimize
animation.

The moment to do it is `HCBT_MINMAX`: Windows sends it before it changes the window,
and says which change is coming. `muelle_hook.dll` already listens to it for
minimizes, so Muelle needs no new hook:

1. **`crates/muelle-hook/src/lib.rs`**: when the command is a maximize or a restore,
   and the window is on screen and not minimized, tell the dock, as for a minimize
   but with a message of its own.
2. **Dock, on that message**: if the window is in `calmed`, turn its transitions on
   and start a 400 ms timer. Windows' animation ends about 250 ms after the command.
3. **Dock, on the timer**: `calm_window` again.
4. **Dock, in `on_pre_minimize`**: if the window is still waiting for that timer,
   calm it first, so a minimize right after a maximize is still only the Genie.
5. `calm_windows` and `calm_window` skip a window that is waiting for the timer.

The hook's side is about this much (a sketch, not compiled in Muelle):

```rust
fn notice(command: i32) -> Option<PCWSTR> {
    if minimizes(command) {
        Some(PRE_MINIMIZE)
    } else if resizes(command) {
        // SW_SHOWMAXIMIZED, SW_RESTORE, SW_SHOWNORMAL, SW_SHOWNOACTIVATE
        Some(PRE_RESIZE)
    } else {
        None
    }
}
```

The `genieHint` text in Settings would then only need to mention closing.

### Closing

The same switch takes the close animation away too, and the add-on now brings it back.
`HCBT_MINMAX` does not come for a close. What does, right before the window goes, is
`WM_WINDOWPOSCHANGING` with `SWP_HIDEWINDOW`, seen by a second hook (`WH_CALLWNDPROC`):
`muelle_glide_sent_proc` in [`src/hook.rs`](../src/hook.rs). `HCBT_DESTROYWND` would
need no second hook, but should miss browsers, which hide a window before they destroy it.

The cost is that Windows then calls the hook for every message sent to the app's
windows: about 4.5 µs each, measured here. So this part is a choice of its own.

### Why this way

- **It is Windows' animation**, so it looks and feels as it does with Genie off.
- **No new hook, dependency or polling.** The hook already runs at this moment.
- **It keeps to the same windows.** Games, 32-bit programs and elevated ones are not
  hooked today and would not be: they go on as they are.
- **If anything goes wrong, it falls back to today's jump.** A busy dock costs the
  animation, never the maximize.

## What exists today

[Muelle Glide](../README.md) does this from outside, as a separate program with a
hook of its own. It flips the switch inside the hook instead of asking the dock,
since it cannot change the dock. It is MIT licensed: use any of it.

Inside Muelle would be better: one hook in each app instead of two, one program less
to install, and it works for everyone who turns Genie on.

## Verification

Done with the add-on beside Muelle 0.1.60, measuring the window's width on the screen
about 60 times a second ([`test/live.py`](../test/live.py)):

| | Muelle alone | With the add-on |
| --- | --- | --- |
| Maximize, restore | 0 sizes in between | 9 to 11 sizes in between, over about 150 ms |
| Close | 0 steps in between | 5 to 8 steps of the fade in between, over about 100 ms |
| Genie minimize | plays | plays the same |
| Minimize right after a maximize | | only the Genie |

- 150 maximize, restore and minimize commands in about ten seconds: no hang, no
  handles left behind.
- The helper killed in the middle of an animation, 15 times: the app was fine each time.
- An app that takes 700 ms to lay itself out: still smooth.
- Closing was also measured on Edge and the file manager Arke: both vanished at once
  with Muelle alone, and faded with the add-on. Settings, a Store app, faded in both.
- Idle: no measurable processor time over 8 seconds.
- Asking another process from the hook, as Muelle would, was tried in a separate
  prototype: it took 0.1 to 0.3 ms.

**Not tested:** the change inside Muelle's own code, Windows 10, several monitors,
other display scales, and energy saver.
