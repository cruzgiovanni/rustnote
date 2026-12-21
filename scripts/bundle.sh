#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
icon="$root/assets/AppIcon.icon"
bundle="$root/target/release/Rustnote.app"
contents="$bundle/Contents"
resources="$contents/Resources"
plist="$contents/Info.plist"
minimum_macos="$(plutil -extract LSMinimumSystemVersion raw "$root/app/Info.plist")"

xcode_major="$(xcodebuild -version 2>/dev/null | sed -n 's/^Xcode \([0-9]*\).*/\1/p')"
if [ -z "$xcode_major" ] || [ "$xcode_major" -lt 26 ]; then
    echo "bundle.sh: compiling $icon needs actool from Xcode 26 or newer" >&2
    echo "bundle.sh: install Xcode, then run: sudo xcode-select -s /Applications/Xcode.app" >&2
    exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/app/Cargo.toml" | head -n 1)"

targets="aarch64-apple-darwin x86_64-apple-darwin"
rustup target add $targets
binaries=""
for target in $targets; do
    cargo build --release -p rustnote --target "$target" --manifest-path "$root/Cargo.toml"
    binaries="$binaries $root/target/$target/release/rustnote"
done

rm -rf "$bundle"
mkdir -p "$contents/MacOS" "$resources"
lipo -create $binaries -output "$contents/MacOS/rustnote"
cp "$root/app/Info.plist" "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$version" "$plist"

partial_plist="$(mktemp -t rustnote-icon)"
trap 'rm -f "$partial_plist"' EXIT
xcrun actool "$icon" \
    --compile "$resources" \
    --platform macosx \
    --target-device mac \
    --minimum-deployment-target "$minimum_macos" \
    --app-icon AppIcon \
    --include-all-app-icons \
    --output-partial-info-plist "$partial_plist" \
    --output-format human-readable-text \
    --errors --warnings --notices

for compiled in Assets.car AppIcon.icns; do
    if [ ! -f "$resources/$compiled" ]; then
        echo "bundle.sh: actool did not produce $compiled" >&2
        exit 1
    fi
done

codesign --force --sign - "$bundle"
echo "$bundle"
