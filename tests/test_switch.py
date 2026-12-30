"""Disposable-HOME tests for scripts/zura-session.sh (never touches live HOME)."""
import hashlib
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile
import tomllib
import unittest


ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / 'scripts/zura-session.sh'


class ZuraSessionScriptTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix='zura-switch-test.'))
        self.addCleanup(lambda: shutil.rmtree(self.tmp, ignore_errors=True))
        self.home = self.tmp / 'home'
        self.home.mkdir(mode=0o700)
        self.hypr = self.home / '.config/hypr'
        (self.hypr / 'hyprland/shellOverrides').mkdir(parents=True)
        (self.hypr / 'custom').mkdir(parents=True)
        (self.home / '.config/quickshell/zura-rice').mkdir(parents=True)
        (self.home / '.config/quickshell/zura-rice/shell.qml').write_text('// untouched\n')

        # Synthetic copy of the Hyprland 0.57.2 Lua module layout
        (self.hypr / 'hyprland/lib.lua').write_text(
            'HOME = os.getenv("HOME")\n'
            'function is_file_exists(name)\n'
            '  local f = io.open(name, "r")\n'
            '  if f ~= nil then io.close(f); return true end\n'
            '  return false\n'
            'end\n'
        )
        (self.hypr / 'hyprland/services.lua').write_text('-- services\n')
        (self.hypr / 'hyprland/env.lua').write_text('hl.env("QT_QPA_PLATFORM", "wayland;xcb")\n')
        (self.hypr / 'hyprland/execs.lua').write_text(
            'hl.on("hyprland.start", function() hl.exec_cmd("qs -c $qsConfig") end)\n'
        )
        (self.hypr / 'hyprland/general.lua').write_text('hl.config({ general = { border_size = 1 } })\n')
        (self.hypr / 'hyprland/rules.lua').write_text(
            'hl.layer_rule({ match = { namespace = "quickshell:.*" }, blur = true })\n'
        )
        (self.hypr / 'hyprland/colors.lua').write_text('-- colors\n')
        (self.hypr / 'hyprland/keybinds.lua').write_text(
            'hl.bind("SUPER + SUPER_L", hl.dsp.exec_cmd("qs ipc call search toggle"), { release = true })\n'
            'hl.bind("SUPER + V", hl.dsp.global("quickshell:overviewClipboardToggle"))\n'
            'hl.bind("SUPER + A", hl.dsp.global("quickshell:sidebarLeftToggle"))\n'
            'hl.bind("SUPER + N", hl.dsp.global("quickshell:sidebarRightToggle"))\n'
            'hl.bind("CTRL + ALT + Delete", hl.dsp.global("quickshell:sessionToggle"))\n'
            'hl.bind("SUPER + SHIFT + S", hl.dsp.global("quickshell:regionScreenshot"))\n'
            'hl.bind("SUPER + Q", hl.dsp.window.close())\n'
        )
        (self.hypr / 'custom/env.lua').write_text('hl.env("XCURSOR_THEME", "Breeze_Light")\n')
        (self.hypr / 'custom/keybinds.lua').write_text(
            'hl.bind("SUPER + escape", hl.dsp.global("quickshell:settingsToggle"))\n'
        )
        (self.hypr / 'custom/variables.lua').write_text('hl.env("qsConfig", "zura-rice")\n')
        (self.hypr / 'hyprland/shellOverrides/main.lua').write_text(
            'hl.config({ decoration = { rounding = 22 } })\n'
        )
        self.orig_hyprland = (
            '-- original quickshell entry\n'
            'require("hyprland.lib")\n'
            'require("hyprland.services")\n'
            'require("hyprland.env")\n'
            'require("hyprland.execs")\n'
            'require("hyprland.general")\n'
            'require("hyprland.rules")\n'
            'require("hyprland.colors")\n'
            'require("hyprland.keybinds")\n'
            'require("custom.keybinds")\n'
            'require("hyprland.shellOverrides.main")\n'
        )
        (self.hypr / 'hyprland.lua').write_text(self.orig_hyprland)
        (self.hypr / 'hypridle.conf').write_text('general { lock_cmd = hyprlock }\n')

        self.fake_bin = self.tmp / 'zura-rice-rs'
        self.fake_bin.write_text('#!/bin/sh\necho zura-rice-rs-stub\n')
        self.fake_bin.chmod(0o755)
        self.wall = self.home / 'Pictures/Wallpapers/noir.png'
        self.wall.parent.mkdir(parents=True)
        self.wall.write_bytes(b'\x89PNG\r\n\x1a\n')

        self.verify_rt = self.tmp / 'rt'
        self.verify_rt.mkdir(mode=0o700)
        self.env = {
            'HOME': str(self.home),
            'XDG_CONFIG_HOME': str(self.home / '.config'),
            'XDG_DATA_HOME': str(self.home / '.local/share'),
            'TMPDIR': str(self.tmp),
            'PATH': '/usr/bin:/bin',
            'LANG': 'C.UTF-8',
        }
        self.verify_env = self.env | {'XDG_RUNTIME_DIR': str(self.verify_rt)}

    def run_script(self, *args, check=True):
        return subprocess.run(
            ['/usr/bin/bash', str(SCRIPT), *args],
            env=self.env, capture_output=True, text=True, check=check, timeout=15,
        )

    def test_full_install_switch_rollback_uninstall_lifecycle(self):
        # Initial status before install
        st = self.run_script('status').stdout
        self.assertIn('mode=quickshell', st)
        self.assertIn('binary=missing', st)

        # Install stages files without modifying hyprland.lua
        self.run_script('install', '--binary', str(self.fake_bin), '--wallpaper', str(self.wall))
        self.assertEqual((self.hypr / 'hyprland.lua').read_text(), self.orig_hyprland)
        staged_bin = self.home / '.local/bin/zura-rice-rs'
        self.assertTrue(staged_bin.is_file())
        self.assertEqual(stat.S_IMODE(staged_bin.stat().st_mode), 0o755)

        cfg_path = self.home / '.config/zura-rice-rs/config.toml'
        self.assertEqual(stat.S_IMODE(cfg_path.stat().st_mode), 0o600)
        cfg = tomllib.loads(cfg_path.read_text())
        self.assertEqual(cfg['wallpaper'], str(self.wall))
        self.assertEqual(cfg['clock_position'], [312, 504])

        # Re-running install preserves existing user config.toml
        cfg_path.write_text('clock_position = [100, 200]\n')
        self.run_script('install', '--binary', str(self.fake_bin))
        self.assertEqual(tomllib.loads(cfg_path.read_text())['clock_position'], [100, 200])

        # Generated entry verifies cleanly under real Hyprland --verify-config
        entry = self.hypr / 'hyprland-zura-rs.lua'
        self.assertTrue(entry.is_file())
        if Path('/usr/bin/Hyprland').is_file():
            verify = subprocess.run(
                ['/usr/bin/Hyprland', '--verify-config', '-c', str(entry)],
                env=self.verify_env, capture_output=True, text=True, timeout=15,
            )
            self.assertEqual(verify.returncode, 0, verify.stdout + verify.stderr)
            self.assertIn('config ok', verify.stdout)

        # Switch backs up hyprland.lua verbatim (preserving 0600 mode) and switches cleanly
        (self.hypr / 'hyprland.lua').chmod(0o600)
        orig_sha = hashlib.sha256(self.orig_hyprland.encode()).hexdigest()
        self.run_script('switch')
        self.run_script('switch')
        st = self.run_script('status').stdout
        self.assertIn('mode=zura-rice-rs', st)
        self.assertIn('backup=verified', st)
        self.assertIn('require("hyprland-zura-rs")', (self.hypr / 'hyprland.lua').read_text())

        # Verify switched hyprland.lua also passes Hyprland --verify-config
        if Path('/usr/bin/Hyprland').is_file():
            verify2 = subprocess.run(
                ['/usr/bin/Hyprland', '--verify-config', '-c', str(self.hypr / 'hyprland.lua')],
                env=self.verify_env, capture_output=True, text=True, timeout=15,
            )
            self.assertEqual(verify2.returncode, 0, verify2.stdout + verify2.stderr)
            self.assertIn('config ok', verify2.stdout)

        # Quickshell & hypridle untouched
        self.assertEqual((self.home / '.config/quickshell/zura-rice/shell.qml').read_text(), '// untouched\n')
        self.assertEqual((self.hypr / 'hypridle.conf').read_text(), 'general { lock_cmd = hyprlock }\n')

        # Rollback restores exact byte-for-byte original hyprland.lua and its 0600 mode
        self.run_script('rollback')
        self.run_script('rollback')
        restored = (self.hypr / 'hyprland.lua').read_text()
        self.assertEqual(restored, self.orig_hyprland)
        self.assertEqual(hashlib.sha256(restored.encode()).hexdigest(), orig_sha)
        self.assertEqual(stat.S_IMODE((self.hypr / 'hyprland.lua').stat().st_mode), 0o600)
        self.assertIn('mode=quickshell', self.run_script('status').stdout)

        # Uninstall while active rolls back first, removes only Rust-owned files, preserves config.toml
        self.run_script('switch')
        self.run_script('uninstall')
        self.assertEqual((self.hypr / 'hyprland.lua').read_text(), self.orig_hyprland)
        self.assertFalse(staged_bin.exists())
        self.assertFalse(entry.exists())
        self.assertFalse((self.hypr / 'zura-rice-rs').exists())
        self.assertFalse((self.home / '.local/share/zura-rice-rs').exists())
        self.assertTrue(cfg_path.exists())
        self.assertTrue((self.home / '.config/quickshell/zura-rice/shell.qml').exists())

        # Uninstall --purge also removes ~/.config/zura-rice-rs
        self.run_script('install', '--binary', str(self.fake_bin))
        self.run_script('uninstall', '--purge')
        self.assertFalse((self.home / '.config/zura-rice-rs').exists())

    def test_rollback_refuses_to_clobber_manual_edits_without_force(self):
        self.run_script('install', '--binary', str(self.fake_bin))
        self.run_script('switch')
        # Modifying body while keeping managed marker still fails checksum guard
        (self.hypr / 'hyprland.lua').write_text('-- managed-by: zura-rice-rs\n-- edited\n')
        self.assertNotEqual(self.run_script('rollback', check=False).returncode, 0)
        # Replacing marker reports mode=custom and refuses rollback without --force
        (self.hypr / 'hyprland.lua').write_text('-- hand edited by user\n')
        self.assertIn('mode=custom', self.run_script('status').stdout)
        bad = self.run_script('rollback', check=False)
        self.assertNotEqual(bad.returncode, 0)
        self.assertEqual((self.hypr / 'hyprland.lua').read_text(), '-- hand edited by user\n')

        self.run_script('rollback', '--force')
        self.assertEqual((self.hypr / 'hyprland.lua').read_text(), self.orig_hyprland)

    def test_corrupted_state_and_missing_state_never_delete_backup_or_hyprland(self):
        self.run_script('install', '--binary', str(self.fake_bin))
        self.run_script('switch')
        state_file = self.home / '.local/share/zura-rice-rs/state.env'
        backup = self.home / '.local/share/zura-rice-rs/backup/hyprland.lua.quickshell'
        saved_state = state_file.read_text()

        # Malformed value in state.env fails closed instead of skipping checksum checks
        state_file.write_text('ACTIVE=1\nPREV_EXISTED=bad\nMANAGED_SHA256=bad\n')
        self.assertNotEqual(self.run_script('rollback', check=False).returncode, 0)
        self.assertTrue(backup.is_file())

        # Missing state.env while managed marker & backup exist refuses deletion
        state_file.unlink()
        self.assertNotEqual(self.run_script('rollback', check=False).returncode, 0)
        self.assertNotEqual(self.run_script('uninstall', check=False).returncode, 0)
        self.assertTrue(backup.is_file() and (self.hypr / 'hyprland.lua').is_file())

        # Corrupted backup reports backup=mismatch and fails rollback
        state_file.write_text(saved_state)
        backup.write_text('-- corrupted\n')
        self.assertIn('backup=mismatch', self.run_script('status').stdout)
        self.assertNotEqual(self.run_script('rollback', check=False).returncode, 0)

    def test_switch_without_existing_hyprland_and_control_char_and_space_home(self):
        # PREV_EXISTED=0 path creates managed hyprland.lua and removes it cleanly on rollback
        (self.hypr / 'hyprland.lua').unlink()
        self.run_script('install', '--binary', str(self.fake_bin))
        self.run_script('switch')
        self.assertTrue((self.hypr / 'hyprland.lua').is_file())
        self.run_script('rollback')
        self.assertFalse((self.hypr / 'hyprland.lua').exists())

        # Control character in --wallpaper does not write partial config.toml
        cfg_path = self.home / '.config/zura-rice-rs/config.toml'
        cfg_path.unlink()
        bad_wall = self.home / 'Pictures/Wallpapers/esc\x1bname.png'
        bad_wall.write_bytes(b'\x89PNG\r\n\x1a\n')
        self.assertNotEqual(
            self.run_script('install', '--binary', str(self.fake_bin), '--wallpaper', str(bad_wall), check=False).returncode,
            0,
        )
        self.assertFalse(cfg_path.exists())

        # Spaces in HOME work cleanly and quote $HOME in generated Lua
        space_home = self.tmp / 'home with spaces'
        space_home.mkdir(mode=0o700)
        space_env = self.env | {
            'HOME': str(space_home),
            'XDG_CONFIG_HOME': str(space_home / '.config'),
            'XDG_DATA_HOME': str(space_home / '.local/share'),
        }
        subprocess.run(
            ['/usr/bin/bash', str(SCRIPT), 'install', '--binary', str(self.fake_bin)],
            env=space_env, check=True, capture_output=True, text=True, timeout=15,
        )
        execs = (space_home / '.config/hypr/zura-rice-rs/execs.lua').read_text()
        self.assertIn('"$HOME/.local/bin/zura-rice-rs" --login', execs)

    def test_switch_requires_install_and_rejects_symlinks_and_bad_wallpaper(self):
        self.assertNotEqual(self.run_script('switch', check=False).returncode, 0)
        self.assertNotEqual(
            self.run_script('install', '--binary', str(self.fake_bin), '--wallpaper', 'relative.png', check=False).returncode,
            0,
        )
        # Refuse symlink at hyprland.lua and trailing-slash symlinked parent dir
        target = self.tmp / 'target.lua'
        target.write_text('-- target\n')
        (self.hypr / 'hyprland.lua').unlink()
        (self.hypr / 'hyprland.lua').symlink_to(target)
        self.run_script('install', '--binary', str(self.fake_bin))
        self.assertNotEqual(self.run_script('switch', check=False).returncode, 0)

        link_cfg = self.tmp / 'cfg-link'
        link_cfg.symlink_to(self.home / '.config')
        bad_env = self.env | {'XDG_CONFIG_HOME': f'{link_cfg}/'}
        r = subprocess.run(
            ['/usr/bin/bash', str(SCRIPT), 'install', '--binary', str(self.fake_bin)],
            env=bad_env, capture_output=True, text=True, timeout=15,
        )
        self.assertNotEqual(r.returncode, 0)


if __name__ == '__main__':
    unittest.main()
