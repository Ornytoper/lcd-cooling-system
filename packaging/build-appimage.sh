#!/usr/bin/env bash
# Собирает AppImage в dist/ (FUSE не обязателен: APPIMAGE_EXTRACT_AND_RUN).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
out="$root/dist"
appdir="$out/AppDir"
tool="$root/target/appimagetool-x86_64.AppImage"

echo "== сборка бинарников =="
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" cargo build --release

rm -rf "$appdir"
mkdir -p "$appdir/usr/bin" \
         "$appdir/usr/share/applications" \
         "$appdir/usr/share/icons/hicolor/256x256/apps" \
         "$appdir/usr/share/lcd-cooling-system"

install -m 755 target/release/turzx-lcd     "$appdir/usr/bin/turzx-lcd"
install -m 755 target/release/turzx-lcd-gui "$appdir/usr/bin/turzx-lcd-gui"
install -m 755 packaging/appimage/AppRun    "$appdir/AppRun"
install -m 644 packaging/desktop/lcd-cooling-system.desktop "$appdir/lcd-cooling-system.desktop"
install -m 644 packaging/desktop/lcd-cooling-system.desktop "$appdir/usr/share/applications/lcd-cooling-system.desktop"
install -m 644 packaging/icon.png "$appdir/lcd-cooling-system.png"
install -m 644 packaging/icon.png "$appdir/usr/share/icons/hicolor/256x256/apps/lcd-cooling-system.png"
install -m 644 packaging/config.toml "$appdir/usr/share/lcd-cooling-system/config.toml"

if [ ! -x "$tool" ]; then
    echo "== скачиваю appimagetool =="
    curl -L --fail --max-time 180 -o "$tool" \
        https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage
    chmod +x "$tool"
fi

echo "== упаковка =="
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream \
    "$appdir" "$out/lcd-cooling-system-${version}-x86_64.AppImage"

echo "готово: $out/lcd-cooling-system-${version}-x86_64.AppImage"
ls -lh "$out/lcd-cooling-system-${version}-x86_64.AppImage"
