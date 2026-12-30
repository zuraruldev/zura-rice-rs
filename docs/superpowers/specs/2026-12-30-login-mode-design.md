# Checkpoint 6: Opt-In Login Mode and Reversible Switch

## Goal

Add an explicit opt-in login mode (`--login`) and reversible staging, switch, and rollback tooling for `zura-rice-rs` while keeping the default `Isolated` test mode unchanged and never modifying the user's live Hyprland or Quickshell setup during development or testing.

## Design

### 1. Explicit Session Modes and CLI (`src/cli.rs`, `src/session.rs`)

- Introduce `SessionMode::{Isolated, Login}`:
  - Default (`zura-rice-rs` or `zura-rice-rs ctl <cmd>`) stays `SessionMode::Isolated` and runs the existing `Session::preflight_runtime()` and `Session::preflight()` checks with zero relaxation and zero silent fallback to login mode.
  - Explicit `--login` (`zura-rice-rs --login`, `zura-rice-rs ctl --login <cmd>`, or `zura-rice-rs --login ctl <cmd>`) enters `SessionMode::Login`. No ambient environment variable can enable login mode.
  - Add `--help` / `-h` and `--version` / `-V` flags. Reject unknown flags, duplicate `--login`, and extra positional arguments.
- `Session::preflight_login_runtime()` validates:
  - `XDG_RUNTIME_DIR` is absolute, contains no NUL bytes, and passes `verify_private_dir` (regular directory, owned by current UID, mode `0700`).
  - `WAYLAND_SOCKET` is absent.
  - `WAYLAND_DISPLAY` is non-empty, contains no NUL bytes, trailing `/`, `//`, or `..` path components, and resolves to a user-owned, non-group/world-writable Unix socket directly inside `XDG_RUNTIME_DIR`.
  - `DBUS_SESSION_BUS_ADDRESS` uses `unix:path=<abs-path>` (with at most an optional `,guid=<hex>` suffix), rejects `;`, `%`, and control characters, and resolves to a user-owned Unix socket.
  - `HOME` or `XDG_CONFIG_HOME` resolves to an absolute config root (matching `Config::read` XDG fallback rules), and `euid != 0`.
- `Session::verify_wayland_protocols()` verifies `zwlr_layer_shell_v1` and `wp_viewporter` over `Connection::connect_to_env()`.
- Before Wayland preflight and Iced startup, daemon startup calls `ipc::acquire_instance_lock(&runtime)` (`flock` `LOCK_EX | LOCK_NB` on `zura-rice-rs.lock` opened with `openat2(NO_SYMLINKS)`) and holds the lock for the process lifetime so concurrent launches fail immediately without TOCTOU races.

### 2. Confirmed Session Actions in Login Mode (`src/settings/power.rs`, `src/settings/view.rs`, `src/config.rs`)

- In `SessionMode::Isolated`, confirmed Session actions send datagrams ONLY to `zura-session-probe.sock` and never execute session or power binaries. Existing UI text (`Test session only...`, `Simulate ...?`, `Confirm simulation`) stays unchanged.
- In `SessionMode::Login`, the same two-step confirmation flow (Cancel default, explicit confirm required) executes one reviewed command per action with a 30-second bounded timeout and a panel-scoped `session_action: Option<Id>` guard that defers reloads and blocks competing overlays/captures:
  - `Lock`: `["/usr/bin/loginctl", "lock-session"]` (override: `lock_command`)
  - `Logout`: `["/usr/bin/hyprctl", "dispatch", "exit"]` (override: `logout_command`)
  - `Suspend`: `["/usr/bin/systemctl", "suspend"]` (override: `suspend_command`)
  - `Reboot`: `["/usr/bin/systemctl", "reboot"]` (override: `reboot_command`)
  - `Shutdown`: `["/usr/bin/systemctl", "poweroff"]` (override: `shutdown_command`)
- Optional command overrides live ONLY in `config.toml`, are validated with `validate_command_argv`, and are never writable through `preferences.toml` or IPC.
- On exit status 0, Settings closes cleanly. On non-zero exit, spawn failure, or timeout (such as Polkit denial or cancellation), Settings stays open and displays a static error message while logging sanitized status details to stderr.
- Login UI copy clarifies real state changes (`Confirm before changing your session.`, `<Action> now?`, `Confirm <action>`).
- `ctl --login status` appends ` session=login` while `Isolated` status output stays byte-for-byte identical for existing tests.

