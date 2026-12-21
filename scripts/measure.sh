#!/bin/sh
set -eu

process_name="${1:?usage: measure.sh <process name>}"
pid="$(pgrep -x "$process_name" | head -n 1 || true)"

if [ -z "$pid" ]; then
    echo "process not found: $process_name" >&2
    exit 1
fi

footprint "$pid" | head -n 12
printf 'rss (KB): '
ps -o rss= -p "$pid"
