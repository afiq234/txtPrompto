#!/bin/bash
# Install the app as a person would, let it update itself, and remove it, all
# in a home folder of its own. Needs a display, xdotool and ImageMagick.
#   packaging/test-linux.sh [folder for screenshots]
set -euo pipefail
cd "$(dirname "$0")/.."
shots="$(realpath -m "${1:-target/shots}")"
mkdir -p "$shots"

dist="$PWD/dist"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
work="$(mktemp -d)"
trap 'kill $(jobs -p) 2>/dev/null || true; rm -rf "$work"' EXIT
export HOME="$work/home"
unset XDG_DATA_HOME XDG_CACHE_HOME XDG_CONFIG_HOME WAYLAND_DISPLAY
mkdir -p "$HOME/Desktop"
app="$HOME/.local/share/txtpromto-app"

check() {
    local what="$1"
    shift
    for _ in $(seq 60); do
        if "$@" >/dev/null 2>&1; then
            echo "ok    $what"
            return
        fi
        sleep 0.5
    done
    import -window root "$shots/failed.png" || true
    echo "FAILED $what" >&2
    exit 1
}
window() { xdotool search --onlyvisible --name txtPromto; }
no() { ! "$@"; }

# Releases on this computer, laid out as GitHub does.
release() {
    mkdir -p "$work/site/latest/download" "$work/site/download/v$1"
    cp "$2"/txtPromto-* "$work/site/download/v$1/"
    packaging/latest.sh "$1" "$work/site/download/v$1"
    mv "$work/site/download/v$1/latest.json" "$work/site/latest/download/"
}
# A development build, as the workflow publishes it.
development() {
    local at="$work/site/download/development-build"
    mkdir -p "$at"
    cp "$2"/txtPromto-* "$at/"
    packaging/latest.sh "$version" "$at" "$1"
    for file in "$at"/txtPromto-*; do mv "$file" "$at/build-$1-${file##*/}"; done
}
# Which of the two the app follows. A development build follows its own kind.
follow_development() {
    mkdir -p "$HOME/.local/share/txtpromto"
    echo "{\"development_builds\": $1, \"last_version\": \"0.0.1\"}" > "$HOME/.local/share/txtpromto/settings.json"
}
follow_development false
release "$version" "$dist"
port=8764
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$work/site" 2>/dev/null &
export TXTPROMTO_RELEASES="http://127.0.0.1:$port"
sleep 1

sh < "$dist/install.sh"
check "the program is in place" test -x "$app/txtpromto"
check "it is in the apps list" grep -q "^Exec=\"$app/txtpromto\" %f" "$HOME/.local/share/applications/txtpromto.desktop"
check "it is on the desktop" test -f "$HOME/Desktop/txtpromto.desktop"
icon() { sed -n 's/^Icon=//p' "$1/txtpromto.desktop"; }
menu="$HOME/.local/share/applications"
first_icon="$(icon "$menu")"
check "its icon is there" test -f "$first_icon"
# Looked up on every try, as the entry is written after the program.
new_icon() { [ "$(icon "$menu")" != "$first_icon" ] && [ -f "$(icon "$menu")" ]; }

# The same program, called 9.0.0, with something to know it by.
mkdir -p "$work/next/dist"
tar -xzf "$dist/txtPromto-linux-x86_64.tar.gz" -C "$work/next"
echo 9.0.0 > "$work/next/txtpromto/pdfium-LICENSE"
cp "$work/next/txtpromto/icon-512.png" "$work/next/txtpromto/icon-256.png"
tar -czf "$work/next/dist/txtPromto-linux-x86_64.tar.gz" -C "$work/next" txtpromto
release 9.0.0 "$work/next/dist"
rm "$HOME/Desktop/txtpromto.desktop"
updated() { grep -qx 9.0.0 "$app/pdfium-LICENSE"; }
downloaded() { test -f "$HOME/.cache/txtpromto/updates/9.0.0-txtPromto-linux-x86_64.tar.gz"; }

"$HOME/.local/bin/txtpromto" "$PWD/tests/fixtures/tides.epub" &
check "the app opens" window
check "it downloads the new version" downloaded
no updated
sleep 3
import -window root "$shots/update-ready.png"
xdotool windowfocus --sync "$(window | head -1)"
xdotool key ctrl+q
check "closing the app installs it" updated
check "it showed what is new, once" grep -q '"notes_seen": *[1-9]' "$HOME/.local/share/txtpromto/settings.json"
check "a changed icon gets a new name" new_icon
check "the old icon is gone" no test -e "$first_icon"
check "and does not open it again" no pgrep -f "$app/txtpromto"
check "a removed desktop icon stays removed" no test -e "$HOME/Desktop/txtpromto.desktop"

# Again, but asked for, from the command palette.
echo old > "$app/pdfium-LICENSE"
"$app/txtpromto" "$PWD/tests/fixtures/tides.epub" &
old=$!
check "the new version opens" window
sleep 9
xdotool windowfocus --sync "$(window | head -1)"
xdotool key ctrl+shift+p
sleep 1
xdotool type --delay 40 "restart to update"
sleep 1
import -window root "$shots/update-asked.png"
xdotool key Return
check "asking for the update installs it" updated
check "the old one closes" no kill -0 "$old"
check "the app opens again" window
sleep 3
import -window root "$shots/update-done.png"
check "with the same book" sh -c "xdotool search --onlyvisible --name 'txtPromto' getwindowname | grep -q ' · '"
pkill -f "$app/txtpromto" || true
check "it closes" no pgrep -f "$app/txtpromto"

# A development build, with the same version and a higher number.
development 900000 "$work/next/dist"
echo old > "$app/pdfium-LICENSE"
follow_development true
"$app/txtpromto" "$PWD/tests/fixtures/tides.epub" &
check "it downloads the development build" \
    test -f "$HOME/.cache/txtpromto/updates/build-900000-txtPromto-linux-x86_64.tar.gz"
sleep 3
import -window root "$shots/development-ready.png"
xdotool windowfocus --sync "$(window | head -1)"
xdotool key ctrl+q
check "closing the app installs that too" updated
echo old > "$app/pdfium-LICENSE"
sh -s -- --development < "$dist/install.sh"
check "the installer can fetch it" updated
sh "$dist/install.sh" --uninstall
tar -xzf "$dist/txtPromto-linux-x86_64.tar.gz" -C "$work"
"$work/txtpromto/install.sh"
"$work/next/txtpromto/install.sh" --update
check "a desktop icon that was kept follows a change" test -f "$(icon "$HOME/Desktop")"
export TXTPROMTO_RELEASES=http://127.0.0.1:1
pkill -f "$app/txtpromto" || true

sh "$dist/install.sh" --uninstall
check "uninstalling leaves no program behind" no test -e "$app"
check "nor an icon" no ls "$HOME"/.local/share/icons/hicolor/256x256/apps/txtpromto*
check "nor an entry" no test -e "$HOME/.local/share/applications/txtpromto.desktop"

# The package, where there is a way to install it without a question.
if command -v apt-get >/dev/null && sudo -n true 2>/dev/null; then
    sudo -n apt-get install -y "$dist/txtPromto-linux-amd64.deb"
    /usr/bin/txtpromto &
    check "the package opens" window
    pkill -f /usr/lib/txtpromto/txtpromto || pkill txtpromto || true
    sudo -n apt-get remove -y txtpromto
    check "and can be removed" no test -e /usr/lib/txtpromto
fi
