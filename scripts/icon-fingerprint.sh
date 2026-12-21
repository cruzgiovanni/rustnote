#!/bin/sh
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"

cd "$root/assets"
find AppIcon.icon -type f ! -name .DS_Store -print0 \
    | LC_ALL=C sort -z \
    | xargs -0 shasum -a 256 \
    | shasum -a 256 \
    | cut -d ' ' -f 1
