#!/bin/sh
# Build the Windows installer on Linux, into dist/txtPromto-Setup-x64.exe.
# Needs: rustup target add x86_64-pc-windows-gnu, zig, cargo-zigbuild and nsis.
# Releases are built on Windows instead, by .github/workflows/build.yml.
# On Windows itself, "cargo build --release" is enough.
set -eu
cd "$(dirname "$0")/.."
# Keep this computer's folder names out of the program.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
TXTPROMTO_LINK_ICON=1 cargo zigbuild --release --target x86_64-pc-windows-gnu
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
mkdir -p dist
makensis -V2 -DVERSION="$version" -DEXE="$PWD/target/x86_64-pc-windows-gnu/release/txtpromto.exe" \
    -DOUT="$PWD/dist/txtPromto-Setup-x64.exe" packaging/windows.nsi
echo "Built dist/txtPromto-Setup-x64.exe"
