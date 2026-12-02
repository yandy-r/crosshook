#!/usr/bin/env bash
# Fails unless the release notes of TAG are fit to publish, and, since the AppStream
# release list ships with the tag, unless the metainfo lists the tag's version with the
# matching type (stable for vX.Y.Z, development for vX.Y.Z-alpha.N).
#
# For a final release the notes are the tag's CHANGELOG.md section. For a pre-release
# they are rendered from git history (see render-release-notes.sh), and CHANGELOG.md must
# not carry a section for the tag: pre-release commits belong to the next stable section.
#
# Usage: validate-release-notes.sh [--changelog PATH] [--metainfo PATH] <tag>
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RENDER_SCRIPT="$ROOT_DIR/scripts/render-release-notes.sh"
APPSTREAM_RELEASES="$ROOT_DIR/scripts/appstream-releases.py"
DEFAULT_CHANGELOG_PATH="$ROOT_DIR/CHANGELOG.md"
DEFAULT_METAINFO_PATH="$ROOT_DIR/packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml"
# shellcheck source=lib/release-version.sh
source "$ROOT_DIR/scripts/lib/release-version.sh"

die() {
  echo "Error: $*" >&2
  exit 1
}

check_notes() {
  local tag="$1" notes_file="$2" heading

  grep -qF "## [$tag]" "$notes_file" || die "release notes do not start with the expected heading for $tag"

  local heading_count
  heading_count="$(grep -c '^## \[' "$notes_file")"
  [[ "$heading_count" == "1" ]] || die "release notes for $tag contain multiple release headings"

  grep -q '^- ' "$notes_file" || die "release notes for $tag contain no bullet entries"

  while IFS= read -r heading; do
    case "$heading" in
      "Bug Fixes"|"Features"|"Documentation"|"Refactoring"|"Performance"|"Tests"|"Build"|"CI"|"Reverts"|"Release"|"Security")
        ;;
      *)
        die "release notes for $tag contain a disallowed section heading: $heading"
        ;;
    esac
  done < <(grep '^### ' "$notes_file" | sed 's/^### //')

  local forbidden_patterns=(
    'Update README(\.md)?'
    'release notes'
    'launcher delete plans'
    'line count check'
  )

  local pattern
  for pattern in "${forbidden_patterns[@]}"; do
    if grep -Eiq "$pattern" "$notes_file"; then
      die "release notes for $tag contain a forbidden pattern: $pattern"
    fi
  done
}

check_appstream_entry() {
  local tag="$1" metainfo_path="$2" version expected

  version="${tag#v}"
  expected=stable
  release_is_prerelease "$tag" && expected=development
  python3 "$APPSTREAM_RELEASES" check --metainfo "$metainfo_path" --version "$version" --expect-type "$expected" \
    || die "the AppStream release list must carry $version as a $expected release before $tag is cut"
}

main() {
  local changelog_path="$DEFAULT_CHANGELOG_PATH" metainfo_path="$DEFAULT_METAINFO_PATH"

  while (($# > 0)); do
    case "$1" in
      --changelog)
        (($# >= 2)) || die "--changelog requires a value"
        changelog_path="$2"
        shift 2
        ;;
      --metainfo)
        (($# >= 2)) || die "--metainfo requires a value"
        metainfo_path="$2"
        shift 2
        ;;
      *)
        break
        ;;
    esac
  done

  (($# == 1)) || die "usage: $0 [--changelog PATH] [--metainfo PATH] <tag>"
  [[ -x "$RENDER_SCRIPT" ]] || die "missing render script: $RENDER_SCRIPT"
  [[ -f "$metainfo_path" ]] || die "missing metainfo: $metainfo_path"

  local tag
  tag="$(release_normalize_tag "$1")"
  release_is_release_tag "$tag" || die "not a release tag (vX.Y.Z or vX.Y.Z-alpha.N): $tag"

  local notes_file=""
  notes_file="$(mktemp "${TMPDIR:-/tmp}/crosshook-release-notes.XXXXXX")"
  trap 'rm -f "${notes_file:-}"' EXIT

  "$RENDER_SCRIPT" --changelog "$changelog_path" "$tag" > "$notes_file"
  check_notes "$tag" "$notes_file"

  if release_is_prerelease "$tag"; then
    if [[ -f "$changelog_path" ]] && grep -qF "## [$tag]" "$changelog_path"; then
      die "$changelog_path must not have a section for the pre-release $tag (pre-release commits belong to the next stable section)"
    fi
  fi

  check_appstream_entry "$tag" "$metainfo_path"
}

main "$@"
