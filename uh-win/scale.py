import ctypes, sys, time
from ctypes import wintypes as W
want = int(sys.argv[1]); u = ctypes.WinDLL('user32'); u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
STEPS = [100, 125, 150, 175, 200, 225, 250, 300, 350, 400, 450, 500]
class LUID(ctypes.Structure): _fields_ = [('lo', W.DWORD), ('hi', W.LONG)]
class HEAD(ctypes.Structure): _fields_ = [('type', ctypes.c_int), ('size', W.DWORD), ('adapter', LUID), ('id', W.DWORD)]
class GET(ctypes.Structure): _fields_ = [('h', HEAD), ('low', ctypes.c_int), ('now', ctypes.c_int), ('high', ctypes.c_int)]
class SET(ctypes.Structure): _fields_ = [('h', HEAD), ('to', ctypes.c_int)]
paths, modes = W.UINT(), W.UINT()
print('buffers', u.GetDisplayConfigBufferSizes(2, ctypes.byref(paths), ctypes.byref(modes)), paths.value, modes.value)
P = (ctypes.c_byte * (72 * max(1, paths.value)))(); M = (ctypes.c_byte * (64 * max(1, modes.value)))()
print('config', u.QueryDisplayConfig(2, ctypes.byref(paths), P, ctypes.byref(modes), M, None))
src = ctypes.cast(P, ctypes.POINTER(HEAD)); luid = LUID.from_buffer_copy(bytes(P)[0:8]); sid = W.DWORD.from_buffer_copy(bytes(P)[8:12]).value
g = GET(); g.h = HEAD(-3, ctypes.sizeof(GET), luid, sid); r = u.DisplayConfigGetDeviceInfo(ctypes.byref(g)); print('get', r, g.low, g.now, g.high)
if r == 0:
    s = SET(); s.h = HEAD(-4, ctypes.sizeof(SET), luid, sid); s.to = STEPS.index(want) + g.low; print('set', u.DisplayConfigSetDeviceInfo(ctypes.byref(s)), s.to)
else: print('spi', u.SystemParametersInfoW(0x9F, STEPS.index(want), None, 1))
time.sleep(2)
u.MonitorFromPoint.restype = ctypes.c_void_p; mon = u.MonitorFromPoint(W.POINT(5, 5), 2); x, y = W.UINT(), W.UINT(); ctypes.WinDLL('shcore').GetDpiForMonitor(ctypes.c_void_p(mon), 0, ctypes.byref(x), ctypes.byref(y))
print('REAL DISPLAY SCALE', round(x.value / 96 * 100), 'asked', want)
