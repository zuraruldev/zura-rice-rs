import os
from pathlib import Path
import stat
import subprocess
import tempfile
import tomllib
import unittest
from unittest.mock import Mock, patch

from launch import private_env, run, wait_owned_group


@patch.dict(os.environ, {
    'WAYLAND_DISPLAY': 'wayland-0', 'XDG_RUNTIME_DIR': '/host',
    'DBUS_SESSION_BUS_ADDRESS': 'unix:path=/host/bus', 'SWAYSOCK': '/host/sway',
}, clear=True)
class SettingsEnvironment(unittest.TestCase):
    def test_both_modes_use_private_wallpapers_stubs_and_capture_probes(self):
        for mode in ('settings', 'settings-bench', 'mixed-soak', 'hyprland', 'hyprland-login'):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as tmp:
                runtime = Path(tmp)
                env = private_env(Path(__file__).resolve().parents[1], runtime, mode)
                self.assertNotIn('SWAYSOCK', env)
                self.assertNotIn('WAYLAND_DISPLAY', env)
                self.assertEqual(env['PATH'].split(':')[0], str(runtime / 'bin'))
                self.assertTrue((runtime / 'bin/wpctl').is_file())
                self.assertTrue((runtime / 'bin/loginctl').is_file())
                self.assertTrue((runtime / 'bin/systemctl').is_file())
                cfg = runtime / 'config/zura-rice-rs/config.toml'
                config = tomllib.loads(cfg.read_text())
                self.assertEqual(config['snip_command'][-1], 'snip')
                self.assertEqual(config['color_picker_command'][-1], 'picker')
                walls = runtime / 'home/Pictures/Wallpapers'
                for folder in (walls.parent, walls, cfg.parent, runtime / 'bin'):
                    self.assertEqual(stat.S_IMODE(folder.stat().st_mode), 0o700)
                self.assertEqual(sorted(p.name for p in walls.iterdir()), ['Blue.png', 'Slate.png'])
                pixel = subprocess.check_output([
                    'magick', str(walls / 'Blue.png'), '-crop', '1x1+0+0', '-depth', '8', 'rgb:-',
                ], env=env)
                self.assertEqual(pixel, bytes.fromhex('184574'))
                self.assertFalse((walls / 'Slate.png').read_bytes().startswith(b'\x89PNG'))

    def test_shortcut_only_targets_nested_display_with_fixed_arguments(self):
        with tempfile.TemporaryDirectory() as tmp:
            runtime = Path(tmp)
            env = private_env(Path(__file__).resolve().parents[1], runtime, 'settings')
            binary = runtime / 'fake shell'
            binary.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\nenv\n')
            binary.chmod(0o700)
            inherited = ('SWAYSOCK', 'I3SOCK', 'DISPLAY', 'WAYLAND_SOCKET', 'HYPRLAND_INSTANCE_SIGNATURE')
            nested = env | dict.fromkeys(inherited, 'private-ipc') | {
                'WAYLAND_DISPLAY': 'wayland-0', 'ZURA_BINARY': str(binary),
            }
            helper = runtime / 'bin/zura-test-settings'
            lines = subprocess.check_output([helper], env=nested, text=True).splitlines()
            self.assertEqual(lines[:2], ['ctl', 'settings'])
            self.assertIn(f'WAYLAND_DISPLAY={runtime}/wayland-0', lines)
            self.assertFalse(set(inherited) & {line.partition('=')[0] for line in lines})
            invalid = nested | {'WAYLAND_DISPLAY': '/host/wayland-0'}
            self.assertNotEqual(subprocess.run([helper], env=invalid).returncode, 0)


    @patch('launch.private_env', return_value={})
    @patch('launch.wait_owned_group', return_value=0)
    @patch('launch.subprocess.Popen')
    def test_run_routes_hyprland_mode_to_hyprland_trial(self, popen, _wait, _env):
        with tempfile.TemporaryDirectory() as host_rt:
            with patch.dict(os.environ, {'XDG_RUNTIME_DIR': host_rt}):
                self.assertEqual(run('hyprland'), 0)
                self.assertEqual(popen.call_args[0][0], ['/usr/bin/python3', 'tests/hyprland_trial.py'])
                self.assertEqual(run('hyprland-login'), 0)
                self.assertEqual(
                    popen.call_args[0][0],
                    ['/usr/bin/python3', 'tests/hyprland_trial.py', '--login'],
                )
                self.assertEqual(run('settings'), 0)
                self.assertEqual(popen.call_args[0][0], ['/usr/bin/bash', 'tests/nested.sh', '--private', 'settings'])


class Cleanup(unittest.TestCase):
    @patch('launch.os.killpg')
    @patch('launch.os.waitid')
    def test_normal_exit_reaps_without_signalling_recycled_pid(self, waitid, killpg):
        child = Mock(pid=6789)
        child.wait.return_value = 0
        self.assertEqual(wait_owned_group(child), 0)
        waitid.assert_called_once()
        killpg.assert_not_called()
        child.wait.assert_called_once()

    @patch('launch.signal.signal', Mock())
    @patch('launch.os.killpg')
    @patch('launch.os.waitid', side_effect=[KeyboardInterrupt(), True])
    def test_interrupt_stops_group_before_reaping(self, waitid, killpg):
        child = Mock(pid=6789)
        calls = Mock()
        calls.attach_mock(killpg, 'stop')
        calls.attach_mock(child.wait, 'reap')
        with self.assertRaises(KeyboardInterrupt):
            wait_owned_group(child)
        self.assertEqual(calls.mock_calls[0][0], 'stop')
        self.assertEqual(calls.mock_calls[-1][0], 'reap')


if __name__ == '__main__':
    unittest.main()
