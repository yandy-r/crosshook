#!/usr/bin/env bash
# Release gate for the real-hardware perf checkpoint (docs/internal/perf/hardware-checkpoint.md).
#
#   scripts/check-release-checkpoint.sh <tag>          # validate; exit 1 on a missing or bad checkpoint
#   scripts/check-release-checkpoint.sh <tag> --list   # validate, then print the files to attach
#
# Every -alpha.N, -beta.N and -rc.N tag needs docs/internal/perf/checkpoints/<tag>/E1.json.
# check_checkpoint.py validates every JSON there and refuses an rc or final release that does
# not pass. Spike tags never carry a checkpoint. A final tag needs one only if the directory exists.
set -euo pipefail
shopt -s nullglob

tag="${1:?usage: check-release-checkpoint.sh <tag> [--list]}"
list="${2:-}"
dir="docs/internal/perf/checkpoints/${tag}"

if [[ "$tag" =~ -spike\.[0-9]+$ ]]; then
  exit 0
fi
if [[ "$tag" =~ -(alpha|beta|rc)\.[0-9]+$ && ! -f "$dir/E1.json" ]]; then
  echo "::error::pre-release ${tag} has no ${dir}/E1.json; run scripts/bench/hardware-checkpoint.sh and merge it before tagging" >&2
  exit 1
fi
for json in "$dir"/*.json; do
  python3 scripts/bench/check_checkpoint.py --tag "$tag" "$json" >&2
done
if [[ "$list" == "--list" ]]; then
  for file in "$dir"/*.json "$dir"/*.md; do
    printf '%s\n' "$file"
  done
fi
