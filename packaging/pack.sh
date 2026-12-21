#!/usr/bin/env bash
# Packs target/release/paneltrail for the system it runs on into target/publish:
# Paneltrail-v<version>-linux-x64.tar.gz or Paneltrail-v<version>-macos-arm64.zip.
# Run `cargo build --release` first. Windows has windows/pack.ps1.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
program=${CARGO_TARGET_DIR:-target}/release/paneltrail
papers=(LICENSE NOTICE THIRD-PARTY-LICENSES.md)
case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) system=linux name=Paneltrail-v$version-linux-x64 ;;
    Darwin-arm64) system=macos name=Paneltrail-v$version-macos-arm64 ;;
    *) echo "No package for $(uname -sm)" >&2; exit 1 ;;
esac
out=$PWD/target/publish
dir=$out/$name
if [ -e "$dir" ]; then echo "$dir exists already, move it away first" >&2; exit 1; fi
mkdir -p "$dir"
cp "${papers[@]}" "packaging/$system/README.txt" "$dir"

if [ $system = linux ]; then
    cp "$program" "$dir"
    echo "Needs glibc $(objdump -T "$program" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
    ldd "$program"
    tar -C "$out" --owner=0 --group=0 -czf "$dir.tar.gz" "$name"
else
    app=$dir/Paneltrail.app/Contents
    mkdir -p "$app/MacOS" "$app/Resources"
    cp "$program" "$app/MacOS"
    cp "${papers[@]}" "$app/Resources"
    cp assets/icon/paneltrail.icns "$app/Resources"
    sed "s/VERSION/$version/" packaging/macos/Info.plist > "$app/Info.plist"
    # Without an account at Apple: seals the app, but macOS still asks at the first start.
    codesign --force --sign - "$dir/Paneltrail.app"
    codesign --verify --strict "$dir/Paneltrail.app"
    otool -L "$app/MacOS/paneltrail"
    ditto -c -k --keepParent "$dir" "$dir.zip"
fi
ls -l "$out"
