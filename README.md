# Muelle Glide

Smooth maximize, restore and close for [Muelle](https://github.com/crafter-station/Muelle)
users who keep the **Genie effect** on.

Muelle is made by [@CristianOlivera1](https://github.com/CristianOlivera1) and
[its contributors](https://github.com/crafter-station/Muelle/graphs/contributors).
This is an unofficial add-on, not made or supported by the Muelle project.

![Maximizing, restoring and minimizing a window: with Muelle alone it jumps between sizes, with Muelle Glide it glides, and the Genie plays in both](docs/before-after.gif)

*Left: Muelle with Genie on. Right: the same, with Muelle Glide. In real time, then
at quarter speed.*

## Why

With Genie on, Muelle turns Windows' own window animations off, so that they do
not play over the Genie when you minimize. The same Windows switch also controls
maximize, restore and close: windows snap from one size to the other, and vanish when
you close them.

Muelle Glide brings Windows' own animations for those three back, and leaves the
Genie alone. It is a separate program: it changes none of Muelle's files, and
Muelle can keep updating itself.

### How it started

I noticed the snapping while using Muelle and opened an issue about it:
[crafter-station/Muelle#440](https://github.com/crafter-station/Muelle/issues/440).
[@CristianOlivera1](https://github.com/CristianOlivera1) explained there that both
animations depend on the same Windows switch. I wanted the best of both worlds, the
Genie *and* a smooth maximize, and that explanation led to this add-on.

If you would like to see this in Muelle itself, there are
[notes on how it could be built in](docs/for-muelle.md).

## Light on your PC

| What | How much |
| --- | --- |
| Memory | **0.8 MB**, as Task Manager shows it |
| CPU | **0 %**: too little for Windows to register over 6 minutes |
| Size on disk | **285 KB** for both files |
| In each app | 48 KB, for the small part that runs there, and about 0.005 ms for each message Windows sends its windows |

It does not keep checking for things. It sleeps until you switch apps, or resize or
close a window, does a moment of work, and sleeps again. Only while Muelle is closed
does it look for it, every 5 seconds.

Measured on one PC with Windows 11 and Muelle 0.1.60.

## Install

1. Download the zip from this repository's Releases page, or
   [build it yourself](#build).
2. Put `muelle-glide.exe` and `glide_hook.dll` together in a folder you will keep.
3. Run `muelle-glide.exe`. It has no window.
4. To start it with Windows, press <kbd>Win</kbd>+<kbd>R</kbd>, enter
   `shell:startup`, and put a shortcut to `muelle-glide.exe` in the folder that
   opens.

The program is not signed, so Windows or your antivirus may warn about it. If you
would rather not trust a download, build it from the source: it is two short files.

## Remove

1. Run `muelle-glide.exe --quit`.
2. Delete the shortcut and the folder. If a file is in use, sign out and in first.

It changes nothing else on the PC.

## What it does and does not cover

It works while Muelle is running with Genie on, and Windows' "Animation effects"
are on. Otherwise it unhooks itself from every app and waits.

These still snap, as they do without it:

- **32-bit apps**
- **Apps run as administrator**
- **Games** in the usual Steam, Epic, Riot, Xbox, EA, Ubisoft, GOG and Rockstar
  folders. This is on purpose: anti-cheat software can crash a game that has a
  hook in it. If your games are somewhere else, close Muelle Glide before you play.

Tested with Muelle 0.1.60 on 64-bit Windows 11. A later Muelle may change how its
Genie works, and this would then need an update.

## How it works

Every window has a switch, `DWMWA_TRANSITIONS_FORCEDISABLED`, that turns Windows'
animations off for it. Muelle keeps it on "disabled".

- `glide_hook.dll` holds two hooks for the threads of app windows. Windows calls the
  first (`WH_CBT`) right before a window is maximized, restored or minimized. It
  enables the animations for a maximize or a restore, and makes sure they are off for
  a minimize.
- The second (`WH_CALLWNDPROC`) enables them right before a window goes from the
  screen. It waits for `WM_WINDOWPOSCHANGING`, which comes both when an app destroys
  its window at once and when it hides it first, as browsers do.
- `muelle-glide.exe` puts the hooks on each app as it comes to the front, and turns
  the animations off again 400 ms later, as Muelle had them.

It reads one setting (`genie`) from Muelle's `config.json`. It has no network code
and stores nothing.

## Build

Needs only Rust, with its GNU toolchain for 64-bit Windows. There are no
dependencies.

```powershell
rustup toolchain install stable-x86_64-pc-windows-gnu
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
.\build.ps1
```

The two files are then in `bin`.

## Test

Needs Python 3, and Muelle running with Genie on. Close Muelle Glide first. The
tests open small pink windows and measure on the screen whether they glide or
snap, so leave the PC alone for about two minutes.

```powershell
.\build.ps1 -Test
.\bin\glide-unit-tests.exe
python test\live.py
```

`python test\live.py rapid kills` runs only those two;
`python test\live.py installed` checks a copy that is already running.

## Licence

[MIT](LICENSE). The rules for which windows and programs to leave alone are adapted
from [Muelle](https://github.com/crafter-station/Muelle) by
[@CristianOlivera1](https://github.com/CristianOlivera1) and contributors, which is
MIT licensed too.
