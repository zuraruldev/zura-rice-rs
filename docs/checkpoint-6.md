# Checkpoint 6: Opt-In Login Mode and Reversible Switch

Checkpoint 6 adds an explicit opt-in `--login` mode, confirmed login session actions, single-instance locking, and reversible staging/switch/rollback tooling while leaving the default isolated test mode unchanged and leaving the live Quickshell desktop untouched.

## What Changed

- **CLI and explicit session modes ([`src/cli.rs`](../src/cli.rs), [`src/session.rs`](../src/session.rs)):**
  - Running `zura-rice-rs` or `zura-rice-rs ctl <cmd>` with no `--login` flag remains strictly `SessionMode::Isolated` and rejects any ordinary login environment. No environment variable can enable login mode.
  - Running `zura-rice-rs --login` or `zura-rice-rs ctl --login <cmd>` (or `--login ctl <cmd>`) enters `SessionMode::Login`, refusing `euid == 0` and `WAYLAND_SOCKET`, verifying a private `0700` user-owned `XDG_RUNTIME_DIR`, a user-owned `WAYLAND_DISPLAY` socket inside `XDG_RUNTIME_DIR` with `mode & 0o022 == 0`, a user-owned `unix:path=...` `DBUS_SESSION_BUS_ADDRESS` socket (with optional `,guid=<hex>`), an absolute XDG config root, and `zwlr_layer_shell_v1` + `wp_viewporter`.
  - Added `--help` / `-h` and `--version` / `-V` support.
- **Process-lifetime single-instance lock ([`src/ipc.rs`](../src/ipc.rs), [`src/main.rs`](../src/main.rs)):**
  - Daemon startup acquires an exclusive non-blocking `flock` on `$XDG_RUNTIME_DIR/zura-rice-rs.lock` (opened via `openat2(..., ResolveFlags::NO_SYMLINKS)` and checked for regular file, `nlink == 1`, UID match, and `0600` permissions) before Wayland protocol preflight and holds it for the daemon's lifetime.
  - Concurrent launches fail immediately with `another zura-rice-rs instance is already running` instead of racing on socket binding or creating duplicate layer surfaces.
- **Confirmed login session actions ([`src/settings/power.rs`](../src/settings/power.rs), [`src/settings/view.rs`](../src/settings/view.rs), [`src/actions.rs`](../src/actions.rs), [`src/config.rs`](../src/config.rs)):**
  - `SessionMode::Isolated` continues sending datagrams only to `zura-session-probe.sock` and ignores any configured session commands.
  - `SessionMode::Login` preserves the two-step inline confirmation (Cancel is always default) and runs one reviewed command per action with a 30-second bounded timeout and direct `Command::new(program).args(args)` execution (no shell):
    - `Lock`: `["/usr/bin/loginctl", "lock-session"]` (`lock_command` override)
    - `Logout`: `["/usr/bin/hyprctl", "dispatch", "exit"]` (`logout_command` override)
    - `Suspend`: `["/usr/bin/systemctl", "suspend"]` (`suspend_command` override)
    - `Reboot`: `["/usr/bin/systemctl", "reboot"]` (`reboot_command` override)
    - `Shutdown`: `["/usr/bin/systemctl", "poweroff"]` (`shutdown_command` override)
  - Optional overrides live only in `config.toml` (checked for directory ownership/writability, `nlink == 1`, and validated executable/argument safety) and cannot be modified via `preferences.toml` or IPC.
  - While an action is in flight, a panel-scoped `session_action: Option<Id>` guard disables Settings buttons, defers `SIGHUP` reloads, and blocks competing overlays or captures until completion. Failures or denials keep Settings open with a static inline notice.
  - `ctl --login status` appends ` session=login` while `Isolated` status output stays unchanged.
- **Reversible staging, switch, and rollback ([`scripts/zura-session.sh`](../scripts/zura-session.sh)):**
  - `install [--binary PATH] [--wallpaper PATH]` stages `~/.local/bin/zura-rice-rs` (`0755`), creates `~/.config/zura-rice-rs/config.toml` (`0600`) only when absent, and writes `~/.config/hypr/hyprland-zura-rs.lua` plus `~/.config/hypr/zura-rice-rs/{execs,rules,keybinds}.lua` without modifying `~/.config/hypr/hyprland.lua` or Quickshell.
  - `switch` verifies `hyprland-zura-rs.lua` with `Hyprland --verify-config` inside a disposable temporary runtime, backs up `hyprland.lua` verbatim (preserving permissions and SHA-256), writes `state.env` before atomically replacing `hyprland.lua`, and never kills a running shell.
  - `rollback` validates `state.env` and checksums strictly, refuses to overwrite manual edits without `--force`, and restores the exact original `hyprland.lua` byte-for-byte.
  - `uninstall [--purge]` rolls back first if active, refuses to delete an inactive backup unless `--force`, and removes only Rust-owned files (preserving `~/.config/zura-rice-rs/` unless `--purge` is passed).
  - `status` reports active mode (`quickshell`, `zura-rice-rs`, or `custom`), staged artifacts, and backup checksum state (`verified`, `mismatch`, `present`, or `none`).

