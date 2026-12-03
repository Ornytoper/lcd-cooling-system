#!/usr/bin/env bash
# Перезапуск USB-устройства экрана без физического отключения.
#
# Нужен, если панель зависла (например, после кадра неверного размера/формата):
# она перестаёт отвечать на HELLO и держит заводскую картинку или чёрный экран.
#
#   sudo bash tools/reset-screen.sh
set -euo pipefail

found=0
for dev in /sys/bus/usb/devices/*/; do
    [[ -r "$dev/idVendor" ]] || continue
    vid="$(cat "$dev/idVendor")"
    pid="$(cat "$dev/idProduct")"
    if [[ ( "$vid" == "1a86" && "$pid" == "ca21" ) || ( "$vid" == "1d6b" && "$pid" == "0121" ) ]]; then
        found=1
        echo "сброс $dev ($vid:$pid)"
        if [[ -w "$dev/authorized" ]]; then
            echo 0 > "$dev/authorized"
            sleep 1
            echo 1 > "$dev/authorized"
        else
            echo "  нет доступа к authorized — запустите через sudo" >&2
            exit 1
        fi
    fi
done

if [[ $found -eq 0 ]]; then
    echo "устройство экрана не найдено" >&2
    exit 1
fi

sleep 2
echo "готово, порты:"
ls -l /dev/ttyACM* 2>/dev/null || echo "  (пока нет — подождите пару секунд)"
