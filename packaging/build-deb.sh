#!/usr/bin/env bash
# Собирает .deb в dist/ (не требует root).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)"
arch="$(dpkg --print-architecture)"
out="$root/dist"
stage="$out/deb-root"

echo "== сборка бинарников =="
CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" cargo build --release

rm -rf "$stage"
mkdir -p "$stage/DEBIAN" \
         "$stage/usr/bin" \
         "$stage/usr/lib/systemd/system" \
         "$stage/usr/share/applications" \
         "$stage/usr/share/icons/hicolor/256x256/apps" \
         "$stage/usr/share/doc/lcd-cooling-system" \
         "$stage/etc/lcd-cooling-system"

install -m 755 target/release/turzx-lcd     "$stage/usr/bin/turzx-lcd"
install -m 755 target/release/turzx-lcd-gui "$stage/usr/bin/turzx-lcd-gui"
install -m 644 packaging/systemd/turzx-lcd.service "$stage/usr/lib/systemd/system/turzx-lcd.service"
install -m 644 packaging/desktop/lcd-cooling-system.desktop "$stage/usr/share/applications/lcd-cooling-system.desktop"
install -m 644 packaging/icon.png "$stage/usr/share/icons/hicolor/256x256/apps/lcd-cooling-system.png"
install -m 644 packaging/config.toml "$stage/etc/lcd-cooling-system/config.toml"
install -m 644 README.md "$stage/usr/share/doc/lcd-cooling-system/README.md"
[ -f LICENSE ] && install -m 644 LICENSE "$stage/usr/share/doc/lcd-cooling-system/copyright"

for f in postinst prerm postrm; do
    install -m 755 "packaging/debian/$f" "$stage/DEBIAN/$f"
done

# Конфиг — conffile: при обновлении dpkg не затирает настройки пользователя.
printf '/etc/lcd-cooling-system/config.toml\n' > "$stage/DEBIAN/conffiles"
chmod 644 "$stage/DEBIAN/conffiles"

find "$stage" -type d -exec chmod 755 {} +

size="$(du -sk "$stage/usr" | cut -f1)"
sed -e "s/@VERSION@/$version/" -e "s/@ARCH@/$arch/" -e "s/@SIZE@/$size/" \
    packaging/debian/control.in > "$stage/DEBIAN/control"

mkdir -p "$out"
deb="$out/lcd-cooling-system_${version}_${arch}.deb"
dpkg-deb --root-owner-group --build "$stage" "$deb" >/dev/null
rm -rf "$stage"

echo "готово: $deb"
dpkg-deb -I "$deb" | sed -n '1,12p'
