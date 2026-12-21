#!/bin/sh
set -eu

repository="cruzgiovanni/rustnote"
archive_url="https://github.com/$repository/releases/latest/download/Rustnote.zip"

if [ "$(uname -s)" != "Darwin" ]; then
    echo "install.sh: Rustnote runs on macOS only" >&2
    exit 1
fi

if [ "$(uname -m)" != "arm64" ]; then
    echo "install.sh: Rustnote needs a Mac with Apple silicon" >&2
    exit 1
fi

if pgrep -x rustnote >/dev/null 2>&1; then
    echo "install.sh: quit Rustnote (⌘Q) and run this again" >&2
    exit 1
fi

applications="/Applications"
if [ ! -w "$applications" ]; then
    applications="$HOME/Applications"
    mkdir -p "$applications"
fi

workdir="$(mktemp -d -t rustnote-install)"
trap 'rm -rf "$workdir"' EXIT

echo "Downloading Rustnote..."
curl -fsSL "$archive_url" -o "$workdir/Rustnote.zip"
ditto -x -k "$workdir/Rustnote.zip" "$workdir"

if [ ! -d "$workdir/Rustnote.app" ]; then
    echo "install.sh: the download did not contain Rustnote.app" >&2
    exit 1
fi

rm -rf "$applications/Rustnote.app"
ditto "$workdir/Rustnote.app" "$applications/Rustnote.app"

echo "Installed Rustnote in $applications. Open it once, then ⌥S shows or hides it from anywhere."
