#!/usr/bin/env python3
"""Serves the year recap prototypes at http://127.0.0.1:8123/, on this machine only. Docs/year-recap-prototype.md."""
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
APP = ROOT / 'Sources/Pulse'
# What the app ships is served from where the app keeps it; the prototype folder has no second copy.
SHIPPED = {'/b-posters/': APP / 'YearRecap/posters', '/shared/': APP / 'YearRecap/shared', '/robots/': APP / 'YearRecap/robots',
           '/robots/open-bot-avatar.js': APP / 'Resources/open-bot-avatar.js', '/robots/open-bot-avatars.json': APP / 'Resources/open-bot-avatars.json',
           '/marks/': APP / 'Resources', '/site/': ROOT / 'site'}
# The app sets the reader's year before the page runs; here a made-up one is.
SAMPLE = b'<script type="module" src="/sample/story.js"></script><script type="module" src="main.js">'


class Handler(SimpleHTTPRequestHandler):
    def translate_path(self, path):
        for prefix in sorted(SHIPPED, key=len, reverse=True):
            if path.startswith(prefix):
                rest = super().translate_path(path.removeprefix(prefix))
                return str(SHIPPED[prefix]) + rest.removeprefix(str(HERE)) + ('/' if path.split('?')[0].endswith('/') else '')
        return super().translate_path(path)

    def do_GET(self):
        if self.path.split('?')[0] != '/b-posters/':
            return super().do_GET()
        page = (APP / 'YearRecap/posters/index.html').read_bytes().replace(b'<script type="module" src="main.js">', SAMPLE)
        self.send_response(200)
        self.send_header('Content-Type', 'text/html; charset=utf-8')
        self.send_header('Content-Length', str(len(page)))
        self.end_headers()
        self.wfile.write(page)

    def end_headers(self):
        self.send_header('Cache-Control', 'no-store')
        super().end_headers()

    def log_message(self, *args):
        pass


print('http://127.0.0.1:8123/', flush=True)
ThreadingHTTPServer(('127.0.0.1', 8123), partial(Handler, directory=str(HERE))).serve_forever()
