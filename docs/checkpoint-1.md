# Checkpoint 1: wallpaper, NoirClock and application tray

This prototype runs only in a disposable Wayland session. It does not replace Quickshell, change the active wallpaper or manage the login session.

## Reviewed release · 30 December 2026

**Passed the core budget** of under 80 MiB idle PSS and under 1% of one CPU core in both one-minute windows. The release binary identifier (SHA-256 prefix) was `73efa77ec16e7a87`.

| Window | Median PSS | CPU, one core | Samples |
| --- | ---: | ---: | ---: |
| Initial idle | 36.86 MiB | 0.033% | 61 |
| After 100 tray cycles, 5 seconds | 37.08 MiB | Below timer resolution | 11 |
| Final idle, after 30 minutes | 36.08 MiB | 0.050% | 61 |

A separate three-second startup trial sampled a peak of **114.13 MiB PSS** while loading the 4K image. This is not an idle reading. The largest sample during the intervening soak was 37.10 MiB. No sustained growth was observed in this run. The earlier prototype was running during part of the trial; PSS apportions shared pages among processes, so small changes are not evidence of a memory leak or savings.

Formatting and Clippy passed. All 14 Rust tests and 7 Python tests passed. The combined Rust and isolated desktop coverage run covered **868 of 958 lines (90.61%)**. The independent code, Rust, isolation and measurement reviews found no remaining high-priority issues for this isolated trial.

## Test conditions

- Linux x86-64; virtual Sway 1.12 output at 1920 × 1080, scale 1, headless pixman compositor, private D-Bus. The shell uses Iced's tiny-skia renderer on the CPU. The two-pixel left edge does not reserve workspace.
- Release build, merged 3840 × 2160 local wallpaper fitted to the output, local clock, one synthetic app implementing StatusNotifierItem and DBusMenu. The fixture provides a 24 × 16 ARGB icon, a custom item path, disabled and checked items and a menu revision change.
- PSS counts the shell and required child processes. It excludes the compositor, test fixture, screenshots and input driver. CPU uses user plus kernel time as a percentage of one core. Startup peak is sampled and may miss shorter peaks.

## Checks

- The compositor trace reported a grabbed popup, keyboard focus requested only during menu use, and a hidden width of two pixels after dismissal. The popup opened at the bottom left. The fixture received primary activation and exactly one click on the new Quit ID, 42, then exited. No real process was quit.
- The isolated edge test checks the screenshot chord away from the edge, outside click, leaving the tray and popup, resizing to 1280 × 720 and returning to 1080p. It does not test the host screenshot utility or Hyprland bindings.
- Pixel checks on a release capture found a 212 × 1 rule at (312, 632): the first 28 pixels were #F5F5F5 and the remaining 184 were #8A8A8A. Showing one test icon changed only the lower-left 46 × 50 area. The chosen fonts resolve locally; the Iced layout uses fixed digit cells rather than Qt's letter-spacing engine, so this is not a claim of identical font rasterization.

## Limits

Testing on Sway does not verify Hyprland behavior. A synthetic tray menu is not proof of Discord compatibility. A real session trial, switching login defaults and publishing are separate decisions. Prior Quickshell readings included panels and services not in this experiment. Do not present a ratio of these figures as a like-for-like performance comparison.

## Review fixes

An earlier version treated a lazy submenu as a click. The fixture now starts with an empty submenu and returns a refresh request without an accompanying layout signal. After the fix, its observed actions were `primary`, `open 0`, `open 2`, `open 0`, `clicked 42`. The empty tray, disappearance during an open menu and replacement registration also passed. Restarting the entire D-Bus daemon and testing the real Discord client remain outside these results.

The last configuration stays active when TOML parsing fails. The isolated launcher requires a private display, bus, runtime directory and configuration root before it starts the shell. The configuration reader rejects oversized files. Tests use an Arch package snapshot in the ignored build directory; no packages were installed system-wide.

## Verification method

`cargo test --locked --all-targets` covers the Rust state and geometry rules. Seven Python tests check the process sampler and launcher cleanup ordering. `bash tests/coverage.sh` combines project-only instrumentation from Rust tests with the actual shell running tray, edge and reconnect trials. The coverage build is deliberately slower than the release build. The test waits for the edge viewport to be committed at each resolution before driving the next pointer action.

The nested compositor and bus run in their own process group. The launcher signals only an unreaped group on interruption, not a numeric process ID after the group leader has been reaped. The desktop release binary refuses an ordinary environment without the test session metadata.
