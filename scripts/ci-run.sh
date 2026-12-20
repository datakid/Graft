#!/usr/bin/env bash
set -u
title="$1"
shift
log=$(mktemp)
"$@" 2>&1 | tee "$log"
status=${PIPESTATUS[0]}
if [ "$status" -ne 0 ]; then
  clean=$(mktemp)
  sed 's/\x1b\[[0-9;]*m//g; s/\r//g' "$log" > "$clean"
  picked=$({ grep -E '^(test .* FAILED|error(\[E[0-9]+\])?:|warning: |\s+--> |---- .* stdout ----|\s+left:|\s+right:)' "$clean"; grep -A2 -E '^thread .* panicked' "$clean"; } | head -80)
  if [ -z "$picked" ]; then
    picked=$(tail -30 "$clean")
  fi
  encoded=$(printf '%s\n' "$picked" | sed 's/%/%25/g' | awk 'BEGIN { ORS = "%0A" } { print }')
  echo "::error title=${title}::${encoded}"
fi
exit "$status"
