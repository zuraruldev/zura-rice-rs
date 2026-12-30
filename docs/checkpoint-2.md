# Checkpoint 2: daily overlays, IPC, notifications, and OSD

This build extends the isolated Checkpoint 1 desktop core with local IPC, a unified app/clipboard/emoji search overlay, a native `org.freedesktop.Notifications` server, volume/brightness OSD pills, and overlay-safe screenshot and color-picker triggers. It still runs only inside a disposable Wayland session and does not replace Quickshell or modify the login session.

## Reviewed release · 30 December 2026

**Passed the Checkpoint 2 budget** of under 150 MiB idle PSS and under 1% of one CPU core both before and after overlay cycling. The stripped release binary is **13 MiB** with zero Qt, GTK, or Vulkan direct linkage (SHA-256 prefix `36e1654a3a7ac93f`).

| Window | Median PSS | Max Sampled PSS | CPU, one core | Samples |
| --- | ---: | ---: | ---: | ---: |
| Warmup (5 s) | 38.40 MiB | 38.40 MiB | 0.000% | 21 |
| Idle before cycles (60 s) | 38.42 MiB | 38.42 MiB | 0.033% | 61 |
| Idle after 25 full overlay cycles (60 s) | 63.39 MiB | 63.39 MiB | 0.083% | 61 |

The ~25 MiB step between `idle-before` and `idle-after-cycles` comes from `cosmic-text` / `fontdb` loading the text and color-emoji font faces on first search/emoji render; after 25 cycles of opening and closing launcher, clipboard, emoji, volume OSD, brightness OSD, and D-Bus notifications, median and maximum sampled PSS stayed completely flat at **63.39 MiB** across all 61 samples with no upward drift.

Formatting (`cargo fmt --check`) and Clippy (`cargo clippy --locked --offline --all-targets -- -D warnings`) passed with zero warnings. All **32 Rust tests** and **7 Python harness tests** passed. Combined Rust + isolated Wayland LLVM coverage covered **3,038 of 3,581 lines (84.84%)** across the workspace.

## Test conditions

- Linux x86-64; virtual Sway 1.12 output at 1920 × 1080, scale 1, headless pixman compositor, private D-Bus, private `XDG_CACHE_HOME` (`cliphist` DB), and private `XDG_DATA_HOME/applications`.
- Release build with the local merged 3840 × 2160 wallpaper and `iced_tiny_skia` CPU renderer.
- Synthetic `.desktop` test app, private `cliphist` entries, D-Bus `org.freedesktop.Notifications` calls, and a synthetic capture probe verifying overlay closure before capture runs.
- PSS and CPU count `zura-rice-rs` and exclude the headless compositor, D-Bus daemon, `wtype`, `grim`, and test harness scripts.

## Verified checks

- **Local IPC (`zura-rice-rs ctl <cmd>`):** Verified private `0700` runtime directory and `0600` socket permissions, `SO_PEERCRED` UID verification, live-instance no-clobber protection, oversized-line rejection (including > 512 B whitespace-padded lines), strict error replies on timeout/EOF/saturation, and all 16 commands.
- **Unified Search Overlay (Launcher · Clipboard · Emoji):** Verified on-demand `Layer::Overlay` window creation and `RemoveWindow` teardown, `Tab` mode cycling (`Apps` -> `Clipboard` -> `Emoji`), fuzzy ranking, `.desktop` filtering (`NoDisplay`, `Hidden`, `TryExec`, directory shadowing) and quote-preserving shell-free `Exec=` parsing, detached app launch (`process_group(0)`), private `cliphist` listing/decoding/`wl-copy` selection/`Shift+Delete` deletion, zero clipboard contents in `shell.log` and redacted `ClipEntry` debug output, memory clearing (`clear()` + `shrink_to_fit()`) on close/mode switch, and built-in + custom emoji catalog selection.
- **D-Bus Notifications (`org.freedesktop.Notifications`):** Verified `GetServerInformation`, `GetCapabilities`, `Notify` (normal + critical + `image-data` RGBA + in-place `replaces_id`), sender-isolated `replaces_id` and `CloseNotification`, `NotificationClosed` signal delivery, bounded popup stack/scrollable overflow, pre-validation of `image-data` dimensions/rowstride/length before allocation, concurrency semaphore, and graceful `DoNotQueue` / `NameTaken` fallback.
- **Volume & Brightness OSD:** Verified top-center click-through pill rendering (`VOL`, muted `#FF6B6B` accent, `BRI`), epoch-guarded 1.8 s auto-hide, and `wpctl` / `brightnessctl` output parsing unit tests.
- **Close-before-capture (`snip` / `color-picker`):** Verified all active overlays (`search`, `osd`, `notifications`, `popup`) close and await `Closed` acknowledgements (with bounded fallback) before spawning the capture command, overlapping capture requests are rejected, overlays/tray hover are suppressed during capture, and `slurp` geometry validation rejects malformed/overflow boxes.
- **Checkpoint 1 regressions:** Re-ran `tray`, `edge`, and `reconnect` against the Checkpoint 2 release binary; all passed.

