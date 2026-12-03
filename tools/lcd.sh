#!/usr/bin/env bash
# Wrapper: runs turzx-lcd, automatically re-executing through sudo when the
# serial port is not writable by the current user.
#
#   ./tools/lcd.sh --test
#   ./tools/lcd.sh --preview preview.png
#   ./tools/lcd.sh            # dashboard loop (Ctrl+C to stop)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="$here/target/release/turzx-lcd"

if [[ ! -x "$bin" ]]; then
    echo "нет бинарника $bin — сначала: cargo build --release" >&2
    exit 1
fi

port="${LCD_PORT:-/dev/ttyACM0}"
if [[ -w "$port" ]]; then
    exec "$bin" "$@"
fi

echo "порт $port недоступен без прав — запускаю через sudo" >&2
exec sudo "$bin" "$@"
