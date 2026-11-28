# Task View Hot Corner

A small, portable, Windows-only tray utility written in Rust. It opens Windows
**Task View** when the mouse rests briefly in the **top-left corner of any
monitor**.

No installer, no admin rights, no background service, and no files created next
to the executable.

## AI use disclosure

This is not a project, this is just a fix to a problem I have with Windows.
So I don't want to spend any time on this, I just want the problem to be fixed.
This program is 100% coded by an agent and I never read the code.
I'm not saying it's a good thing to do with any project, but as I said, this is
not a project.

## Features

- **Dwell delay** (400 ms by default) so a quick pass through the corner does
  nothing.
- **Works with multiple monitors**, including monitors placed left of or above
  the primary display (negative virtual-screen coordinates).
- **Safe monitor hot-plugging.** Instead of caching monitor handles, the monitor
  under the cursor is queried every tick. Plugging/unplugging a monitor or
  changing resolution cannot leave a stale handle behind. `WM_DISPLAYCHANGE`
  also resets the dwell state.
- **Task View scroll switching.** While Task View is the foreground window, the
  mouse wheel switches virtual desktops with no animation, using the same
  internal Windows switch as VirtualDesktopAccessor. No extra DLL or dependency.
- **Hidden-cursor guard.** If Windows reports the pointer as hidden or
  suppressed, the hot corner does not open Task View. This avoids accidental
  activation in __fullscreen 3D games__ and other apps that hide the pointer.
- **Tray icon** with a right-click menu: *Open Task View*, *Pause hot corner
  detection*, and *Exit*. Double left-clicking the icon also opens Task View.
  The pause item is checkable; its checkmark shows the current state. Pausing
  does not disable Task View wheel switching, and the state resets on restart.
- **Explorer restart recovery.** The tray icon is re-added when Explorer
  broadcasts `TaskbarCreated`.
- **Single instance.** Starting a second copy shows a short notice instead of
  installing a second icon and triggering twice.
- **Drag friendly.** Moving a window (any mouse button held) does not trigger
  Task View.
- **Runtime-generated icon**, so the executable needs no external asset files.
- **Optional command-line tuning** of the delay, cooldown, and corner size.

## Defaults

| Setting | Default | Meaning |
| --- | ---: | --- |
| Dwell delay | 400 ms | How long the pointer must stay in the corner |
| Cooldown | 1200 ms | Minimum time between two activations |
| Corner size | 4 px at 96 DPI | Scaled using the monitor's effective DPI |

The hot corner is a small square at the top-left of the monitor under the
pointer. For example, at 200% scaling the 4 px base becomes 8 physical pixels.

After an activation, the pointer must leave the corner and the cooldown must
expire before another activation can happen. If the pointer is already in a
corner when the program starts or when the display configuration changes, it
must leave and re-enter first, so launching the program does not surprise you.

### Task View wheel switching

When Task View is open and in the foreground on Windows 11 24H2/25H2, the
mouse wheel changes virtual desktops:

- wheel up: previous desktop
- wheel down: next desktop
- switching wraps around at the first and last desktop
- Task View stays open and the switch has no animation

Wheel events are only intercepted while Task View is the foreground window.
Normal scrolling everywhere else is untouched. Pausing hot corner detection does
not affect wheel switching.

Task View is recognized by its window class plus its title. The default title is
`Task View`; on a localized Windows installation, pass the localized title with
`--taskview-title`, for example:

```powershell
TaskViewHotCorner.exe --taskview-title "Aufgabenansicht"
```

### Pausing hot corner detection

Right-click the tray icon and choose **Pause hot corner detection**. The item is
checked while paused. Detection work is skipped, and resuming while the pointer
is already in a corner requires leaving and re-entering it. The pause state is
not persisted across restarts.

## Run

