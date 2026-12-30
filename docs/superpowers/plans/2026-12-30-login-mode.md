# Checkpoint 6 Implementation Plan

## Global Constraints

- Zero changes to `zura-rice`, live `~/.config/hypr/`, live Quickshell, live host hardware, live clipboard, or live login autostart.
- Zero new external crates (`Cargo.toml` and `Cargo.lock` untouched).
- Every `src/` file stays below 800 lines (`src/main.rs` stays well below 800 lines by isolating CLI parsing in `src/cli.rs`).
- Preserve 100% strict `SessionMode::Isolated` default behavior and exact `Isolated` `ctl status` format.
- Keep `cargo fmt --check`, `cargo clippy --locked --offline --all-targets -- -D warnings`, all unit/integration tests, all isolated scenarios, and >= 80% combined LLVM line coverage green.

## Steps

1. **CLI & SessionMode (`src/cli.rs`, `src/session.rs`, `src/ipc.rs`, `src/lib.rs`)**:
   - Write RED tests in `tests/isolation.rs` and `tests/ipc.rs` for `Invocation::parse`, `SessionMode::{Isolated, Login}`, `Session::validate_login`, and `ipc::acquire_instance_lock`.
   - Implement `src/cli.rs`, extend `src/session.rs` (`SessionMode`, `LoginEnv`, `validate_login`, `preflight_runtime_for`, `verify_wayland_protocols`, `preflight_for`), and add `ipc::acquire_instance_lock`.
   - Verify GREEN with `cargo test --locked --offline`.

2. **Config Overrides & Login Power Actions (`src/config.rs`, `src/actions.rs`, `src/settings/mod.rs`, `src/settings/power.rs`, `src/settings/view.rs`, `src/main.rs`, `src/overlays.rs`, `src/sidebars.rs`, `config.example.toml`)**:
   - Write RED tests in `tests/desktop.rs` and `src/settings/power.rs` for optional session command validation in `Config`, login command resolution, login action confirmation/dispatch/error handling, and `Isolated` non-execution.
   - Implement `SessionMode` wiring in `App`, `actions::run_session_command` (`30s` bounded timeout), panel-scoped `session_action: Option<Id>` guard (`Message::SessionActionDone`), and mode-aware Settings copy.
   - Verify GREEN with `cargo test --locked --offline --all-targets`.

3. **Reversible Staging, Switch & Rollback Script (`scripts/zura-session.sh`, `tests/test_switch.py`)**:
   - Write `tests/test_switch.py` covering `install`, `status`, `switch`, `rollback`, `uninstall`, idempotency, refusal to clobber user-edited `hyprland.lua`, `--force`, `--purge`, permissions (`0600`/`0700`/`0755`), and real `Hyprland --verify-config` inside disposable fake `$HOME` directories.
   - Implement `scripts/zura-session.sh` and make `bash -n scripts/zura-session.sh` and `python3 -m unittest tests/test_switch.py` pass.

4. **Nested Hyprland Login E2E Scenario (`tests/launch.py`, `tests/hyprland_trial.py`, `tests/test_launch.py`, `tests/coverage.sh`)**:
   - Add `hyprland-login` mode to `tests/launch.py` and `tests/hyprland_trial.py` with private stub `loginctl`/`systemctl`/`hyprctl` scripts, verifying bare-binary rejection, duplicate-instance rejection, `SUPER + Escape` via `ctl --login settings`, Cancel default, all 5 confirmed login actions, and failure handling on stub rejection.
   - Update `tests/test_launch.py` and run all release scenarios plus full LLVM coverage (`tests/coverage.sh`).

5. **Reviews, Docs & Local Commit (`docs/checkpoint-6.md`, `docs/session-rehearsal.md`, `README.md`)**:
   - Run independent `code-reviewer`, `rust-reviewer`, and `security-reviewer` reviews against `5fa557d..HEAD`.
   - Fix all findings, re-verify full suite + coverage, update docs (no em dashes, no personal paths or secrets), and commit locally on `feat/login-switch`.

## Review Focus

- Confirm zero ambient env fallback from `Isolated` to `Login`.
- Confirm `Isolated` mode never spawns power commands even when `config.toml` specifies `lock_command` etc.
- Confirm `preferences.toml` cannot modify session command fields.
- Confirm `scripts/zura-session.sh` handles special paths safely, preserves backups, refuses to clobber manual edits, and never touches live `$HOME` during tests.
