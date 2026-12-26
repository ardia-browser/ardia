import os, socket, struct, time
CODES = {c: n for n, c in zip(range(16, 26), 'qwertyuiop')} | {c: n for n, c in zip(range(30, 39), 'asdfghjkl')} | {c: n for n, c in zip(range(44, 51), 'zxcvbnm')} | {str((n + 1) % 10): n + 2 for n in range(10)}
CODES |= {'.': 52, '/': 53, '-': 12, ';': 39, ' ': 57, 'ctrl': 29, 'shift': 42, 'Delete': 111, 'Left': 105, 'Down': 108, 'Home': 102, 'End': 107, 'Escape': 1, 'BackSpace': 14, 'Insert': 110, 'KP_Insert': 82}
class Fake:
    def __init__(self):
        s = self.s = socket.socket(socket.AF_UNIX); s.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], os.environ['WAYLAND_DISPLAY']))
        self.send(1, 1, struct.pack('=I', 2)); self.send(1, 0, struct.pack('=I', 3)); found, buf, done = {}, b'', False
        while not done:
            buf += s.recv(65536)
            while len(buf) >= 8:
                obj, word = struct.unpack('=II', buf[:8]); size = word >> 16
                if len(buf) < size: break
                body, buf = buf[8:size], buf[size:]
                if obj == 2 and word & 0xffff == 0: name, length = struct.unpack('=II', body[:8]); found[body[8:8 + length - 1].decode()] = name
                if obj == 3: done = True
        kind = 'org_kde_kwin_fake_input'; self.send(2, 0, struct.pack('=I', found[kind]) + self.text(kind) + struct.pack('=II', 4, 4)); self.send(4, 0, self.text('test') + self.text('test'))
    def send(self, obj, op, body=b''): self.s.sendall(struct.pack('=II', obj, (8 + len(body)) << 16 | op) + body)
    def text(self, t): raw = t.encode() + b'\0'; return struct.pack('=I', len(raw)) + raw + b'\0' * (-len(raw) % 4)
    def key(self, name, down): self.send(4, 10, struct.pack('=II', CODES[name], down))
    def chord(self, chord, held=.03):
        *mods, name = chord.split('+')
        for m in mods: self.key(m, 1); time.sleep(.02)
        self.key(name, 1); time.sleep(held); self.key(name, 0); time.sleep(.02)
        for m in reversed(mods): self.key(m, 0); time.sleep(.02)
    def type(self, s):
        for c in s: self.chord('shift+;' if c == ':' else c, .015)
    def click(self, x, y):
        self.send(4, 9, struct.pack('=ii', x * 256, y * 256)); time.sleep(.1); self.send(4, 2, struct.pack('=II', 272, 1)); time.sleep(.05); self.send(4, 2, struct.pack('=II', 272, 0))