Build it locally (see [Build](#build)), or download the latest Windows
executable from the GitHub Releases page.

The icon appears in the notification area (Windows may place it in the overflow
flyout). Right-click it to open Task View or to exit.

To start it with Windows, press `Win+R`, enter `shell:startup`, and put a
shortcut to the executable in the folder that opens.

## Command line

```text
TaskViewHotCorner.exe [options]

  --delay-ms N       Dwell time before Task View opens (default: 400)
  --cooldown-ms N    Minimum delay between two activations (default: 1200)
  --corner-px N      Corner size at 96 DPI, scaled per monitor (default: 4)
  --taskview-title T Window title used to detect Task View (default: Task View)
  -h, --help         Show usage and exit
```

Values are clamped to sane ranges (delay 50-10000 ms, cooldown 0-60000 ms,
corner 1-32 px).

## Build

This checkout is configured for the `x86_64-pc-windows-gnu` target so it does
not need the MSVC linker (`link.exe`). Prerequisites:

- Windows 10 or 11
- Rustup
- A MinGW-w64 GCC toolchain. WinLibs is the easiest:
  `winget install BrechtSanders.WinLibs.POSIX.MSVCRT`

`rust-toolchain.toml` pins the GNU-hosted Rust toolchain, so build scripts and
proc macros also avoid MSVC.

In a terminal opened **after** WinLibs was installed:

```powershell
cargo build --release
```

The executable is written to
`target\x86_64-pc-windows-gnu\release\TaskViewHotCorner.exe`.

A terminal opened before WinLibs was installed has a stale `PATH` and cannot
find `gcc`/`dlltool`. Either close and reopen it, or use the portable helper,
which finds WinLibs at runtime and configures Cargo for that invocation:

```powershell
.\build.cmd
```

`build.cmd` has no machine-specific paths baked in; it searches the WinGet
package directory, `PATH`, MSYS2, and `C:\mingw64`. It can run any Cargo
command, for example:

```powershell
.\build.cmd test
```

Tagged GitHub releases are built with MSVC by the release workflow and include
a standalone executable plus a zip with the README and license.

To build with MSVC locally instead, install the Visual Studio C++ build tools,
remove or override `rust-toolchain.toml`, and use the
`x86_64-pc-windows-msvc` target.

## Tests

```powershell
cargo test
```

or, from an older terminal:

```powershell
.\build.cmd test
```

The test suite covers the dwell/cooldown state machine, corner geometry
(including negative and interior monitor coordinates), config parsing, the
DPI scaling helper, and the generated icon buffer.

## GitHub Actions

- `.github/workflows/ci.yml` tests and builds every branch push and pull
  request. The executable is uploaded as a workflow artifact.
- `.github/workflows/release.yml` runs for every tag matching `v*`, tests,
  builds, and publishes a GitHub Release.

The workflows force the MSVC toolchain because GitHub's Windows runners include
MSVC but not MinGW. Local builds continue to use the GNU toolchain from
`rust-toolchain.toml`.

### Publishing a release

Update `version` in `Cargo.toml` if needed, commit, then create and push a tag:

```powershell
git tag v0.1.0
git push origin v0.1.0
```

The release contains:

- `TaskViewHotCorner-v0.1.0-windows-x64.zip` — executable, README, LICENSE
- `TaskViewHotCorner-v0.1.0-windows-x64.exe` — standalone executable
- `SHA256SUMS.txt` — SHA-256 checksums

## How it works

- A hidden top-level window owns a 16 ms timer and receives `WM_DISPLAYCHANGE`
  and `TaskbarCreated`.
- On each tick, `GetCursorPos`, `MonitorFromPoint`, and `GetMonitorInfoW` find
  the monitor under the pointer. `GetDpiForMonitor` scales the corner size.
  `GetCursorInfo` also verifies that the pointer is visible and not suppressed;
  otherwise the tick is treated as outside the corner.
- A small state machine implements dwell, exit grace for sub-pixel jitter at
  interior corners, cooldown, and re-arming.
- Task View is opened by synthesizing `Win+Tab` with `SendInput`.
- A low-level mouse hook (`WH_MOUSE_LL`) swallows wheel events only while the
  Task View overlay is foreground, posts the delta to the hidden window, and
  switches desktops through the undocumented `IVirtualDesktopManagerInternal`
  COM interface. This is the same no-animation switch path used by
  VirtualDesktopAccessor, implemented directly with the `windows` crate.
- The tray icon is a runtime-rendered 32x32 icon registered with
  `Shell_NotifyIconW`.

## Limitations

- Uses `Win+Tab`; group policy or third-party keyboard-blocking software can
  prevent synthetic input.
- It does not try to detect whether Task View is already open. The
  leave-corner + cooldown rule normally prevents accidental toggling.
- Wheel switching requires Windows 11 24H2 or 25H2 (builds 26100-262xx). On
  other builds the hot corner still works, but wheel switching is disabled.
- The wheel-switch feature uses an undocumented COM ABI that can change in
  Windows updates. It is version-gated to avoid calling the wrong interface.
- Task View recognition uses the window class and title. The default title is
  English; use `--taskview-title` on localized Windows.
- The tray icon requires the standard Windows Explorer shell.
- The binary uses per-monitor DPI awareness (Windows 10 1703+).

## License

GPL-3.0. See [LICENSE](LICENSE).
