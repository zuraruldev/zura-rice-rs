# Checkpoint 5: 100-cycle memory fix and isolated Hyprland 0.57.2 trial

This checkpoint investigates the 57 MiB mixed-use memory rise observed in Checkpoint 4, fixes the underlying leak across 100 mixed cycles, and validates `zura-rice-rs` directly on an isolated nested Hyprland 0.57.2 compositor alongside independent `hypridle`, `hyprlock`, `playerctl`, and `wl-paste` / `cliphist`. Your live desktop, Quickshell installation, login session, and hardware state remain untouched.

## 100-cycle mixed-use soak: root cause and fix

Running 4 consecutive batches of 25 full mixed cycles (Left Sidebar, Settings + wallpaper preview, Sidebar toggle, Session confirmation, Launcher, Right Sidebar, and Emoji picker) against the Checkpoint 4 binary (`fcf5cb6`) exposed real linear PSS growth that breached the 150 MiB ceiling at 75 and 100 cycles (`38.17 -> 90.10 -> 131.68 -> 164.91 -> 206.20 MiB`).

Inspecting `/proc/<pid>/smaps` at cycle 100 showed **seven 21.2 MiB glibc per-thread arenas** (`148.4 MiB` total). Each wallpaper preview decoded at full `1920 x 1080` (`20.7 MiB` peak RGB8/RGBA8 resize buffers) across rotating `tokio::spawn_blocking` threads, and glibc retained each worker's arena after dynamic `M_MMAP_THRESHOLD` inflation.

Three fixes resolved the leak without adding any crates (`Cargo.toml` and `Cargo.lock` unchanged):

- **Preview-sized decoding (`src/settings/mod.rs`):** Settings wallpaper previews now decode at the actual `384 x 216` preview frame size (`331 KiB` RGBA) and call `App::load()` for a full-resolution decode only when the user commits a wallpaper change.
- **Exact-size fast path (`src/wallpaper.rs`):** `fit_cover` skips `resize_exact` when cropped dimensions already match the requested size.
- **Startup glibc allocator tuning (`src/session.rs`, `src/main.rs`):** `unsafe fn tune_allocator()` runs once at the start of `main()` before threads spawn (`M_ARENA_MAX = 2`, `M_MMAP_THRESHOLD = 128 KiB`), so large transient image/font buffers `mmap` directly and return to the OS via `munmap` on drop.

### Measured 100-cycle mixed soak (`mixed-soak`, 60 s idle windows, merged 4K wallpaper)

| Cycles | Before fix (Median / Max PSS) | After fix (`216f38cf`, Median / Max PSS) | CPU after fix (1 core) |
| ---: | ---: | ---: | ---: |
| 0 (idle before) | 38.17 MiB | **38.18 MiB** | 0.017% |
| 25 mixed cycles | 90.10 MiB | **40.52 MiB** | 0.033% |
| 50 mixed cycles | 131.68 MiB | **41.16 MiB** | 0.033% |
| 75 mixed cycles | 164.91 MiB (FAIL) | **41.28 MiB** | 0.017% |
| 100 mixed cycles | 206.20 MiB (FAIL) | **41.43 MiB** | 0.033% |

After the fix, median and maximum sampled PSS across all 61 samples stayed flat at **41.43 MiB** after 100 full mixed cycles (total growth across cycles 25 to 100 was **+0.91 MiB**, `0.012 MiB/cycle`), a **164.8 MiB (5x)** reduction from the pre-fix 100-cycle run and **3.6x below** the 150 MiB limit. Note: the final reviewed release binary (`3783aa200d704d60`, 14 MiB) only changed `tune_allocator()`'s Rust signature to `pub unsafe fn` with `std::ffi::c_int` and `std::sync::Once`, keeping identical `mallopt` calls.

## Isolated nested Hyprland 0.57.2 trial (`bash tests/nested.sh hyprland`)

