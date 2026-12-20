"""Loopback-only preview server for shared-memory WebAssembly builds."""
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer


class Preview(SimpleHTTPRequestHandler):
    def end_headers(self):
        self.send_header("Cross-Origin-Opener-Policy", "same-origin")
        self.send_header("Cross-Origin-Embedder-Policy", "require-corp")
        self.send_header("Cache-Control", "no-store")
        super().end_headers()


with ThreadingHTTPServer(("127.0.0.1", 8080), Preview) as server:
    server.serve_forever()
