#!/usr/bin/env bash
# Добавляет ярлык «Экран СЖО — оформление» в меню приложений GNOME.
#
#   bash tools/install-desktop.sh          # для текущего пользователя
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ "$here" == *"/.local/share/Trash/"* ]]; then
    echo "проект запущен из Корзины: $here" >&2
    echo "запустите скрипт из рабочей папки проекта (лучше абсолютным путём)" >&2
    exit 1
fi

echo "проект: $here"
target_dir="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$target_dir"
sed "s|@DIR@|$here|g" "$here/tools/turzx-lcd-gui.desktop" > "$target_dir/turzx-lcd-gui.desktop"
chmod 644 "$target_dir/turzx-lcd-gui.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$target_dir" || true
echo "ярлык установлен: $target_dir/turzx-lcd-gui.desktop"
echo "программу можно найти в меню как «Экран СЖО — оформление»"
