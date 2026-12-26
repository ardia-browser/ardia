import os, socket, struct, subprocess, sys, tempfile, time
CODES = {'ctrl': 29, 'shift': 42, 'Delete': 111, 'Left': 105, 'End': 107, 'w': 17, 't': 20, 'a': 30, 'l': 38, 'BackSpace': 14}; MASK = {'shift': 1, 'ctrl': 4}
s = socket.socket(socket.AF_UNIX); s.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ['WAYLAND_DISPLAY']))
def send(obj, op, body=b'', fds=()):
    data = struct.pack('=II', obj, (8 + len(body)) << 16 | op) + body
    socket.send_fds(s, [data], list(fds)) if fds else s.sendall(data)
def text(t):
    raw = t.encode() + b'\0'; return struct.pack('=I', len(raw)) + raw + b'\0' * (-len(raw) % 4)
found, buf, done = {}, b'', False
send(1, 1, struct.pack('=I', 2)); send(1, 0, struct.pack('=I', 3))
while not done:
    buf += s.recv(65536)
    while len(buf) >= 8:
        obj, word = struct.unpack('=II', buf[:8]); size = word >> 16
        if len(buf) < size: break
        body, buf = buf[8:size], buf[size:]
        if obj == 2 and word & 0xffff == 0:
            name, length = struct.unpack('=II', body[:8]); found[body[8:8 + length - 1].decode()] = name
        if obj == 3: done = True
for new, kind in ((4, 'wl_seat'), (5, 'zwp_virtual_keyboard_manager_v1')): send(2, 0, struct.pack('=I', found[kind]) + text(kind) + struct.pack('=II', 1, new))
send(5, 0, struct.pack('=II', 4, 6))
keymap = subprocess.run(['xkbcli', 'compile-keymap', '--layout', 'us'], capture_output=True, check=True).stdout + b'\0'
f = tempfile.TemporaryFile(); f.write(keymap); f.flush(); send(6, 0, struct.pack('=II', 1, len(keymap)), [f.fileno()])
now = lambda: int(time.monotonic() * 1000) & 0xffffffff
def key(name, down): send(6, 1, struct.pack('=III', now(), CODES[name], down))
def mods(mask): send(6, 2, struct.pack('=IIII', mask, 0, 0, 0))
time.sleep(.15); mod, name, seconds = sys.argv[1], sys.argv[2], float(sys.argv[3])
times, gap = (int(sys.argv[4]), float(sys.argv[5])) if len(sys.argv) > 4 else (1, .04)
if mod == 'late':
    key('Left', 1); time.sleep(.05); key('ctrl', 1); key('shift', 1); mods(5); time.sleep(.04); key('w', 1); time.sleep(.25); key('Left', 0); time.sleep(seconds); key('w', 0); time.sleep(.02)
    key('shift', 0); key('ctrl', 0); mods(0); time.sleep(.2); sys.exit()
held = mod.split('+') if mod else []
for m in held: key(m, 1)
mods(sum(MASK[m] for m in held)); time.sleep(.06)
for _ in range(times):
    key(name, 1); seconds and time.sleep(seconds); key(name, 0); gap and time.sleep(gap)
[key(m, 0) for m in held]; mods(0); time.sleep(.25)
send(1, 0, struct.pack('=I', 7)); s.settimeout(2)
try: s.recv(4096)
except TimeoutError: print('vk: no answer')
