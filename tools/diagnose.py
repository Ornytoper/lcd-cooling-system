#!/usr/bin/env python3
"""Диагностика панели: перебирает варианты формата кадра.

Запускать с правами на порт:
    sudo python3 tools/diagnose.py [/dev/ttyACM0]

Скрипт по очереди показывает однотонные экраны разными форматами и печатает,
что ответила панель. Смотрите на экран СЖО и запоминайте, на каком шаге
появился цвет.
"""
import sys
import time

import serial
from PIL import Image

W, H = 480, 480

HELLO = bytes((0x01, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0xC5, 0xD3))
OPTIONS = bytes((0x7D, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x05))
SET_BRIGHTNESS = bytes((0x7B, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00))
TURN_ON = bytes((0x83, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x00))
STOP_VIDEO = bytes((0x79, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01))
STOP_MEDIA = bytes((0x96, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01))
PRE_UPDATE_BITMAP = bytes((0x86, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01))
DISPLAY_BITMAP = bytes((0xC8, 0xEF, 0x69, 0x00))
QUERY_STATUS = bytes((0xCF, 0xEF, 0x69, 0x00, 0x00, 0x00, 0x01))


def frame(cmd=b"", payload=b"", filler=b"\x00"):
    msg = bytearray(cmd) + bytearray(payload)
    if len(msg) % 250:
        msg += filler * (250 - len(msg) % 250)
    return bytes(msg)


def chunked(data, n=249):
    return b"\x00".join(data[i:i + n] for i in range(0, len(data), n))


def to_bgr(img):
    out = bytearray()
    for r, g, b in img.getdata():
        out += bytes((b, g, r))
    return bytes(out)


def to_bgra(img):
    out = bytearray()
    for r, g, b in img.getdata():
        out += bytes((b, g, r, 255))
    return bytes(out)


def send_full(ser, img, bpp, blocks):
    data = to_bgr(img) if bpp == 3 else to_bgra(img)
    ser.write(frame(PRE_UPDATE_BITMAP))
    ser.write(frame(b"\x2c", b"", b"\x2c"))
    ser.write(frame(DISPLAY_BITMAP + blocks.to_bytes(2, "big"), blocks.to_bytes(2, "big")))
    # отправляем данные кусками, чтобы не забивать буфер
    packed = chunked(data)
    for i in range(0, len(packed), 65536):
        ser.write(packed[i:i + 65536])
        ser.flush()
    ser.write(frame(QUERY_STATUS))
    ser.flush()


def drain(ser, wait=0.6):
    ser.timeout = wait
    data = ser.read(2048)
    ser.timeout = 0.3
    return data


def solid(w, h, color):
    return Image.new("RGB", (w, h), color)


def main():
    port = sys.argv[1] if len(sys.argv) > 1 else "/dev/ttyACM0"
    try:
        ser = serial.Serial(port, 115200, timeout=0.5, rtscts=True)
    except Exception as exc:  # noqa: BLE001
        print(f"не удалось открыть {port}: {exc}")
        print("запустите через sudo или добавьте пользователя в группу dialout")
        return 1

    ser.reset_input_buffer()
    ser.write(frame(HELLO))
    ser.flush()
    reply = ser.read(23)
    print(f"порт {port}, панель ответила: {reply!r}")
    if not reply.startswith(b"chs_"):
        print("нет HELLO-ответа — дальше пробовать бессмысленно")
        return 1

    ser.write(frame(SET_BRIGHTNESS, b"\xff"))
    ser.write(frame(OPTIONS, bytes((0x00, 0x00, 0x00, 0x00))))
    ser.write(frame(STOP_VIDEO))
    ser.write(frame(STOP_MEDIA))
    ser.flush()
    time.sleep(0.5)
    print("включил экран, яркость 100%\n")

    cases = [
        ("1/4  480x480, 3 байта (BGR)   -> КРАСНЫЙ", solid(W, H, (255, 0, 0)), 3, 0x0E10),
        ("2/4  480x480, 4 байта (BGRA)  -> ЗЕЛЁНЫЙ", solid(W, H, (0, 255, 0)), 4, 0x0E10),
        ("3/4  480x800, 3 байта (BGR)   -> СИНИЙ", solid(W, 800, (0, 0, 255)), 3, 0x1770),
        ("4/4  480x800, 4 байта (BGRA)  -> ЖЁЛТЫЙ", solid(W, 800, (255, 255, 0)), 4, 0x1770),
    ]

    results = []
    for title, img, bpp, blocks in cases:
        print(f"[{title}]  отправляю {img.width * img.height * bpp // 1024} КБ...", flush=True)
        t0 = time.time()
        send_full(ser, img, bpp, blocks)
        status = drain(ser)
        took = time.time() - t0
        results.append((title, len(status)))
        print(f"      отправлено за {took:.1f} с, ответ панели: {len(status)} байт {status[:16].hex()}")
        time.sleep(3.0)

    print("\n--- ИТОГ ---")
    for title, n in results:
        print(f"  {title}: ответ {n} байт")
    print("\nНапишите, на каком шаге экран загорелся и каким цветом "
          "(или что не загорелся ни на одном).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
