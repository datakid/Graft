#!/usr/bin/env bash
set -euo pipefail

lane="${1:?usage: check-ownership.sh <core|engine|winf> [base-ref]}"
base="${2:-origin/main}"

cd "$(git rev-parse --show-toplevel)"

mapfile -t patterns < <(awk -F'\t' -v lane="$lane" '$1 == lane { print $2 }' .github/ownership.tsv)
if [ "${#patterns[@]}" -eq 0 ]; then
  echo "unknown lane: $lane"
  exit 2
fi

status=0
while IFS= read -r file; do
  owned=0
  for pattern in "${patterns[@]}"; do
    case "$file" in
      $pattern) owned=1; break ;;
    esac
  done
  if [ "$owned" -eq 0 ]; then
    echo "not owned by $lane: $file"
    status=1
  fi
done < <(git diff --name-only "$base"...HEAD)

if [ "$status" -eq 0 ]; then
  echo "ownership ok: $lane"
fi
exit "$status"
