# Checkpoint 3: left and right sidebars

This build adds on-demand pitch-black OLED Left and Right sidebars to the isolated Checkpoint 2 shell. The Left Sidebar provides Home and native MPRIS2 Media pages; the Right Sidebar provides system quick toggles, brightness and volume sliders, a Notification Center with Do Not Disturb (DND), and a Monday-first calendar. It still runs only inside a disposable Wayland session and does not replace Quickshell or modify the login session.

## Reviewed release · 30 December 2026

**Passed the Checkpoint 3 budget** of under 150 MiB idle PSS and under 1% of one CPU core both before and after sidebar cycling. The stripped release binary is **13 MiB** with zero Qt, GTK, or Vulkan direct linkage (SHA-256 prefix `b75a4ce614fd6853`), and `Cargo.lock` required zero new external crates.

| Window | Median PSS | Max Sampled PSS | CPU, one core | Samples |
| --- | ---: | ---: | ---: | ---: |
| Warmup (5 s) | 37.80 MiB | 37.80 MiB | 0.000% | 21 |
| Idle before cycles (60 s) | 37.81 MiB | 37.81 MiB | 0.033% | 61 |
| Idle after 25 full sidebar cycles (60 s) | 40.91 MiB | 40.91 MiB | 0.017% | 61 |

After 25 cycles of opening Left Sidebar, switching to Right Sidebar, sending a D-Bus notification, and closing all surfaces, idle PSS settled at **40.91 MiB** (max **40.91 MiB** across 61 samples, **0.017%** CPU). This benchmark stays ~22 MiB lower than Checkpoint 2's `overlays-bench` (63.39 MiB) because sidebar cycling does not load color-emoji font faces, and closing both sidebars clears transient sidebar snapshots and tears down the layer surfaces.

Formatting (`cargo fmt --check`) and Clippy (`cargo clippy --locked --offline --all-targets -- -D warnings`) passed with zero warnings. All **38 Rust tests** and **7 Python harness tests** passed. Combined Rust and isolated Wayland LLVM coverage covered **4,857 of 5,785 lines (83.96%)**, **80.23%** of regions, and **84.91%** of functions across the workspace. Every Rust source file under `src/` stays below the 800-line ceiling (`src/main.rs` is 718 lines).

## Test conditions

- Linux x86-64; virtual Sway 1.12 output at 1920 x 1080, scale 1, headless pixman compositor, private D-Bus, and private XDG runtime/config/cache/data directories.
- Release build with the local merged 3840 x 2160 wallpaper and `iced_tiny_skia` CPU renderer.
- Synthetic MPRIS2 player (`tests/mpris_fixture.py`, `org.mpris.MediaPlayer2.zuratest`) on the private session bus, private `PATH` hardware stubs (`nmcli`, `bluetoothctl`, `wpctl`, `brightnessctl`, `hyprsunset`, `hyprctl`, `pgrep`, `pkill`, `systemd-inhibit`, `slurp`, `hyprpicker`), private `inhibit_command = ["/usr/bin/sleep", "300"]`, and synthetic capture probes.
- PSS and CPU count `zura-rice-rs` and exclude the headless compositor, D-Bus daemon, `wtype`, `grim`, synthetic MPRIS player, and test harness scripts.

## Verified checks

- **Left Sidebar (`380 px`, Home and Media):** Verified on-demand `Layer::Overlay` window creation and teardown, `Tab` switching between Home and Media pages, `Escape` dismissal, concurrent `zbus` 5 MPRIS2 player discovery (bounded to 8 players with 1.5 s per-peer timeouts and control/bidi sanitization), horizontal scrollable player switcher, metadata/progress rendering, and live `PlayPause` and `Next` calls against the private MPRIS fixture.
- **Right Sidebar (`400 px`, Controls, Notifications, Calendar):** Verified mutual exclusivity with Left Sidebar, search overlay, and tray popups; default live 7 quick toggles (Internet, Bluetooth, Caffeine idle inhibitor, Mic, Night Light, Color Picker, full-width Screen Snip) plus opt-in `show_audio_toggle` / `show_game_mode_toggle` config flags; brightness and volume sliders with drag protection against in-flight refreshes; disabled affordances when mic or backlight controls are unavailable; and Monday-first 6x7 calendar navigation with leap-year and boundary-year safety.
- **Caffeine Idle Inhibitor:** Verified spawning a process-group-isolated child (`process_group(0)`), reconciling live inhibitor state across async system refreshes, non-blocking stop and process-group `SIGKILL` reaping on toggle-off (verified via `/proc` child inspection in `sidebars`), and clean teardown on `Message::Exit` and `Drop`.
- **Notification Center and DND (`ctl dnd`):** Verified `dnd` suppresses floating notification toasts while recording incoming notifications into Notification Center history, emits `NotificationClosed` once when unseen DND items are dismissed/cleared/evicted (without duplicating signals for previously dismissed popups), and honors sender isolation across both visible popups and history.
- **Close-before-capture from Right Sidebar:** Verified both clicking the Right Sidebar **Screen Snip** tile directly and running `ctl snip` close open sidebars (plus any unacked retired windows) before invoking the capture probe, and abort capture (fail closed) if compositor close acknowledgements time out.
- **Checkpoint 1 and 2 regressions:** Re-ran `overlays`, `tray`, `edge`, and `reconnect` against the Checkpoint 3 release binary; all passed.

