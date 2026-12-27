#!/bin/sh
# Build txtPromto and add it to the apps list and the desktop. No root needed.
# Remove it again with: scripts/install-linux.sh --uninstall
set -eu
cd "$(dirname "$0")/.."

data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$data/txtpromto-app"
entry="$data/applications/txtpromto.desktop"
icons="$data/icons/hicolor"
desktop="$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")"

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$app/txtpromto" "$app/libpdfium.so" "$entry" "$desktop/txtpromto.desktop" \
        "$icons/256x256/apps/txtpromto.png" "$icons/512x512/apps/txtpromto.png"
    rmdir "$app" 2>/dev/null || true
    echo "Removed txtPromto. Your notes are still in $data/txtpromto"
    exit 0
fi

cargo build --release
mkdir -p "$app" "$data/applications" "$icons/256x256/apps" "$icons/512x512/apps"
# Install beside, then rename, so an open copy keeps running.
install -m755 target/release/txtpromto "$app/txtpromto.new"
mv "$app/txtpromto.new" "$app/txtpromto"
install -m644 "vendor/pdfium/linux-$(uname -m)/libpdfium.so" "$app/libpdfium.so.new"
mv "$app/libpdfium.so.new" "$app/libpdfium.so"
install -m644 assets/icon/icon-256.png "$icons/256x256/apps/txtpromto.png"
install -m644 assets/icon/icon-512.png "$icons/512x512/apps/txtpromto.png"

cat > "$entry" <<END
[Desktop Entry]
Type=Application
Name=txtPromto
GenericName=Document Reader
Comment=Read books and documents with an assistant beside the page
Exec="$app/txtpromto" %f
Icon=$icons/256x256/apps/txtpromto.png
Terminal=false
Categories=Office;Viewer;
Keywords=txtprompto;prompto;promto;pdf;epub;ebook;book;reader;ai;claude;
MimeType=application/pdf;application/epub+zip;text/markdown;text/plain;
StartupWMClass=txtpromto
END

if [ -d "$desktop" ]; then
    install -m755 "$entry" "$desktop/txtpromto.desktop"
    # GNOME asks before running desktop icons unless they are marked trusted.
    gio set "$desktop/txtpromto.desktop" metadata::trusted true 2>/dev/null || true
fi
update-desktop-database "$data/applications" 2>/dev/null || true
gtk-update-icon-cache -q "$icons" 2>/dev/null || true
echo "Installed. Look for txtPromto in your apps, or on the desktop."
