#!/bin/sh
# Build txtPromto from this folder and install it for this user.
# To install without building, or to remove it, use packaging/install.sh.
set -eu
cd "$(dirname "$0")/.."
cargo build --release
packaging/linux.sh
box="$(mktemp -d)"
trap 'rm -rf "$box"' EXIT
tar -xzf dist/txtPromto-linux-x86_64.tar.gz -C "$box"
"$box/txtpromto/install.sh"
