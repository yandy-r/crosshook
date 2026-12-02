#!/usr/bin/env bash
# Fails unless TAG is a release tag (vX.Y.Z or vX.Y.Z-alpha.N) and every Cargo manifest
# of the native workspace (the workspace and all seven members, inherited versions
# included) declares the tag's version.
#
# Used by .github/workflows/release.yml before the build and by prepare-release.sh after
# it syncs the versions. Usage: check-release-versions.sh <tag|version> [--root DIR]
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/release-version.sh
source "$ROOT_DIR/scripts/lib/release-version.sh"

die() {
  echo "Error: $*" >&2
  exit 1
}

main() {
  local root="$ROOT_DIR" input=""

  while (($# > 0)); do
    case "$1" in
      --root)
        (($# >= 2)) || die "--root requires a value"
        root="$(cd "$2" 2>/dev/null && pwd)" || die "cannot enter --root $2"
        shift 2
        ;;
      *)
        [[ -z "$input" ]] || die "usage: $0 <tag|version> [--root DIR]"
        input="$1"
        shift
        ;;
    esac
  done
  [[ -n "$input" ]] || die "usage: $0 <tag|version> [--root DIR]"

  local tag
  tag="$(release_normalize_tag "$input")"
  release_is_release_tag "$tag" || die "not a release tag (vX.Y.Z or vX.Y.Z-alpha.N): $input"

  release_verify_manifest_versions "$root" "${tag#v}" || exit 1
  echo "All $(release_manifest_paths "$root" | wc -l) manifests declare ${tag#v}"
}

main "$@"
