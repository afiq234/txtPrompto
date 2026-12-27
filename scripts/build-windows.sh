#!/bin/sh
# Build the Windows version on Linux, into dist/txtPromto-windows.zip.
# Needs: rustup target add x86_64-pc-windows-gnu, zig, and cargo-zigbuild.
# On Windows itself, "cargo build --release" is enough.
set -eu
cd "$(dirname "$0")/.."
# Keep this computer's folder names out of the program.
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
TXTPROMTO_LINK_ICON=1 cargo zigbuild --release --target x86_64-pc-windows-gnu
out=dist/txtPromto-windows
rm -rf "$out" "$out.zip"
mkdir -p "$out"
cp target/x86_64-pc-windows-gnu/release/txtpromto.exe "$out/txtPromto.exe"
cp vendor/pdfium/windows-x86_64/pdfium.dll "$out/"
cp vendor/pdfium/LICENSE "$out/pdfium-LICENSE"
cp scripts/install-windows.ps1 "$out/install.ps1"
(cd dist && python3 -m zipfile -c txtPromto-windows.zip txtPromto-windows)
echo "Built $out.zip"
