#!/usr/bin/env python3
import http.server
import sys
import time

TOTAL = 20 * 1024 * 1024
AT_ONCE = 6 * 1024 * 1024
PAGE = b"""<!doctype html><meta name=viewport content="width=device-width"><title>Holiday photos</title>
<body style="font:20px system-ui;padding:32px"><h1>Holiday photos</h1><p><a href="/holiday-photos.zip">Get the photos</a></p>"""


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/holiday-photos.zip":
            self.send_response(200 if self.path == "/" else 404)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(PAGE)))
            self.end_headers()
            self.wfile.write(PAGE)
            return
        self.send_response(200)
        self.send_header("Content-Type", "application/zip")
        self.send_header("Content-Disposition", 'attachment; filename="holiday-photos.zip"')
        self.send_header("Content-Length", str(TOTAL))
        self.end_headers()
        try:
            self.wfile.write(bytes(AT_ONCE))
            for _ in range(60):
                self.wfile.flush()
                time.sleep(10)
                self.wfile.write(b"\0")
        except OSError:
            pass


http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1]) if len(sys.argv) > 1 else 8899), Handler).serve_forever()
