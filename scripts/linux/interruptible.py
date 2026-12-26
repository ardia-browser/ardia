import concurrent.futures
import contextlib
import os
import signal
import subprocess
import sys
import threading
import time

CHECK_SECONDS = 0.2
STOP_SECONDS = 10
JOBS = "interruptible-job"


def at_once(work, items, workers):
    executor = concurrent.futures.ThreadPoolExecutor(max_workers=workers, thread_name_prefix=JOBS)
    interrupted = True
    try:
        futures = [executor.submit(work, item) for item in items]
        while waiting := [future for future in futures if not future.done()]:
            concurrent.futures.wait(waiting, timeout=CHECK_SECONDS, return_when="FIRST_EXCEPTION")
            if any(future.done() and not future.cancelled() and future.exception() for future in futures):
                for future in waiting:
                    future.cancel()
        interrupted = False
    finally:
        executor.shutdown(wait=not interrupted, cancel_futures=True)
    return [future.result(timeout=0) for future in futures]


def processes():
    try:
        listed = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,stat=,lstart="], stdout=subprocess.PIPE, text=True, timeout=2).stdout
    except OSError:
        return {}
    rows = (line.split(None, 3) for line in listed.splitlines())
    return {int(pid): (int(parent), started) for pid, parent, state, started in rows if not state.startswith("Z")}


def stop_all(jobs=False):
    signal.signal(signal.SIGINT, signal.SIG_IGN)
    known = set()
    end = time.monotonic() + STOP_SECONDS
    while time.monotonic() < end:
        busy = jobs and any(thread.name.startswith(JOBS) for thread in threading.enumerate())
        with contextlib.suppress(subprocess.TimeoutExpired):
            listed = processes()
            tree = [os.getpid()]
            for parent in tree:
                tree += [pid for pid, (above, _) in listed.items() if above == parent]
            known.update((pid, listed[pid][1]) for pid in tree[1:])
            for pid, started in known:
                if pid in listed and listed[pid][1] == started:
                    with contextlib.suppress(ProcessLookupError, PermissionError):
                        os.kill(pid, signal.SIGTERM if time.monotonic() < end - STOP_SECONDS / 2 else signal.SIGKILL)
                        busy = True
            if not busy:
                return
        time.sleep(CHECK_SECONDS)


def run(main):
    try:
        return main()
    except KeyboardInterrupt:
        stop_all()
        sys.stdout.flush()
        signal.signal(signal.SIGINT, signal.SIG_DFL)
        signal.raise_signal(signal.SIGINT)
        os._exit(130)
