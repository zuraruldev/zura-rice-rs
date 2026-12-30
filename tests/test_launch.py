import unittest
from unittest.mock import Mock, patch

from launch import wait_owned_group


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
