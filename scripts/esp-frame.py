#!/usr/bin/env python3
"""Read one JPEG from the XIAO ESP32-S3 capture firmware over USB serial.

usage: esp-frame.py PORT OUT.jpg [timeout-seconds]

The firmware sends `SQFRAME <len> <w> <h> <sensor-pid-hex>\\n` then <len> bytes
of JPEG. Stdlib only. Opening the port may reset the board; the wait covers boot.
"""
import os
import sys
import termios
import time

MAGIC = b"SQFRAME "


def main() -> int:
    if len(sys.argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    port, out = sys.argv[1], sys.argv[2]
    deadline = time.monotonic() + (float(sys.argv[3]) if len(sys.argv) > 3 else 40.0)
    fd = os.open(port, os.O_RDWR | os.O_NOCTTY)
    attrs = termios.tcgetattr(fd)
    attrs[0] = attrs[1] = attrs[3] = 0  # raw: no echo, no CR/LF mangling
    attrs[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
    attrs[6][termios.VMIN], attrs[6][termios.VTIME] = 0, 1
    termios.tcsetattr(fd, termios.TCSANOW, attrs)
    buf = b""
    try:
        while time.monotonic() < deadline:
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
                length = int(length)
            except ValueError:
                buf = buf[i + 1:]  # garbled header: resync on the next one
                continue
            body = buf[nl + 1:nl + 1 + length]
            while len(body) < length and time.monotonic() < deadline:
                body += os.read(fd, 65536)[: length - len(body)]
            if len(body) == length and body[:2] == b"\xff\xd8" and body[-2:] == b"\xff\xd9":
                with open(out, "wb") as f:
                    f.write(body)
                print(f"{out}: {length} bytes, {int(w)}x{int(h)}, sensor pid 0x{pid.decode()}")
                return 0
            buf = buf[nl + 1:]  # truncated or corrupt frame: wait for the next
    finally:
        os.close(fd)
    print("no complete frame before timeout (is the capture firmware flashed? make esp-flash)", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
