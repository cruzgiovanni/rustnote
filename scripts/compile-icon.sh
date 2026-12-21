#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
icon="$root/assets/AppIcon.icon"
compiled="$root/assets/compiled"
minimum_macos="$(plutil -extract LSMinimumSystemVersion raw "$root/app/Info.plist")"

developer_dir="${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
if [ ! -x "$developer_dir/usr/bin/xcodebuild" ]; then
    echo "compile-icon.sh: needs Xcode 26 or newer at $developer_dir" >&2
    echo "compile-icon.sh: set DEVELOPER_DIR to use an Xcode installed elsewhere" >&2
    exit 1
fi
export DEVELOPER_DIR="$developer_dir"

workdir="$(mktemp -d -t rustnote-icon)"
trap 'rm -rf "$workdir"' EXIT

xcrun actool "$icon" \
    --compile "$workdir" \
    --platform macosx \
    --target-device mac \
    --minimum-deployment-target "$minimum_macos" \
    --app-icon AppIcon \
    --include-all-app-icons \
    --output-partial-info-plist "$workdir/partial.plist" \
    --output-format human-readable-text \
    --errors --warnings --notices

for file in Assets.car AppIcon.icns; do
    if [ ! -f "$workdir/$file" ]; then
        echo "compile-icon.sh: actool did not produce $file" >&2
        exit 1
    fi
done

mkdir -p "$compiled"
cp "$workdir/Assets.car" "$workdir/AppIcon.icns" "$compiled/"
"$root/scripts/icon-fingerprint.sh" > "$compiled/AppIcon.icon.sha256"
echo "$compiled"