## Limits and untested boundaries

- **Real host hardware and compositor controls:** Isolated tests stub `nmcli`, `bluetoothctl`, `wpctl`, `brightnessctl`, `hyprsunset`, `hyprctl`, and `systemd-inhibit` so the live machine is never modified. Real NetworkManager, BlueZ, PipeWire, laptop backlight, `hyprsunset`, `hyprctl` game mode, and `systemd-inhibit` behavior are not exercised in headless Sway (`src/sidebar/controls.rs` line coverage is 69.40% and `src/osd/system.rs` is 0% for live hardware paths).
- **Real desktop MPRIS players and Hyprland:** MPRIS discovery and playback actions were verified against the synthetic `org.mpris.MediaPlayer2.zuratest` fixture rather than live Spotify/Firefox/mpv instances, and layer-shell behavior was tested on headless Sway 1.12 rather than Hyprland.
- **Not a login shell yet:** Settings (`Super + Esc`), wallpaper picker, session/power menu, lock screen, Polkit agent, and login-session validation remain out of scope for Checkpoint 3 (planned for Checkpoint 4).

## Review fixes applied before finalizing

Three independent reviews (`code-reviewer`, `rust-reviewer`, `security-reviewer`) found **1 CRITICAL** and **6 HIGH** issues plus maintainability/hardening items, all fixed and re-verified before finalizing:

- **Calendar panic safety (CRITICAL):** Clamped `CalendarMonth` years (`1..=9999`) and months (`1..=12`) and switched `weeks()` date arithmetic to `checked_sub_signed` / `checked_add_signed` so extreme dates cannot panic.
- **Slider drag and refresh race separation (HIGH):** Split `sidebar_system_epoch` and `sidebar_media_epoch` so media refreshes cannot drop in-flight system snapshots, guarded active brightness/volume slider drags from being overwritten by incoming snapshots, cleared transient `RightSidebarState` when both sidebars close, and reconciled `caffeine_active` from live `IdleInhibitor::is_active()`.
- **Non-blocking, process-group-safe Caffeine teardown (HIGH):** Replaced blocking UI-thread child teardown and `PATH` `kill` with `rustix::process::kill_process_group` on a `tokio::task::spawn_blocking` worker so stopping Caffeine never freezes UI frames and always cleans up grandchild processes.
- **Fail-closed Night Light and bounded subprocesses (HIGH):** Switched UID lookup to infallible `rustix::process::geteuid()`, checked `pkill` exit status explicitly, added `night_light_busy` to prevent double-spawning `hyprsunset`, enforced `LC_ALL=C` on `nmcli`/`bluetoothctl`, moved `/proc/uptime` and `/etc/hostname` reads to `tokio::fs`, skipped `hyprctl` when `show_game_mode_toggle` is off, and shared a single `timeout_at` deadline across stdout read and `child.wait()` in `src/actions.rs`.
- **Concurrent, cached, sanitized MPRIS2 client (HIGH):** Cached the D-Bus session connection, queried discovered MPRIS peers concurrently via `join_all`, validated bus names with `WellKnownName::try_from`, stripped control/bidi characters with `sanitize_display_text()`, bounded artist elements before joining, and wrapped the player switcher in a horizontal `scrollable`.
- **Overlay exclusivity, fail-closed capture, and DND signal hygiene (HIGH):** Made tray popup opening close active sidebars and respect active capture, suppressed tray edge hover while sidebars or search are open, included `retired_windows` in `start_capture()` waiting sets and failed closed on `on_capture_fallback()`, rendered retired surfaces as `Space::new()`, and tracked `closed_emitted` on `Notification` so DND-suppressed notifications emit `NotificationClosed` once on dismissal/clear/eviction.
- **Portability and harness isolation:** Replaced hardcoded Linux `O_NOFOLLOW`/`O_NONBLOCK` hex constants with `rustix::fs::OFlags`, quoted stub paths with `shlex.quote`, removed `pgrep`/`pkill` fallthrough to `/usr/bin`, added `hyprctl`/`systemd-inhibit`/`slurp`/`hyprpicker` stubs and `0600` permissions in `tests/launch.py`, and added a private-session guard to `tests/mpris_fixture.py`.
