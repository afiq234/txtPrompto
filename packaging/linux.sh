#!/bin/sh
# Pack a finished Linux build into dist/: an archive with its installer, and a
# .deb package. Run "cargo build --release" first.
set -eu
cd "$(dirname "$0")/.."

program="${1:-target/release/txtpromto}"
version="${VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p dist

# The archive, for install.sh and for updates.
box="$work/txtpromto"
mkdir "$box"
install -m 755 "$program" "$box/txtpromto"
install -m 755 packaging/install.sh "$box/install.sh"
install -m 644 vendor/pdfium/linux-x86_64/libpdfium.so packaging/txtpromto.desktop \
    assets/icon/icon-256.png assets/icon/icon-512.png "$box/"
install -m 644 vendor/pdfium/LICENSE "$box/pdfium-LICENSE"
tar -C "$work" --owner=0 --group=0 -czf dist/txtPromto-linux-x86_64.tar.gz txtpromto
cp packaging/install.sh dist/install.sh

# The package, for Debian and Ubuntu.
root="$work/deb"
lib="$root/usr/lib/txtpromto"
install -d -m 755 "$root/DEBIAN" "$lib" "$root/usr/bin"
install -m 755 "$box/txtpromto" "$lib/"
install -m 644 "$box/libpdfium.so" "$lib/"
ln -s ../lib/txtpromto/txtpromto "$root/usr/bin/txtpromto"
install -Dm 644 packaging/txtpromto.desktop "$root/usr/share/applications/txtpromto.desktop"
install -Dm 644 "$box/pdfium-LICENSE" "$root/usr/share/doc/txtpromto/pdfium-LICENSE"
for size in 256 512; do
    install -Dm 644 "assets/icon/icon-$size.png" "$root/usr/share/icons/hicolor/${size}x$size/apps/txtpromto.png"
done
# Fontconfig, Wayland and Vulkan are loaded when the app starts, so no tool finds them.
cat > "$root/DEBIAN/control" <<END
Package: txtpromto
Version: $version
Architecture: amd64
Maintainer: txtPromto contributors <afiq234@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.35), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, libwayland-client0, libvulkan1, fonts-dejavu-core
Recommends: mesa-vulkan-drivers, xdg-desktop-portal, pkexec | policykit-1
Section: text
Priority: optional
Homepage: https://github.com/afiq234/txtPrompto
Description: Reader for books and documents with an AI assistant beside the page
 Open a PDF, an EPUB or a photo of a page, select what you do not understand,
 and ask about it.
END
dpkg-deb --root-owner-group --build "$root" dist/txtPromto-linux-amd64.deb >/dev/null
ls -l dist
