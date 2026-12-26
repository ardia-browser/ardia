#!/usr/bin/python3
import struct, sys
i, o = sys.stdin.buffer, sys.stdout.buffer
while (h := i.read(4)):
    b = i.read(struct.unpack('I', h)[0]); o.write(struct.pack('I', len(b)) + b); o.flush()
