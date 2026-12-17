#!/usr/bin/env python3
"""Live native-Rust preview transport. Python stdlib only; no simulation here."""
import base64
import json
import os
from pathlib import Path
import select
import struct
import subprocess
import threading
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = Path(__file__).resolve().parents[3]
HERE = Path(__file__).resolve().parent


def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data) & 0xffffffff)


def png(rgba, width, height):
    stride = width * 4
    rows = b''.join(b'\0' + rgba[i:i+stride] for i in range(0, len(rgba), stride))
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 6, 0, 0, 0))
            + chunk(b'IDAT', zlib.compress(rows, 1)) + chunk(b'IEND', b''))


class Bridge:
    def __init__(self, script=None):
        binary = ROOT / 'rust/target/release/examples/live_debug_bridge'
        command = [str(binary)]
        if script:
            p = Path(script)
            if p.is_file():
                script = str(p.resolve())
            command.extend(['--script', str(script)])
        self.process = subprocess.Popen(command, cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.lock = threading.Lock()
        self.buffer = bytearray()

    def read_until(self, size=None, deadline=None):
        while (len(self.buffer) < size if size is not None else b'\n' not in self.buffer):
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([self.process.stdout], [], [], remaining)[0]:
                raise TimeoutError('Rust simulator did not respond within 20 seconds')
            data = os.read(self.process.stdout.fileno(), 262144)
            if not data:
                raise RuntimeError('Rust simulator stopped; check server logs')
            self.buffer.extend(data)
        count = size if size is not None else self.buffer.index(b'\n') + 1
        result = bytes(self.buffer[:count])
        del self.buffer[:count]
        return result

    def step(self, values):
        if len(values) != 8:
            raise ValueError('Expected eight numeric controls')
        numbers = [int(v) for v in values[:7]] + [float(values[7])]
        if not (-1 <= numbers[7] <= 1):
            raise ValueError('Invalid throttle')
        command = ' '.join(map(str, numbers)) + '\n'
        with self.lock:
            self.process.stdin.write(command.encode('ascii'))
            self.process.stdin.flush()
            deadline = time.monotonic() + 20
            meta = json.loads(self.read_until(deadline=deadline))
            size = meta.pop('image_bytes')
            if not (0 < size <= 4*1920*1080 and 0 <= meta['samples'] <= 44100):
                raise ValueError('Invalid frame size from Rust')
            rgba = self.read_until(size, deadline)
            pcm = self.read_until(meta['samples'] * 2, deadline)
        meta['image'] = base64.b64encode(png(rgba, meta['width'], meta['height'])).decode()
        meta['pcm'] = base64.b64encode(pcm).decode()
        return meta


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path not in ('/', '/index.html'):
            self.send_error(404)
            return
        self.send_data((HERE / 'index.html').read_bytes(), 'text/html; charset=utf-8')

    def send_data(self, data, kind):
        self.send_response(200)
        self.send_header('Content-Type', kind)
        self.send_header('Content-Length', str(len(data)))
        self.send_header('Cache-Control', 'no-store')
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        if self.path != '/step':
            self.send_error(404)
            return
        try:
            length = int(self.headers.get('Content-Length', '0'))
            if not 0 < length <= 4096:
                raise ValueError('Invalid request length')
            values = json.loads(self.rfile.read(length))
            data = json.dumps(BRIDGE.step(values), allow_nan=False).encode()
            self.send_data(data, 'application/json')
        except (BrokenPipeError, ConnectionResetError):
            pass
        except Exception as error:
            self.send_error(500, str(error))

    def log_message(self, fmt, *args):
        if args and str(args[1] if len(args) > 1 else '') != '200':
            super().log_message(fmt, *args)


if __name__ == '__main__':
    import argparse
    parser = argparse.ArgumentParser(description='Live native-Rust preview server.')
    parser.add_argument('--script', default=None, help='Path to .mr engine script (default: assets/main.mr)')
    args = parser.parse_args()
    BRIDGE = Bridge(script=args.script)
    try:
        print('Live Rust simulator ready on 0.0.0.0:8080', flush=True)
        ThreadingHTTPServer(('0.0.0.0', 8080), Handler).serve_forever()
    finally:
        BRIDGE.process.terminate()
        BRIDGE.process.wait(timeout=5)
