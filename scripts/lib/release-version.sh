# shellcheck shell=bash
# Shared release helpers: release-tag classification, Cargo manifest versions
# and release-tag ordering. Source it (from the repository root); never run it.
#
#   source scripts/lib/release-version.sh
#   release_is_prerelease 0.7.0-alpha.1                        # exit status
#   release_previous_tag v0.7.0-alpha.2                        # prints v0.7.0-alpha.1
#   release_verify_manifest_versions "$PWD" "$PWD/a/Cargo.toml" 0.7.0
#
# Used by prepare-release.sh, render-release-notes.sh, validate-release-notes.sh,
# check-release-versions.sh and scripts/tests/release-pipeline/run.sh.

# Pre-release kinds that git-cliff ignores. Keep RELEASE_PRERELEASE_PATTERN equal to
# `ignore_tags` in .git-cliff.toml and PRERELEASE_PATTERN in scripts/appstream-releases.py;
# scripts/tests/release-pipeline/run.sh fails on drift.
RELEASE_PRERELEASE_KINDS='alpha|beta|rc|spike'
RELEASE_PRERELEASE_PATTERN="-(${RELEASE_PRERELEASE_KINDS})\.[0-9]+$"

# A release tag: vX.Y.Z, or vX.Y.Z followed by a pre-release kind and a number.
RELEASE_TAG_PATTERN="^v[0-9]+\.[0-9]+\.[0-9]+(-(${RELEASE_PRERELEASE_KINDS})\.[0-9]+)?$"

# The Cargo manifests that must declare the release version: the workspace and every
# member. A member may inherit it with `version.workspace = true`.
RELEASE_WORKSPACE_MANIFEST='src/crosshook-native/Cargo.toml'
RELEASE_PACKAGE_MANIFESTS=(
  'src/crosshook-native/crates/crosshook-app/Cargo.toml'
  'src/crosshook-native/crates/crosshook-core/Cargo.toml'
  'src/crosshook-native/crates/crosshook-cli/Cargo.toml'
  'src/crosshook-native/crates/crosshook-view-model/Cargo.toml'
  'src/crosshook-native/crates/crosshook-ui/Cargo.toml'
  'src/crosshook-native/crates/crosshook-widgets/Cargo.toml'
  'src/crosshook-native/src-tauri/Cargo.toml'
)

# Prints every release tag of the repository, oldest first. versionsort.suffix=- makes a
# tag with a dash sort before the same version without it, so alpha.1 < alpha.2 < beta.1
# < rc.1 < the final release; plain --sort=v:refname puts the final release first.
release_tags_oldest_first() {
  git -c versionsort.suffix=- tag --sort=v:refname --list 'v[0-9]*'
}

# release_normalize_tag RAW: vX.Y.Z from vX.Y.Z, X.Y.Z or refs/tags/vX.Y.Z.
release_normalize_tag() {
  local raw="${1#refs/tags/}"

  if [[ "$raw" == v* ]]; then
    printf '%s\n' "$raw"
  else
    printf 'v%s\n' "$raw"
  fi
}

# release_is_prerelease TAG: succeeds when TAG is a pre-release (-alpha.N, -beta.N, ...).
release_is_prerelease() {
  [[ "${1#v}" =~ $RELEASE_PRERELEASE_PATTERN ]]
}

# release_is_release_tag TAG: succeeds when TAG is vX.Y.Z or vX.Y.Z-alpha.N.
release_is_release_tag() {
  [[ "$1" =~ $RELEASE_TAG_PATTERN ]]
}

# release_previous_tag TAG: prints the release tag before TAG in version order, or
# nothing when TAG is the first release. Fails when TAG is not a release tag.
#
# For a tag that exists, the predecessor comes from the version-sorted tag list. Before
# the tag is cut (prepare-release.sh), it is the nearest tagged commit in HEAD's history:
# `main` is tagged in version order, so both agree (checked for every tag in the
# release-pipeline test).
release_previous_tag() {
  local tag="$1" previous="" candidate found=1

  release_is_release_tag "$tag" || return 1

  if git rev-parse --verify --quiet "refs/tags/$tag" >/dev/null; then
    while IFS= read -r candidate; do
      if [[ "$candidate" == "$tag" ]]; then
        found=0
        break
      fi
      previous="$candidate"
    done < <(release_tags_oldest_first)
    ((found == 0)) || return 1
    printf '%s\n' "$previous"
    return 0
  fi

  git describe --tags --abbrev=0 --match='v[0-9]*' HEAD 2>/dev/null || true
}

# release_tag_date TAG: the release date (YYYY-MM-DD) of TAG in UTC: the tagger date of an
# annotated tag, else the commit date. It is the date git-cliff prints for the section.
release_tag_date() {
  local timestamp
  timestamp="$(git for-each-ref --format='%(taggerdate:unix)' "refs/tags/$1")"
  [[ -n "$timestamp" ]] || timestamp="$(git for-each-ref --format='%(committerdate:unix)' "refs/tags/$1")"
  date -u -d "@$timestamp" +%F
}

# release_manifest_declared_version MANIFEST: the `version` that MANIFEST's
# [package] or [workspace.package] table declares, or "workspace" when it inherits it.
release_manifest_declared_version() {
  awk '
    $0 == "[package]" || $0 == "[workspace.package]" { in_table = 1; next }
    /^\[/ { in_table = 0 }
    in_table && $1 == "version" { gsub(/"/, "", $3); print $3; found = 1; exit }
    in_table && $1 == "version.workspace" && $3 == "true" { print "workspace"; found = 1; exit }
    END { exit found ? 0 : 3 }
  ' "$1" 2>/dev/null || printf 'no version\n'
}

# release_manifest_version MANIFEST WORKSPACE_MANIFEST: the version MANIFEST resolves
# to, following `version.workspace = true` to WORKSPACE_MANIFEST.
release_manifest_version() {
  local declared

  declared="$(release_manifest_declared_version "$1")"
  [[ "$declared" != "workspace" ]] || declared="$(release_manifest_declared_version "$2")"
  printf '%s\n' "$declared"
}

# release_manifest_paths ROOT: the paths under ROOT of the workspace and package manifests.
release_manifest_paths() {
  local relative

  for relative in "$RELEASE_WORKSPACE_MANIFEST" "${RELEASE_PACKAGE_MANIFESTS[@]}"; do
    printf '%s/%s\n' "${1%/}" "$relative"
  done
}

# release_verify_manifest_versions ROOT VERSION: succeeds when every manifest under
# ROOT (workspace and packages) exists and resolves to VERSION; otherwise names, on
# stderr, each one that does not.
release_verify_manifest_versions() {
  local version="$2" manifest workspace mismatches=0 declared

  workspace="${1%/}/$RELEASE_WORKSPACE_MANIFEST"
  while IFS= read -r manifest; do
    if [[ ! -f "$manifest" ]]; then
      echo "missing manifest: $manifest" >&2
      mismatches=1
      continue
    fi
    declared="$(release_manifest_version "$manifest" "$workspace")"
    if [[ "$declared" != "$version" ]]; then
      echo "${manifest#"${1%/}"/} declares $declared, expected $version" >&2
      mismatches=1
    fi
  done < <(release_manifest_paths "$1")
  ((mismatches == 0))
}