### 3. Reversible Staging, Switch, and Rollback (`scripts/zura-session.sh`)

- One auditable `bash` script (`set -euo pipefail`) with subcommands `install`, `switch`, `rollback`, `status`, and `uninstall`:
  - `install [--binary PATH] [--wallpaper PATH]`: stages `~/.local/bin/zura-rice-rs` (`0755`), generates `~/.config/zura-rice-rs/config.toml` (`0600`) only when missing, and writes Rust-owned Hyprland Lua files:
    - `~/.config/hypr/hyprland-zura-rs.lua` (top-level entry so `Hyprland --verify-config -c` and `require(...)` resolve `~/.config/hypr/` modules cleanly)
    - `~/.config/hypr/zura-rice-rs/execs.lua` (starts `zura-rice-rs --login`, `/usr/lib/polkit-kde-authentication-agent-1` if present, `gnome-keyring-daemon` if present, `hypridle`, D-Bus activation env update, one `wl-paste --watch cliphist store` per MIME type without `qs`, and cursor theme)
    - `~/.config/hypr/zura-rice-rs/keybinds.lua` (unbinds Quickshell shell binds and binds `zura-rice-rs ctl --login ...` while keeping window, workspace, app, media, zoom, and VM bindings intact)
    - `~/.config/hypr/zura-rice-rs/rules.lua` (`zura-*` layer rules)
    - Never touches `~/.config/hypr/hyprland.lua`, `~/.config/hypr/hypridle.conf`, `~/.config/hypr/hyprlock.conf`, or `~/.config/quickshell/`.
  - `switch`: validates `~/.config/hypr/hyprland-zura-rs.lua` with `Hyprland --verify-config` in a private temporary runtime when `Hyprland` is installed, saves a verbatim backup of `~/.config/hypr/hyprland.lua` (preserving its mode) to `~/.local/share/zura-rice-rs/backup/hyprland.lua.quickshell`, writes `state.env` with SHA-256 checksums before replacing `hyprland.lua`, and atomically writes the managed `~/.config/hypr/hyprland.lua`. Never kills a running shell automatically.
  - `rollback [--force]`: strictly validates `state.env` keys and checksums, checks the managed header and SHA-256 on `~/.config/hypr/hyprland.lua` (refusing to clobber manual edits unless `--force`), atomically restores the exact backup byte-for-byte with original permissions, and clears active state.
  - `uninstall [--purge] [--force]`: rolls back first if active (refusing to delete an inactive backup unless `--force`), removes only Rust-owned files (`~/.local/bin/zura-rice-rs`, `~/.config/hypr/hyprland-zura-rs.lua`, `~/.config/hypr/zura-rice-rs/`, `~/.local/share/zura-rice-rs/`), and preserves `~/.config/zura-rice-rs/` unless `--purge` is passed.
  - `status`: prints staged binary state, config state, active Hyprland mode (`quickshell`, `zura-rice-rs`, or `custom`), and backup checksum status (`verified`, `mismatch`, `present`, or `none`).

### 4. Verification Strategy

- Rust unit and integration tests for CLI parsing, `Session::validate_login`, `ipc::ensure_not_running`, `Config` session command validation, and Login power action dispatch (Cancel default, confirmed stub execution, non-zero failure notice, busy guard, and strict Isolated non-execution).
- Real nested Hyprland 0.57.2 `--login` trial (`bash tests/nested.sh hyprland-login`) running `zura-rice-rs --login` in an isolated login-shaped environment (no `ZURA_HOST_*` variables) with private `loginctl`/`systemctl`/`hyprctl` stubs in `PATH`, verifying bare-binary rejection, duplicate-instance rejection, `SUPER + Escape`, and all 5 real confirmed actions plus failure handling.
- Automated `tests/test_switch.py` testing `scripts/zura-session.sh` (`install`, `status`, `switch`, `rollback`, `uninstall`, idempotency, modified-file protection, `--purge`, and `Hyprland --verify-config`) inside disposable `mktemp -d` fake `$HOME` directories without touching live `$HOME`.
