# Checkpoint 2: Daily Overlays Implementation Plan

> **For agentic workers:** Executing inline in this session per user choice, followed by fresh independent reviews.

**Goal:** Add local IPC, unified app/clipboard/emoji search, native D-Bus notifications, volume/brightness OSD, and overlay-safe screenshot/color-picker triggers to `zura-rice-rs` without inflating idle memory.

**Architecture:** Each overlay owns a pure state model (`model.rs`), async/platform adapter, and pitch-black OLED Iced view (`view.rs`). Overlay layer surfaces exist only while visible and are removed via `RemoveWindow` on close. Clipboard entries load on demand and clear immediately on close with zero logging.

**Tech Stack:** Rust 2024, Iced 0.14 (`tiny-skia`), `iced_layershell 0.19.1`, `tokio` (`net`, `io-util`, `process`), `zbus 5` (`#[zbus::interface]`), `cliphist`, `wl-copy`, `wpctl`, `brightnessctl`, `grim`, `slurp`, `hyprpicker`.

**Spec:** [Checkpoint 2 design](../specs/2026-12-30-daily-overlays-design.md)

## Global Constraints

- Work only on branch `feat/daily-overlays` in `~/Projects/zura-rice-rs`. Never touch `~/Projects/zura-rice`, live Quickshell, live D-Bus, live clipboard, or autostart.
- Zero new external crates (`Cargo.lock` unchanged); only add `tokio` features already present (`net`, `io-util`, `process`).
- Keep `iced_layershell::disable_clipboard()` active; use `wl-copy` for clipboard writes. Never log clipboard content.
- Keep idle PSS well below 150 MiB and idle CPU < 1%; destroy overlay windows when closed.

## Review Focus

1. Clipboard contents must never appear in stdout, stderr, logs, or error messages, and must be dropped from memory when closing or switching away from Clipboard mode.
2. `snip` and `color-picker` must close all overlays (search, tray popup, notifications, OSD) before invoking external capture tools, and prevent overlapping invocations.
3. `.desktop` `Exec` parsing must never invoke a shell (`sh -c`) and must strip freedesktop `%` field codes safely.
4. `org.freedesktop.Notifications` must bound strings, actions, icon sizes, and popup counts, and degrade gracefully on `NameTaken`.
5. IPC socket must live strictly inside the validated private runtime directory with `0600` permissions, line size cap, and timeout.

### 1. Theme tokens, IPC, and Actions (TDD)

**Files:** `Cargo.toml`, `src/theme.rs`, `src/session.rs`, `src/ipc.rs`, `src/actions.rs`, `src/config.rs`, `tests/ipc.rs`.

- [x] Write failing unit tests in `tests/ipc.rs` for IPC command parsing, serialization, oversized/malformed rejection, socket roundtrip, `slurp` geometry validation, and capture overlap guard.
- [x] Implement `src/theme.rs` (WCAG AA pitch-black OLED palette), `Session::preflight_socket()` in `src/session.rs`, Unix-socket IPC server/client in `src/ipc.rs`, and capture/color-picker runners in `src/actions.rs`.
- [x] Extend `Config` in `src/config.rs` with optional `emoji_file`, `snip_command`, and `color_picker_command` (validated absolute paths / non-empty exec tokens) while preserving Checkpoint 1 defaults.
- [x] Verify `cargo test --locked --test ipc`.

### 2. Search Engine: Apps, Clipboard, Emoji (TDD)

**Files:** `src/search/{mod,model,apps,clipboard,emoji,view}.rs`, `tests/search.rs`.

- [x] Write failing tests in `tests/search.rs` covering fuzzy ranking, `.desktop` parsing (`NoDisplay`, `Hidden`, quoted `Exec`, `%u`/`%F`/`%%` field codes), `cliphist` line parsing (text + binary image detection + redaction), on-demand clipboard clearing on close/mode switch, built-in + custom emoji parsing, and keyboard navigation (`Up`/`Down`/`Enter`/`Tab`/`Escape`).
- [x] Implement `src/search/{model,apps,clipboard,emoji,view}.rs`.
- [x] Verify `cargo test --locked --test search`.

### 3. Notifications Daemon & OSD (TDD)

**Files:** `src/notifications/{mod,model,dbus,view}.rs`, `src/osd/{mod,model,system,view}.rs`, `tests/overlays.rs`.

- [x] Write failing tests in `tests/overlays.rs` covering notification ID allocation, `replaces_id`, urgency timeouts, bounds (5 visible, 64 history, icon limits, string truncation), dismiss reasons, `wpctl` and `brightnessctl` output parsing, and OSD epoch cancellation.
- [x] Implement `src/notifications/{model,dbus,view}.rs` and `src/osd/{model,system,view}.rs`.
- [x] Verify `cargo test --locked --test overlays`.

### 4. Daemon Integration & CLI `ctl` Subcommand

**Files:** `src/lib.rs`, `src/main.rs`, `src/panel.rs`, `src/desktop.rs`, `config.example.toml`.

- [x] Add `ctl` CLI subcommand dispatch in `src/main.rs` before daemon startup.
- [x] Wire IPC listener, D-Bus notification server, on-demand search/OSD/notification layer surfaces, auto-focus on search `text_input`, keyboard routing (`Up`/`Down`/`Enter`/`Tab`/`Delete`/`Escape`), and close-before-capture orchestration.
- [x] Add unit tests in `src/main.rs` proving `snip`/`color-picker` close all active overlays, clipboard state clears on close, and overlay `Resize`/`Closed` events never clobber desktop size.
- [x] Verify `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked --all-targets`.

### 5. Isolated Nested Integration, Coverage & Benchmark

**Files:** `tests/nested.sh`, `tests/launch.py`, `tests/scenario.py`, `tests/coverage.sh`, `docs/checkpoint-2.md`, `README.md`.

- [x] Add `overlays` isolated test scenario in `tests/scenario.py` (with private `cliphist` db, synthetic `.desktop` app, `notify-send` / D-Bus `Notify` + `CloseNotification` + `ActionInvoked`, `ctl osd volume` / `brightness`, `ctl launcher` / `clipboard` / `emoji` typing & selection, and `ctl snip` / `color-picker` verifying overlay closes before synthetic capture script executes).
- [x] Run isolated `tray`, `edge`, `reconnect`, and `overlays` tests + capture stripped preview screenshots in `target/previews/`.
- [x] Run `bash tests/coverage.sh` (require ≥80% project line coverage) and release PSS/CPU benchmark (idle, after overlay open/close cycles, and post-settle memory return).
- [x] Dispatch fresh independent reviewers (`code-reviewer`, `rust-reviewer`, `security-reviewer`) on `feat/desktop-core..HEAD`, fix any critical/high findings, re-verify, and report Checkpoint 2 results.
