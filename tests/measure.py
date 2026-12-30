"""Measure the isolated shell, not its parent compositor or synthetic clients."""
import json
import os
from pathlib import Path
import statistics
import time


def summary(pss_kib, cpu_seconds, elapsed):
    if cpu_seconds < 0 or not pss_kib or elapsed <= 0 or min(pss_kib) <= 0:
        raise ValueError('missing resource samples')
    pss = statistics.median(pss_kib) / 1024
    cpu = 100 * cpu_seconds / elapsed
    return {'pss_mib': pss, 'cpu_percent': cpu, 'n': len(pss_kib),
            'duration': elapsed, 'pass': pss < 80 and cpu < 1}


def sample(pid):
    proc = Path('/proc') / str(pid)
    stat = (proc / 'stat').read_text().rsplit(')', 1)[1].split()
    cpu = (sum(map(int, stat[11:15]))) / os.sysconf('SC_CLK_TCK')
    lines = (proc / 'smaps_rollup').read_text().splitlines()
    pss = next(int(row.split()[1]) for row in lines if row.startswith('Pss:'))
    for child in (proc / 'task').glob('*/children'):
        try:
            children = child.read_text().split()
        except FileNotFoundError:
            continue
        for number in children:
            try:
                extra, used = sample(int(number))
            except (FileNotFoundError, ProcessLookupError):
                continue
            pss += extra
            cpu += used
    return pss, cpu


def record(pid, duration, interval):
    if duration <= 0 or interval <= 0:
        raise ValueError('positive sampling duration and interval required')
    start = time.monotonic()
    pss, initial = sample(pid)
    samples = [pss]
    while time.monotonic() - start < duration:
        time.sleep(interval)
        current, cpu = sample(pid)
        samples.append(current)
    return summary(samples, cpu - initial, time.monotonic() - start) | {'sampled_max_mib': max(samples) / 1024}


def benchmark(cycle):
    pid = int(os.environ['ZURA_PID'])
    output = Path(os.environ['ZURA_OUT']) / 'benchmark.jsonl'
    start = time.monotonic()
    def report(name, metrics):
        line = json.dumps({'phase': name, **metrics})
        print(line, flush=True)
        with output.open('a', encoding='utf-8') as stream:
            print(line, file=stream)
    report('warmup', record(pid, 5, .25))
    first = record(pid, 60, 1)
    report('idle', first)
    for _ in range(100):
        cycle()
    report('after-100', record(pid, 5, .5))
    remaining = 1800 - (time.monotonic() - start)
    if remaining > 0:
        report('soak', record(pid, remaining, 5))
    final = record(pid, 60, 1)
    report('final', final)
    if not (first['pass'] and final['pass']):
        raise RuntimeError('Resource budget exceeded')


def mixed_soak(cycle, sample_idle, *, batches=4):
    for batch in range(batches + 1):
        if batch:
            for index in range(25):
                cycle(index)
        metrics = sample_idle()
        passed = metrics['sampled_max_mib'] < 150 and metrics['cpu_percent'] < 1
        yield {**metrics, 'cycles': batch * 25, 'pass': passed}
