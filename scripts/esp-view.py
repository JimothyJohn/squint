#!/usr/bin/env python3
"""Serve what the XIAO ESP32-S3 capture firmware sees, read over USB serial.

usage: esp-view.py PORT [http-port]

Keeps the serial port open, keeps the newest JPEG the board sends, and serves
it on the LAN: `/` (a page that reloads the picture; click it for native
pixels), `/frame.jpg` (the newest frame) and `/status` (JSON).

The page shows each frame's size in kB as a focus meter. The board compresses
every frame at the same JPEG quality, so a sharper picture of the same scene
is a bigger file: turn the lens, or move the camera, toward the larger number.
It compares frames of one scene only; a busier scene is bigger too. For aiming and focusing the camera from another
machine when the board has no Wi-Fi credentials. Stdlib only. No auth: a dev
tool for the local network. Ctrl-C stops it.
"""
import json
import os
import socket
import sys
import termios
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MAGIC = b"SQFRAME "
PAGE = b"""<!doctype html><meta charset=utf-8><title>squint: ESP32 camera</title>
<body style="margin:0;background:#111;color:#ccc;font:14px sans-serif">
<p style="margin:8px"><b id=k style="font-size:28px;color:#fff">-</b> kB, best <span id=b>-</span>
 <a href="#" id=r style="color:#8cf">reset</a> &nbsp; bigger = sharper (same scene). Click the picture for native pixels.</p>
<p style="margin:8px" id=s>waiting for a frame</p>
<div id=w style="overflow:auto"><img id=i style="max-width:100%;display:block;cursor:zoom-in"></div>
<script>
let best = 0;
const img = document.getElementById('i');
img.onclick = () => {
  const fit = img.style.maxWidth !== 'none';
  img.style.maxWidth = fit ? 'none' : '100%';
  img.style.cursor = fit ? 'zoom-out' : 'zoom-in';
};
document.getElementById('r').onclick = (e) => { e.preventDefault(); best = 0; };
async function tick() {
  try {
    const st = await (await fetch('/status', {cache: 'no-store'})).json();
    if (st.frames) {
      img.src = '/frame.jpg?' + st.frames;
      const kb = st.bytes / 1024;
      best = Math.max(best, kb);
      document.getElementById('k').textContent = kb.toFixed(0);
      document.getElementById('b').textContent = best.toFixed(0);
      document.getElementById('s').textContent =
        st.width + 'x' + st.height + ', sensor 0x' + st.sensor + ', frame ' + st.frames +
        ', ' + st.age_s.toFixed(1) + ' s old' + (st.age_s > 5 ? ' (stale: is the board sending?)' : '');
    }
  } catch (e) { document.getElementById('s').textContent = 'viewer not answering'; }
  setTimeout(tick, 1000);
}
tick();
</script></body>"""


class Latest:
    def __init__(self):
        self.lock = threading.Lock()
        self.jpeg = b""
        self.meta = {"frames": 0, "width": 0, "height": 0, "sensor": "", "bytes": 0, "at": 0.0}

    def put(self, jpeg, width, height, sensor):
        with self.lock:
            self.jpeg = jpeg
            self.meta = {"frames": self.meta["frames"] + 1, "width": width, "height": height,
                         "sensor": sensor, "bytes": len(jpeg), "at": time.monotonic()}

    def get(self):
        with self.lock:
            return self.jpeg, dict(self.meta)


def open_port(port):
    fd = os.open(port, os.O_RDWR | os.O_NOCTTY)
    attrs = termios.tcgetattr(fd)
    attrs[0] = attrs[1] = attrs[3] = 0  # raw: no echo, no CR/LF mangling
    attrs[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
    attrs[6][termios.VMIN], attrs[6][termios.VTIME] = 0, 1
    termios.tcsetattr(fd, termios.TCSANOW, attrs)
    return fd


def read_frames(port, latest):
    """Frames from the board for as long as the process lives; reopens the port if it drops."""
    while True:
        try:
            fd = open_port(port)
        except OSError as err:
            print(f"{port}: {err.strerror}; retrying", file=sys.stderr)
            time.sleep(2)
            continue
        buf = b""
        try:
            while True:
                buf += os.read(fd, 65536)
                i = buf.find(MAGIC)
                if i < 0:
                    buf = buf[-len(MAGIC):]
                    continue
                nl = buf.find(b"\n", i)
                if nl < 0:
                    continue
                try:
                    length, w, h, pid = buf[i + len(MAGIC):nl].split()
                    length, w, h = int(length), int(w), int(h)
                    if not 0 < length < 8_000_000:
                        raise ValueError
                except ValueError:
                    buf = buf[i + 1:]  # garbled header: resync on the next one
                    continue
                if len(buf) < nl + 1 + length:
                    continue  # the rest of the frame has not arrived yet
                body = buf[nl + 1:nl + 1 + length]
                buf = buf[nl + 1 + length:]
                if body[:2] == b"\xff\xd8" and body[-2:] == b"\xff\xd9":
                    latest.put(body, w, h, pid.decode("ascii", "replace"))
        except OSError as err:
            print(f"{port}: {err.strerror}; reopening", file=sys.stderr)
        finally:
            os.close(fd)
        time.sleep(1)


def handler(latest):
    class Handler(BaseHTTPRequestHandler):
        def send(self, code, kind, body):
            self.send_response(code)
            self.send_header("Content-Type", kind)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):  # noqa: N802 (the base class's name)
            path = self.path.split("?", 1)[0]
            jpeg, meta = latest.get()
            if path == "/":
                self.send(200, "text/html", PAGE)
            elif path == "/frame.jpg":
                if jpeg:
                    self.send(200, "image/jpeg", jpeg)
                else:
                    self.send(503, "text/plain", b"no frame yet\n")
            elif path == "/status":
                age = time.monotonic() - meta.pop("at") if meta["frames"] else 0.0
                self.send(200, "application/json", json.dumps({**meta, "age_s": round(age, 2)}).encode())
            else:
                self.send(404, "text/plain", b"not found\n")

        def log_message(self, *args):
            pass

    return Handler


def lan_address():
    try:
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as s:
            s.connect(("10.255.255.255", 1))  # no packet is sent: this only picks the outgoing interface
            return s.getsockname()[0]
    except OSError:
        return "127.0.0.1"


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__, file=sys.stderr)
        return 2
    port, http_port = sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 8091
    latest = Latest()
    threading.Thread(target=read_frames, args=(port, latest), daemon=True).start()
    server = ThreadingHTTPServer(("0.0.0.0", http_port), handler(latest))
    print(f"ESP32 camera view: http://{lan_address()}:{http_port}/  (LAN only, no auth; Ctrl-C stops)", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
