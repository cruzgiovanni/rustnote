#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
compiled="$root/assets/compiled"
bundle="$root/target/release/Rustnote.app"
contents="$bundle/Contents"
resources="$contents/Resources"
plist="$contents/Info.plist"
target="aarch64-apple-darwin"

if [ "$(cat "$compiled/AppIcon.icon.sha256" 2>/dev/null)" != "$("$root/scripts/icon-fingerprint.sh")" ]; then
    echo "bundle.sh: assets/AppIcon.icon changed since it was last compiled" >&2
    echo "bundle.sh: run scripts/compile-icon.sh on a Mac with Xcode and commit assets/compiled" >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/app/Cargo.toml" | head -n 1)"

rustup target add "$target"
cargo build --release -p rustnote --target "$target" --manifest-path "$root/Cargo.toml"

rm -rf "$bundle"
mkdir -p "$contents/MacOS" "$resources"
cp "$root/target/$target/release/rustnote" "$contents/MacOS/rustnote"
cp "$compiled/Assets.car" "$compiled/AppIcon.icns" "$resources/"
cp "$root/app/Info.plist" "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"

codesign --force --sign - "$bundle"
echo "$bundle"
