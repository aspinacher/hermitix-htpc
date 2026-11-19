#!/bin/bash
# Linux 打包（E10-T03）：AppImage
set -e
VERSION=${1:-0.1.0}

echo "=== Packaging hermitix-lobby Desktop for Linux v$VERSION ==="

cd apps/desktop
cargo build --release
EXE="target/release/hermitix-lobby-desktop"
if [ ! -f "$EXE" ]; then echo "FAIL: exe not found"; exit 1; fi

PKG_DIR="../../dist/linux/hermitix-lobby-$VERSION"
mkdir -p "$PKG_DIR"
cp "$EXE" "$PKG_DIR/hermitix-lobby"

# AppImage 结构
mkdir -p "$PKG_DIR/AppDir/usr/bin"
cp "$EXE" "$PKG_DIR/AppDir/usr/bin/hermitix-lobby-desktop"

cd ../../..
tar -czf "dist/linux/hermitix-lobby-$VERSION-linux-x64.tar.gz" -C "dist/linux/hermitix-lobby-$VERSION" .
echo "Linux package: dist/linux/hermitix-lobby-$VERSION-linux-x64.tar.gz"
echo "=== Linux Package Done ==="