Aquamarine 0.16.0 binds `xdg_wm_base` at version 6, which fails on headless Sway 1.12 and Weston 16.0.93 (both advertise v5). Running virtual `kwin_wayland` 6.8.4 (`--virtual --no-lockscreen --width 1920 --height 1080`) inside the private runtime provides `xdg_wm_base` v6 and dmabuf headlessly, and Wayland socket handover (`Hyprland --socket wayland-1 --wayland-fd <fd>`) places Hyprland's real socket inside `$XDG_RUNTIME_DIR` (`zura-test.*`) while keeping Hyprland's IPC socket path under Linux's 108-byte `UNIX_PATH_MAX` limit. Unmodified `Session::preflight()` passes with zero changes to `src/session.rs` isolation checks.

### Verified on real Hyprland 0.57.2 (release binary `3783aa200d704d60`)

- **Layer-shell surfaces and renderer:** Verified `iced_tiny_skia`, NoirClock render over the merged 4K wallpaper, and `hyprctl layers -j` showing `zura-desktop` (layer 0, `1920 x 1080`) and `zura-edge` (layer 2, `2 x 1080`).
- **Private session and empty system D-Bus:** Verified unique ownership (zero queued owners) of `org.freedesktop.Notifications` and `org.kde.StatusNotifierWatcher` on a private session daemon with no `<standard_session_servicedirs/>` host activation, plus an empty private system bus (`DBUS_SYSTEM_BUS_ADDRESS`) blocking host `logind`/Polkit access.
- **Independent clipboard watcher:** Verified live `wl-paste --type text --watch cliphist store` storing a synthetic entry in private `XDG_CACHE_HOME` on Hyprland.
- **Real Hyprland `SUPER + Escape` keybind and focus:** Verified `hl.bind("SUPER + Escape", ...)` opens `zura-settings`, immediate `Tab` advances `Wallpaper -> Sidebar -> Session`, and `Escape` removes `zura-settings`.
- **Real `playerctl` + MPRIS2, sidebars, and close-before-capture:** Verified `/usr/bin/playerctl -p zuratest metadata title` alongside Left Sidebar Media, exclusive Right Sidebar (`zura-sidebar-right`), and `ctl snip` closing overlays before the capture probe executes.
- **Independent `hypridle` + `hyprlock` surviving shell stop:** Verified `hypridle 0.1.8` fires its 2-second `ext_idle_notify_v1` timeout on Hyprland and `hyprlock 0.9.8` binds `ext_session_lock_manager_v1` and remains running after `zura-rice-rs` is stopped.

## Verification summary

- `cargo fmt --check` and `cargo clippy --locked --offline --all-targets -- -D warnings`: 0 warnings.
- **54 Rust tests** and **12 Python harness tests** passed.
- All **7** isolated release scenarios passed: `hyprland`, `settings`, `sidebars`, `overlays`, `tray`, `edge`, and `reconnect` (zero leaked `/tmp/zh*` directories).
- Combined Rust + isolated Wayland LLVM coverage: **85.73% lines** (`5,775 / 6,736`), **82.28% regions**, **86.34% functions**.
- Three independent reviews (`rust-reviewer`, `security-reviewer`, `python-reviewer`) identified `tune_allocator` soundness, `SIGTERM` child-group cleanup, FD closing, and D-Bus system-bus isolation; all findings were fixed and re-verified before committing.

## Remaining gates before replacing Quickshell

The following checks cannot be safely performed inside a nested compositor without touching the host system bus, PAM, or hardware, and require a separate authorized login-session trial (with Quickshell kept intact as fallback):

- **Polkit agent (`polkit-kde-authentication-agent-1`):** Registers on the real system bus (`org.freedesktop.PolicyKit1`) against a real `logind` session; test allow, deny, and cancel in a disposable login session or VM.
- **Real PAM unlock, suspend, and resume with `hyprlock`/`hypridle`:** Nested testing proved `ext_idle_notify_v1` firing and `hyprlock` surviving shell exit, not PAM authentication or `logind` suspend/resume hooks.
- **Real hardware and power services:** NetworkManager, BlueZ, PipeWire, laptop backlight, real MPRIS players (Firefox/Spotify/mpv), and connecting Session actions to real `loginctl`/`systemctl`/`hyprctl dispatch exit` remain stubbed/simulated until a separately approved login-session switch.
- **Login entry and rollback rehearsal:** Keep the existing Quickshell login entry untouched and stage a separate opt-in session entry only when authorized.
