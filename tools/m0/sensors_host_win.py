#!/usr/bin/env python3
"""Cuttlefish sensors host responder over Windows named pipes.

The M0 tool ``tools/m0/sensors_host.py`` uses a pair of FIFOs per channel. On
Windows, crosvm creates one duplex named-pipe *server* per ``type=namedpipe``
serial port, so this responder connects as a client to one pipe per channel and
reads and writes the same handle.

It answers ``list-sensors`` with a zero mask, which is enough for system_server
to stop retrying ``android.hardware.sensors.ISensors/default``. It is the
Windows counterpart of the M0 responder, used by the direct-boot spike.

Usage: sensors_host_win.py [CONTROL_PIPE] [DATA_PIPE]
"""

from __future__ import annotations

import struct
import sys
import threading
import time

HEADER = 8
REPLY_COMMAND = 2
MAX_PAYLOAD = 64 * 1024


def log(message: str) -> None:
    print(message, file=sys.stderr, flush=True)


def open_pipe(path: str, timeout: float = 120.0):
    deadline = time.time() + timeout
    while True:
        try:
            return open(path, "rb+", buffering=0)
        except OSError:
            if time.time() > deadline:
                raise
            time.sleep(0.2)


def read_exact(handle, count: int):
    buffer = bytearray()
    while len(buffer) < count:
        chunk = handle.read(count - len(buffer))
        if not chunk:
            return None
        buffer.extend(chunk)
    return bytes(buffer)


def read_frame(handle):
    header = read_exact(handle, HEADER)
    if header is None:
        return None
    word0, size = struct.unpack("<II", header)
    if size > MAX_PAYLOAD:
        log(f"frame payload {size} exceeds {MAX_PAYLOAD}; closing")
        return None
    payload = b"" if size == 0 else read_exact(handle, size)
    if payload is None:
        return None
    return word0 & 0x7FFFFFFF, bool(word0 >> 31), payload


def write_frame(handle, command: int, is_response: bool, payload: bytes) -> None:
    word0 = (command & 0x7FFFFFFF) | ((1 if is_response else 0) << 31)
    handle.write(struct.pack("<II", word0, len(payload)) + payload)


def main() -> int:
    control_path = sys.argv[1] if len(sys.argv) > 1 else r"\\.\pipe\serapis-sensors-control"
    data_path = sys.argv[2] if len(sys.argv) > 2 else r"\\.\pipe\serapis-sensors-data"

    control = open_pipe(control_path)
    data = open_pipe(data_path)
    log("sensors pipes connected")

    def drain() -> None:
        while read_frame(data) is not None:
            pass

    threading.Thread(target=drain, daemon=True).start()

    while True:
        frame = read_frame(control)
        if frame is None:
            log("control channel closed")
            return 0
        command, is_response, payload = frame
        log(f"control frame command={command} response={is_response} payload={payload!r}")
        if payload.rstrip(b"\0\n") == b"list-sensors":
            write_frame(control, REPLY_COMMAND, True, b"0\n")
            log("answered list-sensors with mask 0")


if __name__ == "__main__":
    sys.exit(main())
