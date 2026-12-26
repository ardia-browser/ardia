import os, socket, struct, time
s = socket.socket(socket.AF_UNIX); s.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ['WAYLAND_DISPLAY']))
def send(obj, op, body=b''): s.sendall(struct.pack('=II', obj, (8 + len(body)) << 16 | op) + body)
def text(t):
    raw = t.encode() + b'\0'
    return struct.pack('=I', len(raw)) + raw + b'\0' * (-len(raw) % 4)
send(1, 1, struct.pack('=I', 2)); send(1, 0, struct.pack('=I', 3))
found, buf, done = {}, b'', False
while not done:
    buf += s.recv(65536)
    while len(buf) >= 8:
        obj, word = struct.unpack('=II', buf[:8]); size = word >> 16
        if len(buf) < size: break
        body, buf = buf[8:size], buf[size:]
        if obj == 2 and word & 0xffff == 0:
            name, length = struct.unpack('=II', body[:8]); found[body[8:8 + length - 1].decode()] = name
        if obj == 3: done = True
for new, kind in ((4, 'wl_seat'), (5, 'zwlr_virtual_pointer_manager_v1')):
    send(2, 0, struct.pack('=I', found[kind]) + text(kind) + struct.pack('=II', 1, new))
send(5, 0, struct.pack('=II', 4, 6))
print('pointer held', flush=True)
while s.recv(65536): time.sleep(.1)
