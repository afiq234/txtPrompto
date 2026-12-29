#!/bin/sh
# Write latest.json for the files in a folder: what installers and running
# copies read to find the newest version. One line for each file, as install.sh
# reads it with sed.
#   packaging/latest.sh 0.2.0 dist
# With a third argument, the number of a development build.
set -eu
cd "$2"
{
    printf '{\n  "version": "%s",\n' "$1"
    [ -z "${3:-}" ] || printf '  "build": %s,\n' "$3"
    printf '  "files": {'
    comma=
    for file in txtPromto-*; do
        sum="$(sha256sum "$file" | cut -d' ' -f1)"
        printf '%s\n    "%s": { "size": %s, "sha256": "%s" }' "$comma" "$file" "$(wc -c < "$file" | tr -d ' ')" "$sum"
        comma=,
    done
    printf '\n  }\n}\n'
} > latest.json.new
mv latest.json.new latest.json
