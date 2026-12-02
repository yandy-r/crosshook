#!/usr/bin/env bash
# Prints the release notes of TAG as markdown, starting with "## [TAG] - YYYY-MM-DD".
#
# A final release (vX.Y.Z) prints its CHANGELOG.md section. A pre-release
# (vX.Y.Z-alpha.N, -beta.N, -rc.N) has no changelog section: its notes are rendered with
# git-cliff from the commits since the previous release tag (the tag's date is the heading
# date). Before the tag exists (prepare-release.sh), the range ends at HEAD and today is.
#
# Usage: render-release-notes.sh [--changelog PATH] <tag>
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEFAULT_CHANGELOG_PATH="$ROOT_DIR/CHANGELOG.md"
CLIFF_CONFIG_PATH="$ROOT_DIR/.git-cliff.toml"
# shellcheck source=lib/release-version.sh
source "$ROOT_DIR/scripts/lib/release-version.sh"

die() {
  echo "Error: $*" >&2
  exit 1
}

extract_release_section() {
  local tag="$1"
  awk -v target_prefix="## [${tag}]" '
    index($0, target_prefix) == 1 {
      in_section = 1
    }

    in_section && /^## \[/ && index($0, target_prefix) != 1 {
      exit
    }

    in_section {
      print
    }

    END {
      if (!in_section) {
        exit 1
      }
    }
  ' "$CHANGELOG_PATH"
}

render_prerelease_notes() {
  local tag="$1" previous range end date

  command -v git-cliff >/dev/null 2>&1 || die "git-cliff is required to render pre-release notes. Install it first, for example: cargo install git-cliff --locked"
  [[ -f "$CLIFF_CONFIG_PATH" ]] || die "missing git-cliff config: $CLIFF_CONFIG_PATH"

  previous="$(release_previous_tag "$tag")" || die "not a release tag (vX.Y.Z or vX.Y.Z-alpha.N): $tag"

  if git rev-parse --verify --quiet "refs/tags/$tag" >/dev/null; then
    end="$tag"
    date="$(release_tag_date "$tag")"
  else
    end=HEAD
    date="$(date -u +%F)"
  fi
  range="${previous:+${previous}..}${end}"

  # --tag names the commits after the previous release: git-cliff ignores pre-release tags,
  # so it would otherwise date them "now". The heading carries the tag's date instead.
  git-cliff --config "$CLIFF_CONFIG_PATH" --tag "$tag" --strip all "$range" \
    | sed "1s/^\(## \[.*\] - \)[0-9]\{4\}-[0-9]\{2\}-[0-9]\{2\}\$/\1${date}/"
}

main() {
  local changelog_path="$DEFAULT_CHANGELOG_PATH"

  while (($# > 0)); do
    case "$1" in
      --changelog)
        (($# >= 2)) || die "--changelog requires a value"
        changelog_path="$2"
        shift 2
        ;;
      *)
        break
        ;;
    esac
  done

  (($# == 1)) || die "usage: $0 [--changelog PATH] <tag>"

  local tag
  tag="$(release_normalize_tag "$1")"
  release_is_release_tag "$tag" || die "not a release tag (vX.Y.Z or vX.Y.Z-alpha.N): $tag"

  if release_is_prerelease "$tag"; then
    render_prerelease_notes "$tag"
    return
  fi

  [[ -f "$changelog_path" ]] || die "missing changelog: $changelog_path"
  CHANGELOG_PATH="$changelog_path" extract_release_section "$tag" || die "release notes for ${tag} were not found in $changelog_path"
}

main "$@"
