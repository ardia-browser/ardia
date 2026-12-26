#!/usr/bin/env python3
import http.server
NOTES = b"microG setup notes\n\n1. Install the app\n2. Sign in\n3. Done\n"
PAGE = b"""<!doctype html><meta name=viewport content="width=device-width"><title>Files</title><body style="font:22px system-ui;padding:36px"><h1>Files</h1><p><a href="/f">Get the notes</a>"""
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        ok = self.path in ("/", "/f")
        body = PAGE if self.path == "/" else NOTES if ok else b""
        self.send_response(200 if ok else 404)
        self.send_header("Content-Type", "text/html" if self.path == "/" else "text/plain"); self.send_header("Content-Length", str(len(body)))
        if self.path == "/f": self.send_header("Content-Disposition", 'attachment; filename="microg-notes.txt"')
        self.end_headers(); self.wfile.write(body)
http.server.ThreadingHTTPServer(("127.0.0.1", 8899), H).serve_forever()
