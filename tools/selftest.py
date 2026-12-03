#!/usr/bin/env python3
"""End-to-end self test without hardware.

Creates a pseudo-terminal, impersonates the LCD on the other end, runs the
dashboard against it, decodes every frame that comes over the wire and checks
that what the panel would show is exactly what the program rendered.

    python3 tools/selftest.py
"""
import os
import pty
import select
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

import numpy as np
from PIL import Image

W = H = 480
ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/turzx-lcd"


def pad250(n: int) -> int:
    rem = n % 250
    return n + (250 - rem if rem else 0)


def chunked_len(n: int) -> int:
    return n + ((n + 248) // 249 - 1)


class Panel:
    def __init__(self, master_fd: int):
        self.master = master_fd
        self.buf = bytearray()
        self.frame = None          # numpy (H, W, 3) RGB, native orientation
        self.frames = []           # finished frames
        self.pending = None        # expected payload length
        self.pixels = 0
        self.errors = []
        self.full_frames = 0
        self.rects = 0

    def reply_hello(self):
        msg = b"chs_2inch_ryv.87" + b" " * 7
        os.write(self.master, msg[:23])

    def decode(self, data: bytes, raw_len: int) -> bytes:
        out = bytearray()
        pos = 0
        while len(out) < raw_len and pos < len(data):
            take = min(249, raw_len - len(out))
            out += data[pos:pos + take]
            pos += take
            if pos < len(data):
                pos += 1  # 0x00 separator
        return bytes(out[:raw_len])

    def on_full(self, payload: bytes):
        raw = self.decode(payload, self.pixels * 3)
        if len(raw) != self.pixels * 3:
            self.errors.append(f"full frame short: {len(raw)}")
            return
        arr = np.frombuffer(raw, dtype=np.uint8).reshape(H, W, 3)
        self.frame = arr[:, :, ::-1].copy()  # BGR -> RGB
        self.full_frames += 1

    def on_rect(self, size: int, payload: bytes):
        raw_len = size - 2
        raw = self.decode(payload, raw_len)
        if self.frame is None:
            self.errors.append("rect before full frame")
            return
        pos = 0
        while pos + 5 <= len(raw):
            off = int.from_bytes(raw[pos:pos + 3], "big")
            w = int.from_bytes(raw[pos + 3:pos + 5], "big")
            pos += 5
            row = raw[pos:pos + w * 3]
            pos += w * 3
            y, x = divmod(off, H)
            if x + w > W or y >= H:
                self.errors.append(f"rect out of bounds: {x},{y} w={w}")
                return
            arr = np.frombuffer(row, dtype=np.uint8).reshape(1, w, 3)
            self.frame[y:y + 1, x:x + w] = arr[:, :, ::-1]
        self.rects += 1

    def feed(self, data: bytes):
        self.buf += data
        while True:
            if self.pending is not None:
                if len(self.buf) < self.pending:
                    return
                payload = bytes(self.buf[:self.pending])
                del self.buf[:self.pending]
                kind, size = self.pending_kind, self.pending_size
                self.pending = None
                if kind == "full":
                    self.on_full(payload)
                else:
                    self.on_rect(size, payload)
                continue

            if len(self.buf) < 250:
                return
            msg = bytes(self.buf[:250])
            del self.buf[:250]
            b0 = msg[0]
            if b0 == 0x01 and msg[1] == 0xEF:
                self.reply_hello()
            elif b0 == 0x2C:
                pass
            elif b0 == 0xC8:
                blocks = int.from_bytes(msg[4:6], "big")
                self.pixels = blocks * 64
                self.pending_kind = "full"
                self.pending_size = self.pixels
                self.pending = pad250(chunked_len(self.pixels * 3))
            elif b0 == 0xCC:
                size = int.from_bytes(msg[4:7], "big")
                self.pending_kind = "rect"
                self.pending_size = size
                self.pending = pad250(chunked_len(size - 2) + 2)
            elif b0 == 0xCF:
                if self.frame is not None:
                    self.frames.append(self.frame.copy())


def main() -> int:
    if not BIN.exists():
        print(f"нет бинарника {BIN}", file=sys.stderr)
        return 1

    master, slave = pty.openpty()
    slave_path = os.ttyname(slave)
    panel = Panel(master)
    stop = threading.Event()

    def reader():
        while not stop.is_set():
            r, _, _ = select.select([master], [], [], 0.1)
            if not r:
                continue
            try:
                data = os.read(master, 65536)
            except OSError:
                break
            if not data:
                break
            panel.feed(data)

    thread = threading.Thread(target=reader, daemon=True)
    thread.start()

    workdir = Path(tempfile.mkdtemp(prefix="turzx-selftest-"))
    rec = workdir / "frames"
    cfg = workdir / "config.toml"
    cfg.write_text(
        "[display]\nbrightness = 55\nrotation = 90\n\n"
        "[update]\ninterval_ms = 300\nfull_frame_every = 1000\n\n"
        "[stats]\ngpu = false\n"
    )

    proc = subprocess.Popen(
        [str(BIN), "--port", slave_path, "--config", str(cfg), "--record", str(rec),
         "--frames", "8"],
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    )
    try:
        out = proc.communicate(timeout=90)[0]
    except subprocess.TimeoutExpired:
        proc.kill()
        out = proc.communicate()[0]
    time.sleep(0.3)
    stop.set()
    thread.join(timeout=2)
    os.close(slave)
    os.close(master)

    print(out.strip())
    print(f"кадров принято: {len(panel.frames)} (полных: {panel.full_frames}, обновлений: {panel.rects})")
    if panel.errors:
        print("ОШИБКИ:", *panel.errors[:5], sep="\n  ")
        return 1

    recorded = sorted(rec.glob("frame_*.png"))
    print(f"кадров записано: {len(recorded)}")
    ok = True
    n = min(len(recorded), len(panel.frames))
    if n == 0:
        print("НЕ СРАВНИВАЛОСЬ: нет кадров")
        return 1
    for i in range(n):
        logical = Image.open(recorded[i]).convert("RGB")
        expected = np.asarray(logical.rotate(90, expand=True))
        got = panel.frames[i]
        if expected.shape != got.shape or not np.array_equal(expected, got):
            diff = int(np.abs(expected.astype(int) - got.astype(int)).max()) if expected.shape == got.shape else -1
            print(f"  кадр {i}: РАСХОЖДЕНИЕ (max diff {diff})")
            ok = False
        else:
            print(f"  кадр {i}: совпадает")
    print("ИТОГ:", "OK" if ok else "FAIL")
    print(f"временные файлы: {workdir}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
