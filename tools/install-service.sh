#!/usr/bin/env bash
# Устанавливает и запускает systemd-сервис дашборда (от root, поэтому права
# на /dev/ttyACM0 не нужны) и убирает случайно запущенные вручную экземпляры.
#
#   sudo bash tools/install-service.sh
#   systemctl status turzx-lcd
#   journalctl -u turzx-lcd -f
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
bin="$here/target/release/turzx-lcd"
unit=/etc/systemd/system/turzx-lcd.service

if [[ "$here" == *"/.local/share/Trash/"* ]]; then
    echo "похоже, проект запущен из Корзины: $here" >&2
    echo "запустите скрипт из рабочей папки проекта (лучше абсолютным путём)" >&2
    exit 1
fi

if [[ ! -x "$bin" ]]; then
    echo "нет бинарника $bin — сначала: cargo build --release" >&2
    exit 1
fi

echo "проект: $here"

# A manually started daemon holds an exclusive lock on the serial port and
# would make the service restart forever.
systemctl stop turzx-lcd.service 2>/dev/null || true
pkill -x turzx-lcd 2>/dev/null || true
sleep 1

sed "s|@DIR@|$here|g" "$here/turzx-lcd.service" > /tmp/turzx-lcd.service
install -m 644 /tmp/turzx-lcd.service "$unit"
rm -f /tmp/turzx-lcd.service

systemctl daemon-reload
systemctl enable --now turzx-lcd.service
sleep 3

if systemctl is-active --quiet turzx-lcd.service; then
    echo "сервис запущен."
    systemctl --no-pager status turzx-lcd.service | head -8 || true
else
    echo "сервис не запустился, последние строки журнала:" >&2
    journalctl -u turzx-lcd.service -n 15 --no-pager || true
    exit 1
fi

echo
echo "логи: journalctl -u turzx-lcd -f"
echo "настройки: ./target/release/turzx-lcd-gui"
