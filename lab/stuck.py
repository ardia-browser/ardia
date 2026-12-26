import pathlib
source = pathlib.Path(__file__).with_name("keys.py").read_text().split('\ncontrol("new_tab", url=SITE + "/")')[0]
old = '"--no-onboarding", "--load-extension='
assert source.count(old) == 1
source = source.replace(old, '"--no-onboarding", r"--log-file=\\\\.\\pipe\\stuck-" + str(os.getpid()), "--load-extension=')
exec(compile(source, "keys.py", "exec"))
import ctypes, statistics
from ctypes import wintypes
k = ctypes.WinDLL("kernel32", use_last_error=True)
k.CreateNamedPipeW.restype = wintypes.HANDLE
k.CreateNamedPipeW.argtypes = [wintypes.LPCWSTR] + [wintypes.DWORD] * 6 + [wintypes.LPVOID]
k.ConnectNamedPipe.argtypes = [wintypes.HANDLE, wintypes.LPVOID]
k.ReadFile.argtypes = [wintypes.HANDLE, wintypes.LPVOID, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD), wintypes.LPVOID]
k.DisconnectNamedPipe.argtypes = [wintypes.HANDLE]
said = lambda **facts: print("RESULT", json.dumps({"side": SIDE, **facts}), flush=True)
for n in range(8):
    control("new_tab", url=f"{SITE}/?n={n}")
time.sleep(4)
rows = control("tabs.list")
tabs = [t["id"] for t in (rows if isinstance(rows, list) else rows["tabs"])]


def switch(count):
    took, failed = [], []
    for i in range(count):
        began = time.perf_counter()
        try:
            control("activate_tab", tab=tabs[i % len(tabs)])
        except (RuntimeError, OSError) as problem:
            failed.append(str(problem)[:90])
        took.append(round((time.perf_counter() - began) * 1000, 1))
    return took, failed


try:
    took, failed = switch(20)
    said(log="missing file", answered=len(took) - len(failed), of=len(took), median_ms=statistics.median(took), longest_ms=max(took), failed=failed[:2])
    pipe = k.CreateNamedPipeW("\\\\.\\pipe\\stuck-" + str(os.getpid()), 1, 0, 1, 0, 0, 0, None)
    assert pipe != wintypes.HANDLE(-1).value, ctypes.get_last_error()
    heard = threading.Event()
    threading.Thread(target=lambda: (k.ConnectNamedPipe(pipe, None), heard.set()), daemon=True).start()
    began = time.perf_counter()
    took, failed = switch(4)
    said(log="a disk that never answers", ardia_is_writing=heard.is_set(), answered=len(took) - len(failed), of=len(took), each_ms=took, seconds=round(time.perf_counter() - began, 1), failed=failed[:2])
    lines = b""
    until = time.monotonic() + 6
    while time.monotonic() < until and lines.count(b"\n") < 12:
        buffer, got = ctypes.create_string_buffer(4096), wintypes.DWORD()
        if k.ReadFile(pipe, buffer, 4096, ctypes.byref(got), None) and got.value:
            lines += buffer.raw[:got.value]
        else:
            k.DisconnectNamedPipe(pipe)
            again = threading.Thread(target=lambda: k.ConnectNamedPipe(pipe, None), daemon=True)
            again.start()
            again.join(1.5)
            if again.is_alive():
                break
    said(log="read again", lines=lines.decode(errors="replace").splitlines()[:12])
    k.CloseHandle(wintypes.HANDLE(pipe))
    time.sleep(1)
    took, failed = switch(8)
    said(log="missing file again", answered=len(took) - len(failed), of=len(took), median_ms=statistics.median(took), failed=failed[:2])
finally:
    subprocess.run(["taskkill", "/F", "/T", "/PID", str(child.pid)], capture_output=True)
    os._exit(0)