## Review Hardening Applied

Three independent reviews (`code-reviewer`, `rust-reviewer`, `security-reviewer`) ran against `5fa557d..HEAD` (0 CRITICAL). All HIGH and key MEDIUM findings were resolved before final verification:

1. Replaced probe-then-bind `ensure_not_running` with held `flock` `InstanceLock` (`src/ipc.rs`, `src/main.rs`) to eliminate startup TOCTOU races and blocking `connect()`.
2. Changed default session commands to absolute `/usr/bin/*` paths, raised session timeout to 30 seconds, sanitized session error logs, and added `config.toml` directory/`nlink` checks (`src/settings/power.rs`, `src/actions.rs`, `src/config.rs`).
3. Replaced boolean `session_busy` with panel-scoped `session_action: Option<Id>`, guarding `Reload`, `Close`, sidebars, search, capture, and desktop `Resize`, and disabling Settings controls while busy (`src/main.rs`, `src/overlays.rs`, `src/sidebars.rs`, `src/settings/*`).
4. Tightened `Session::validate_login` and `preflight_login_runtime` (root refusal, trailing-slash rejection, strict `unix:path=` D-Bus socket validation, XDG config fallback, Wayland socket write-bit check) and moved signal stream helpers into `src/session.rs` so `src/main.rs` stands at 759 lines.
5. Hardened `scripts/zura-session.sh`: persisted `state.env` before swapping `hyprland.lua`, enforced strict `load_state` key/value/checksum validation, preserved original `hyprland.lua` mode, added ancestor symlink checks and trailing-slash stripping, full `LC_ALL=C` control-character rejection and buffered config writes, quoted `$HOME` in generated Lua, scoped `pkill -u` restart wait, explicit D-Bus env allowlist, `mv -fT` with temp cleanup traps, and backup checksum verification in `status`.

## Verification Summary

All checks were re-run cleanly after the final edits on branch `feat/login-switch` with zero external crate changes (`Cargo.toml` and `Cargo.lock` unchanged) and zero modifications to live `~/.config/hypr/` or `zura-rice`:

- `cargo fmt --check`: PASS
- `cargo clippy --locked --offline --all-targets -- -D warnings`: PASS (0 warnings)
- `cargo test --locked --offline --all-targets`: PASS (61 Rust tests: 19 bin unit tests + 42 integration tests across 8 test suites)
- `bash -n scripts/zura-session.sh`: PASS
- `python3 -m unittest discover -s tests -p 'test_*.py' -v`: PASS (17 tests, including disposable-HOME lifecycle, corrupted-state/missing-state protection, symlink rejection, space-in-HOME, control-char rejection, and real `Hyprland --verify-config`)
- Disposable copy of real `~/.config/hypr/` in `/tmp`: `install` -> `switch` (`Hyprland --verify-config` passed) -> `status` (`backup=verified`) -> `rollback` (byte-for-byte identical) -> `uninstall`: PASS
- Release binary (`target/release/zura-rice-rs`, 14 MiB, SHA-256 `83ce0b27a2cd8ebd7876ccaaf72ed26de3a04c8eb15b3748f2118c3637c840ad`, dynamically linked only to `libgcc_s`, `libm`, `libc`):
  - `bash tests/nested.sh hyprland-login`: PASS (bare binary rejected, duplicate `--login` rejected via `flock`, `SUPER + Escape` via `ctl --login`, Cancel default, all 5 confirmed commands via `config.toml` overrides to private stubs, denial handling verified)
  - `bash tests/nested.sh hyprland`: PASS (isolated mode + independent `hypridle`/`hyprlock`, zero `power.log` created)
  - `bash tests/nested.sh settings`: PASS (`22.47 MiB` PSS)
  - `bash tests/nested.sh sidebars`: PASS (`22.43 MiB` PSS)
  - `bash tests/nested.sh overlays`: PASS (`22.22 MiB` PSS)
  - `bash tests/nested.sh tray`: PASS (`22.36 MiB` PSS)
  - `bash tests/nested.sh edge`: PASS (`22.26 MiB` PSS)
  - `bash tests/nested.sh reconnect`: PASS (`22.24 MiB` PSS)
- `CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true bash tests/coverage.sh`: PASS, **86.01%** combined LLVM line coverage (`6,177 / 7,182` lines; `settings/power.rs` 96.59%, `settings/view.rs` 91.12%, `session.rs` 83.08%)
- Zero leaked `/tmp/zh*` directories.
