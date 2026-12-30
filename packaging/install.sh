#!/bin/sh
# Install txtPromto for this user, in the apps list and on the desktop. No root needed.
#
#   curl -fsSL https://github.com/afiq234/txtPrompto/releases/latest/download/install.sh | sh
#
# With "| sh -s -- --development" it installs the newest development build, and
# with "| sh -s -- --uninstall" it removes it again. The app runs the copy of
# this script inside a release with --update to replace itself.
set -eu

releases="${TXTPROMTO_RELEASES:-https://github.com/afiq234/txtPrompto/releases}"
archive=txtPromto-linux-x86_64.tar.gz
data="${XDG_DATA_HOME:-$HOME/.local/share}"
app="$data/txtpromto-app"
bin="$HOME/.local/bin"
entry="$data/applications/txtpromto.desktop"
icons="$data/icons/hicolor"

fail() {
    echo "txtPromto: $*" >&2
    exit 1
}

get() {
    if command -v curl >/dev/null; then
        curl -fL --proto-redir =https --retry 3 "$3" "$1" -o "$2"
    elif command -v wget >/dev/null; then
        wget -q "$1" -O "$2"
    else
        fail "curl or wget is needed to download it."
    fi
}

refresh() {
    update-desktop-database "$data/applications" 2>/dev/null || true
    gtk-update-icon-cache -q "$icons" 2>/dev/null || true
}

uninstall() {
    rm -f "$entry" "$desktop/txtpromto.desktop" "$bin/txtpromto" \
        "$icons"/256x256/apps/txtpromto*.png "$icons"/512x512/apps/txtpromto*.png
    rm -rf "$app" "${XDG_CACHE_HOME:-$HOME/.cache}/txtpromto/updates"
    refresh
    echo "Removed txtPromto. Your settings and notes are still in $data/txtpromto"
}

# Put a file beside its place and rename it, so an open copy keeps running.
put() {
    install -m "$1" "$2" "$3.new"
    mv -f "$3.new" "$3"
}

install_from() {
    mkdir -p "$app" "$bin" "$data/applications" "$icons/256x256/apps" "$icons/512x512/apps"
    put 644 "$1/libpdfium.so" "$app/libpdfium.so"
    put 644 "$1/pdfium-LICENSE" "$app/pdfium-LICENSE"
    put 755 "$1/txtpromto" "$app/txtpromto"
    # Desktops remember a picture by its name, so a changed icon needs a new one.
    icon="txtpromto-$(cksum < "$1/icon-256.png" | cut -d ' ' -f 1).png"
    put 644 "$1/icon-256.png" "$icons/256x256/apps/$icon"
    put 644 "$1/icon-512.png" "$icons/512x512/apps/$icon"
    sed "s|^Exec=.*|Exec=\"$app/txtpromto\" %f|; s|^Icon=.*|Icon=$icons/256x256/apps/$icon|" \
        "$1/txtpromto.desktop" > "$entry.new"
    mv -f "$entry.new" "$entry"
    # Someone's own program of that name is not ours to replace.
    if [ -L "$bin/txtpromto" ] || [ ! -e "$bin/txtpromto" ]; then
        ln -sf "$app/txtpromto" "$bin/txtpromto"
    fi
    # An update does not put back a desktop icon that was removed.
    if [ -e "$desktop/txtpromto.desktop" ] || { [ "$mode" != --update ] && [ -d "$desktop" ]; }; then
        install -m 755 "$entry" "$desktop/txtpromto.desktop"
        # GNOME asks before running desktop icons unless they are marked trusted.
        gio set "$desktop/txtpromto.desktop" metadata::trusted true 2>/dev/null || true
    fi
    # Nothing points to the icons of earlier versions any more.
    for old in "$icons"/256x256/apps/txtpromto*.png "$icons"/512x512/apps/txtpromto*.png; do
        [ "${old##*/}" = "$icon" ] || rm -f "$old"
    done
    refresh
}

# Everything is in functions, so half a download of this script does nothing.
main() {
    mode="${1:-}"
    desktop="$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")"
    # Without a desktop folder, xdg-user-dir names the home folder.
    [ "$desktop" != "$HOME" ] || desktop="$HOME/Desktop"

    case "$mode" in
        --uninstall) uninstall; return ;;
        "" | --update | --development) ;;
        *) fail "unknown option $mode. Use --uninstall to remove it, --development for the newest build, or no option to install." ;;
    esac
    [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] ||
        fail "there is no download for $(uname -s) on $(uname -m). See the README to build it."

    here="$(dirname "$0")"
    if [ -f "$0" ] && [ -f "$here/libpdfium.so" ]; then
        install_from "$here"
    else
        tmp="$(mktemp -d)"
        trap 'rm -rf "$tmp"' EXIT
        echo "Downloading txtPromto"
        list="$releases/latest/download"
        [ "$mode" != --development ] || list="$releases/download/development-build"
        get "$list/latest.json" "$tmp/latest.json" -sS
        version="$(sed -n 's/^ *"version": "\([0-9.]*\)".*/\1/p' "$tmp/latest.json")"
        sum="$(sed -n "s/^ *\"$archive\": .*\"sha256\": \"\([0-9a-f]*\)\".*/\1/p" "$tmp/latest.json")"
        [ -n "$version" ] && [ -n "$sum" ] || fail "the list of releases could not be read."
        from="$releases/download/v$version/$archive"
        if [ "$mode" = --development ]; then
            build="$(sed -n 's/^ *"build": \([0-9]*\).*/\1/p' "$tmp/latest.json")"
            from="$list/build-$build-$archive"
        fi
        get "$from" "$tmp/$archive" -#
        echo "$sum  $tmp/$archive" | sha256sum -c - >/dev/null || fail "the download was damaged. Please try again."
        tar -xzf "$tmp/$archive" -C "$tmp"
        install_from "$tmp/txtpromto"
    fi

    missing="$(ldd "$app/txtpromto" 2>/dev/null | sed -n 's/^[[:space:]]*\(.*\) => not found.*/\1/p')"
    [ -z "$missing" ] || echo "Before it can start, install these with your package manager:" $missing
    echo "Installed. Look for txtPromto in your apps, or run: $bin/txtpromto"
}

main "$@"
