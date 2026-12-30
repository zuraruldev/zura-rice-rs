import unittest
import os
from unittest.mock import patch
from measure import record, sample, summary


class Budget(unittest.TestCase):
    def test_strict_boundaries(self):
        self.assertFalse(summary([81920], 0, 60)['pass'])
        self.assertFalse(summary([75000], .60, 60)['pass'])
        self.assertTrue(summary([1000, 75000, 999999], .59, 60)['pass'])

    def test_missing_samples(self):
        with self.assertRaises(ValueError):
            summary([], 0, 60)

    def test_refuses_invalid_cpu_and_durations(self):
        for args in [([1], -1, 1), ([1], 0, 0), ([0], 0, 1)]:
            with self.assertRaises(ValueError):
                summary(*args)
        with self.assertRaises(ValueError):
            record(os.getpid(), 0, .1)

    def test_samples_current_process(self):
        pss, cpu = sample(os.getpid())
        self.assertGreater(pss, 0)
        self.assertGreaterEqual(cpu, 0)

    @patch('measure.time.sleep')
    @patch('measure.time.monotonic', side_effect=[0, 0, 1, 1])
    @patch('measure.sample', side_effect=[(4096, 2.0), (6144, 2.01)])
    def test_records_median_and_peak(self, *_):
        result = record(123, 1, .5)
        self.assertEqual(result['pss_mib'], 5)
        self.assertEqual(result['sampled_max_mib'], 6)
        self.assertAlmostEqual(result['cpu_percent'], 1)


class MixedSoak(unittest.TestCase):
    def test_uses_one_hundred_cycles_and_reports_each_window(self):
        from measure import mixed_soak
        events = []
        def sample_idle():
            events.append('idle')
            return {'pss_mib': 45, 'sampled_max_mib': 52, 'cpu_percent': 0.1}
        rows = list(mixed_soak(events.append, sample_idle))
        self.assertEqual([row['cycles'] for row in rows], [0, 25, 50, 75, 100])
        self.assertEqual(events, ['idle'] + (list(range(25)) + ['idle']) * 4)
        self.assertTrue(all(row['pass'] for row in rows))

    def test_samples_peak_and_cpu_strictly(self):
        from measure import mixed_soak
        windows = iter([(40, 0.1), (150, 0.1), (40, 1), (149, 0.9), (90, 0)])
        def sample_idle():
            peak, cpu = next(windows)
            return {'pss_mib': 40, 'sampled_max_mib': peak, 'cpu_percent': cpu}
        rows = list(mixed_soak(lambda _: None, sample_idle))
        self.assertEqual([r['pass'] for r in rows], [True, False, False, True, True])


if __name__ == '__main__':
    unittest.main()
