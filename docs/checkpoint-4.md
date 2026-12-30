# Checkpoint 4: isolated settings and session rehearsal

This build tests the controls needed before a switch. It does not install a login shell. See [session rehearsal and rollback](session-rehearsal.md) for the local build procedure and the checks that still block switching.

## What changed

- Super + Esc opens Settings in the private Sway compositor. The right sidebar also has Settings and Session buttons. The shell creates the 740 × 500 window on demand, suppresses tray hover while open and waits for the window to close before a screenshot or color pick.
- The Wallpaper page reuses the current image. Moving to another file starts one bounded decode off the UI thread. Changing selection cancels queued work, and stale results cannot replace a newer preview. A failed preview leaves both the wallpaper and saved selection alone.
- Sidebar preferences control the optional audio output and game mode buttons. Save writes to a separate private TOML file. A malformed preferences file cannot replace the commands in a valid base configuration. Reload during a save waits for the write to finish. An explicit Apply remains committed even if another surface needs to open.
- The Session page confirms Lock, Log out, Suspend, Restart and Shut down. Cancel is selected first. Only a test datagram can leave the UI. If the private receiver is missing, the panel reports an error and stays open. No system power command, password handler or login service is involved.

## Test boundaries

The automated runs use a private D-Bus session, home, clipboard cache and 1920 × 1080 Sway output. The release run uses the merged 3840 × 2160 wallpaper. The integration checks verify that the Rust shell owns the tray watcher and notification names without other queued owners, and that an independent clipboard watcher stores a synthetic text selection. The harness checks wallpaper pixels before and after reload, malformed image handling, exclusive focus, cancellation, and the message received for each confirmed simulated action.

The benchmark samples the shell and its children, excluding Sway, the test driver and D-Bus daemon. Each of 25 cycles opens the left sidebar, previews a synthetic wallpaper, visits Sidebar and Session, opens a confirmation, switches to the launcher, right sidebar and emoji picker, and returns to the desktop. The first and last cycles save a sidebar preference. Both idle windows last 60 seconds. The acceptance limits are 150 MiB sampled idle PSS and 1% of one CPU core.

The test does not include a Polkit agent, a running locker or idle daemon, or a persistent clipboard watcher in the measured process tree. These are not full login-session numbers or a matched comparison with Quickshell. Real authentication, locks across suspend and resume, live hardware, real Hyprland bindings and rollback still need a separate trial.

## Release measurements, 30 December 2026

Release SHA-256 prefix: `e331c93c96f61355`. No change to the dependency graph or session preflight. The software renderer is `iced_tiny_skia`.

| Idle window | Median PSS | Highest sampled PSS | CPU, one core | Samples |
| --- | ---: | ---: | ---: | ---: |
| Before mixed use | 33.22 MiB | 38.25 MiB | 0.050% | 61 |
| After 25 cycles | 90.21 MiB | 90.21 MiB | 0.033% | 61 |

The median rose by 56.99 MiB. Both windows passed the idle budget, but two windows do not establish the cause or rule out longer-term growth. Repeat the workload over a longer session before deciding to switch. The earlier sidebar-only workload did not include repeated wallpaper decodes and emoji rendering, so its measurement is not directly comparable.

Formatting, Clippy with warnings denied, 53 Rust tests and 9 Python tests passed. Combined LLVM line coverage was 85.70% (5,764 of 6,726 lines). All six release scenarios passed: tray, edge, reconnect, daily overlays, sidebars and settings. Both the real wallpaper and black fallback were tested. Mouse tests opened both new right-sidebar buttons, closed Settings and sent one simulated suspend request after confirmation. These runs did not call real power or authentication services.

## Timing and remaining limits

In instrumented runs, input occasionally arrived before a new overlay or control responded. The tests now wait for the selected Emoji tab, Play/Pause hover, and the wallpaper list and pointer highlight. Release tests also exercised keyboard selection after Super + Esc. The pointer-based coverage scenario does not establish that the first keyboard event always reaches a newly opened window under load. Recheck that on Hyprland before switching.

The current test home uses ordinary directories, not symlinked wallpaper or configuration folders. The picker skips symlinks except for the deliberately linked configured background. A very long host name can clip in the right sidebar. Tab leaves a pending confirmation without sending anything.
