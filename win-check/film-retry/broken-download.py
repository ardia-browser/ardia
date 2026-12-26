#!/usr/bin/env python3
import http.server
import threading
import time

PAGE = b"""<!doctype html><meta name=viewport content="width=device-width"><title>Holiday photos</title>
<body style="font:20px system-ui;padding:32px"><h1>Holiday photos</h1><p><a href="/holiday-photos.zip">Get the photos</a></p>
<form method=post action="/export"><button style="font:20px system-ui;padding:12px 18px">Export my data</button></form>"""
WHOLE = 3 * 1024 * 1024
to_break = [1]


class Handler(http.server.BaseHTTPRequestHandler):
    def page(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)

    def file(self, name, kind, broken):
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Disposition", f'attachment; filename="{name}"')
        self.send_header("Content-Length", str(WHOLE))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(bytes(WHOLE // 2 if broken else WHOLE))
        self.wfile.flush()
        threading.Event().wait(1)
        self.close_connection = True

    def do_GET(self):
        print("GET", self.path, flush=True)
        if self.path == "/holiday-photos.zip":
            broken = to_break[0] > 0
            to_break[0] -= 1
            self.file("holiday-photos.zip", "application/zip", broken)
        elif self.path == "/again":
            to_break[0] = 2
            self.page()
        elif self.path == "/":
            self.page()
        else:
            self.send_error(404)

    def do_POST(self):
        print("POST", self.path, flush=True)
        self.rfile.read(int(self.headers.get("Content-Length") or 0))
        self.file("my-data.csv", "text/csv", True)


http.server.ThreadingHTTPServer.allow_reuse_address = True
http.server.ThreadingHTTPServer(("127.0.0.1", 8899), Handler).serve_forever()
