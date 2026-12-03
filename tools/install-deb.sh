#!/usr/bin/env bash
# Устанавливает собранный .deb на этот компьютер, переносит текущие настройки
# и включает сервис. Требует sudo.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# Скрипт годится и для запуска через pkexec (уже root), и для обычного sudo.
SUDO=""
if [ "$(id -u)" -ne 0 ]; then
    SUDO="sudo"
fi
deb="$(ls -1 "$root"/dist/*.deb 2>/dev/null | sort -V | tail -1 || true)"

if [ -z "$deb" ]; then
    echo "нет .deb в $root/dist — сначала: bash packaging/build-deb.sh" >&2
    exit 1
fi

echo "пакет: $deb"
$SUDO apt-get install -y -o Dpkg::Options::=--force-confold "$deb"

# Настройки пользователя не перетираем: копируем только при первой установке.
if [ ! -f /etc/lcd-cooling-system/config.toml ] && [ -f "$root/config.toml" ]; then
    echo "переношу настройки в /etc/lcd-cooling-system/config.toml"
    $SUDO install -m 664 -o root -g users "$root/config.toml" /etc/lcd-cooling-system/config.toml
else
    echo "сохраняю существующие настройки /etc/lcd-cooling-system/config.toml"
fi

# От прошлой ручной установки мог остаться висячий symlink в multi-user.target.wants
$SUDO rm -f /etc/systemd/system/multi-user.target.wants/turzx-lcd.service
$SUDO systemctl daemon-reload
$SUDO systemctl enable turzx-lcd.service
# restart (не enable --now): после установки пакета может ещё работать процесс
# из прежней ручной установки, и его нужно заменить пакетным бинарником
$SUDO systemctl restart turzx-lcd.service
sleep 2
systemctl --no-pager --lines=5 status turzx-lcd.service || true
echo
echo "готово. Окно настроек: turzx-lcd-gui"