## Limits & untested boundaries

- **`src/osd/system.rs` (`0%` coverage in isolated runs):** `wpctl` and `brightnessctl` live hardware invocations are deliberately not executed against the host audio sink or laptop backlight during isolated tests; their command output parsers (`osd/model.rs`) are unit-tested at 97.50% coverage, and the OSD UI/IPC flow is verified end to end via `ctl osd volume` / `ctl osd brightness`.
- **Real capture tools & compositor:** Headless Sway verifies overlay teardown and synthetic capture-probe execution, not interactive pointer grabs with real `slurp`, `grim`, or `hyprpicker` on Hyprland.
- **Not a login shell yet:** Left/right sidebars, power menu, audio/network/Bluetooth controls, Polkit agent, and lock screen remain out of scope for Checkpoint 2 (planned for Checkpoints 3–4). Testing on Sway does not guarantee identical Hyprland behavior.

## Review fixes applied before finalizing

Three independent reviews (`code-reviewer`, `rust-reviewer`, `security-reviewer`) found **0 CRITICAL** issues and flagged hardening items that were resolved and re-verified:

- Replaced `.output()` / `.status()` subprocess calls in `actions.rs`, `search/clipboard.rs`, and `osd/system.rs` with shared bounded runners using `kill_on_drop(true)`, explicit kill+reap on timeout, and streaming `AsyncReadExt::take` stdout caps.
- Hardened IPC (`src/ipc.rs`, `src/session.rs`) with `0700` parent-dir checks, `SO_PEERCRED` UID verification, `(dev, ino)`-guarded `SocketGuard`, live-socket probe before unlink, `err: busy` / `err: response timeout` / EOF errors (no false `"ok"`), and `SIGINT` + `SIGTERM` shutdown handling.
- Hardened D-Bus notifications (`src/notifications/dbus.rs`, `model.rs`, `view.rs`) to validate `image-data` dimensions/rowstride/array length before copying bytes, bound concurrency via an 8-slot semaphore and send timeouts, bind `replaces_id`/`CloseNotification` to the calling D-Bus sender, emit `ActionInvoked` strictly before `NotificationClosed`, emit `NotificationClosed` on 6th-popup eviction, clear history on `clear_all()`, and wrap cards in a `scrollable`.
- Synchronized close-before-capture on compositor `Closed` events (with bounded fallback) and suppressed new overlays/tray hover while a capture is active.
- Hardened `.desktop` parsing (`src/search/apps.rs`) to reject `%` codes and leading `-` in `argv[0]`, preserve `%` inside quotes, honor `TryExec`/`Path`, launch detached via `process_group(0)`, redact `ClipEntry` `Debug` output, and enforce `O_NOFOLLOW | O_NONBLOCK` + ownership/mode checks on `config.toml`.
