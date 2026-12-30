# Checkpoint 4: settings and cutover rehearsal

The approved independent-session design calls for Super+Esc, wallpaper choice, session controls and a reversible switch. This branch implements the isolated part only. Never weaken the private-session gate or call host power, authentication or lock services. No login or Quickshell edits.

## Architecture and test plan

1. Test the settings and session IPC grammar and GUI preferences. Keep hand-written TOML and command arguments separate from atomic, private UI preferences. Scan a bounded private wallpaper directory and decode one selection off the UI thread. Preserve the working desktop on invalid input.
2. Open one centered OLED surface for Wallpaper, Sidebar and Session. Support pointer and keyboard, cancel without saving, reuse the existing wallpaper handle, persist only explicit changes and drop draft state on close. Integrate tray suppression, capture acknowledgements, resize and stale task handling.
3. Confirm each session request separately, default to Cancel, and deliver only to a private test receiver. No real power commands or confirmation via IPC. Verify cancellation, single delivery and failure when unavailable.
4. Exercise Super+Escape through the nested compositor, verify pixels, persistence, capture and exclusive overlays. Run all previous scenarios, coverage (>=80%), fmt, Clippy and release mixed-cycle idle budget (<150 MiB PSS and <1% of one core). Measure the test shell, not uninstalled helpers.
5. Review security and correctness, document safe staging, rollback and missing independent-session checks. Commit only to the local feature branch.
