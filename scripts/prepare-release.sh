#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHANGELOG_PATH="$ROOT_DIR/CHANGELOG.md"
CLIFF_CONFIG_PATH="$ROOT_DIR/.git-cliff.toml"
METAINFO_PATH="$ROOT_DIR/packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml"
APPSTREAM_RELEASES="$ROOT_DIR/scripts/appstream-releases.py"
# shellcheck source=lib/release-version.sh
source "$ROOT_DIR/scripts/lib/release-version.sh"

SOURCE_REMOTE="${SOURCE_REMOTE:-origin}"
RELEASE_REMOTES=(origin)
PUSH=false
VERSION_INPUT=""
TEMP_CHANGELOG=""
TEMP_NOTES=""
TEMP_SDK_WORKSPACE=""
BUMPED=false
COMMITTED=false

usage() {
  cat <<'EOF'
Usage:
  ./scripts/prepare-release.sh --version 5.1.0 [--push] [--source-remote origin] [--release-remotes origin]
  ./scripts/prepare-release.sh --tag v5.1.0 [--push] [--source-remote origin] [--release-remotes origin]
  ./scripts/prepare-release.sh --tag v5.2.0-alpha.1 [--push]

This script:
  1. Syncs the native workspace version in its manifests and both Cargo lockfiles
  2. Prepares the release notes:
     - vX.Y.Z: regenerates CHANGELOG.md with git-cliff and validates the new section
     - vX.Y.Z-alpha.N (a pre-release): renders the notes from the commits since the
       previous release tag; CHANGELOG.md is left alone, and the commits join the next
       stable section
  3. Adds the <release> entry to the AppStream metainfo (type="stable" or "development")
  4. Validates the notes and the metainfo entry
  5. Commits the release metadata update
  6. Creates an annotated release tag
  7. Optionally pushes the branch and the tag to the release remotes

Examples:
  ./scripts/prepare-release.sh --version 5.1.0
  ./scripts/prepare-release.sh --tag v5.1.0 --push
  ./scripts/prepare-release.sh --tag v6.0.0-beta.1 --push

By default, the branch and release tag are pushed to GitHub `origin`, where
.github/workflows/release.yml publishes the Flatpak bundle as a GitHub Release
(marked as a pre-release for -alpha, -beta and -rc tags).
EOF
}

die() {
  echo "Error: $*" >&2
  exit 1
}

set_release_remotes() {
  local raw="$1"
  local -a parsed=()

  read -r -a parsed <<< "$raw"
  ((${#parsed[@]} > 0)) || die "release remotes list cannot be empty"
  RELEASE_REMOTES=("${parsed[@]}")
}

# Rewrites the literal `version = "..."` of the workspace and package tables, then
# checks that every manifest (inherited versions included) resolves to the new version.
set_native_workspace_version() {
  local version="$1" manifest

  for manifest in "${NATIVE_CARGO_MANIFESTS[@]}"; do
    [[ -f "$manifest" ]] || die "missing native manifest: $manifest"
  done

  CROSSHOOK_RELEASE_VERSION="$version" perl -0pi -e '
    my $version = $ENV{CROSSHOOK_RELEASE_VERSION};
    s/(\[workspace\.package\]\s*version = ")[^"]+(")/${1}${version}${2}/g;
    s/(\[package\]\s*name = "[^"]+"\s*version = ")[^"]+(")/${1}${version}${2}/g;
  ' "${NATIVE_CARGO_MANIFESTS[@]}" || die "failed to update native Cargo manifest versions"
  BUMPED=true

  grep -Fqx "[workspace]" "$NATIVE_WORKSPACE_MANIFEST" || die "workspace manifest lost [workspace] header: $NATIVE_WORKSPACE_MANIFEST"
  grep -Fqx "[workspace.package]" "$NATIVE_WORKSPACE_MANIFEST" || die "workspace manifest lost [workspace.package] header: $NATIVE_WORKSPACE_MANIFEST"

  release_verify_manifest_versions "$ROOT_DIR" "$version" \
    || die "not every native Cargo manifest declares $version (see above); the manifests were restored"
}

sync_native_lockfiles() {
  cargo update --manifest-path "$NATIVE_WORKSPACE_MANIFEST" --workspace
  TEMP_SDK_WORKSPACE="$(mktemp -d)"
  python3 "$ROOT_DIR/packaging/flatpak/native/workspace.py" "$TEMP_SDK_WORKSPACE"
  local sdk_manifest="$TEMP_SDK_WORKSPACE/$RELEASE_WORKSPACE_MANIFEST"
  cargo update --manifest-path "$sdk_manifest" --workspace
  cp "${sdk_manifest%/*}/Cargo.lock" "$SDK_LOCKFILE"
}

# A pre-release keeps CHANGELOG.md as it is: its commits are part of the next stable section.
prepare_prerelease() {
  ./scripts/render-release-notes.sh "$TAG" > "$TEMP_NOTES"
  python3 "$APPSTREAM_RELEASES" add --metainfo "$METAINFO_PATH" --version "$VERSION" \
    --date "$(date -u +%F)" --type development --notes "$TEMP_NOTES"
  ./scripts/validate-release-notes.sh "$TAG"
  git add "${NATIVE_VERSION_FILES[@]}" "$METAINFO_PATH"
}

prepare_stable_release() {
  git-cliff --config "$CLIFF_CONFIG_PATH" --tag "$TAG" > "$TEMP_CHANGELOG"
  ./scripts/render-release-notes.sh --changelog "$TEMP_CHANGELOG" "$TAG" > "$TEMP_NOTES"
  python3 "$APPSTREAM_RELEASES" add --metainfo "$METAINFO_PATH" --version "$VERSION" \
    --date "$(date -u +%F)" --type stable --notes "$TEMP_NOTES"
  ./scripts/validate-release-notes.sh --changelog "$TEMP_CHANGELOG" "$TAG"
  mv "$TEMP_CHANGELOG" "$CHANGELOG_PATH"
  git add CHANGELOG.md "${NATIVE_VERSION_FILES[@]}" "$METAINFO_PATH"
}

while (($# > 0)); do
  case "$1" in
    --version|--tag)
      (($# >= 2)) || die "$1 requires a value"
      [[ -z "$VERSION_INPUT" ]] || die "pass only one of --version or --tag"
      VERSION_INPUT="$2"
      shift 2
      ;;
    --push)
      PUSH=true
      shift
      ;;
    --source-remote)
      (($# >= 2)) || die "--source-remote requires a value"
      SOURCE_REMOTE="$2"
      shift 2
      ;;
    --release-remotes)
      (($# >= 2)) || die "--release-remotes requires a value"
      set_release_remotes "$2"
      shift 2
      ;;
    --release-remote)
      (($# >= 2)) || die "--release-remote requires a value"
      set_release_remotes "$2"
      shift 2
      ;;
    --remote)
      (($# >= 2)) || die "--remote requires a value"
      set_release_remotes "$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      die "unknown argument: $1"
      ;;
  esac
done

[[ -n "$VERSION_INPUT" ]] || die "pass --version or --tag"

cd "$ROOT_DIR"

git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "not inside a git repository"
command -v git-cliff >/dev/null 2>&1 || die "git-cliff is required. Install it first, for example: cargo install git-cliff --locked"
command -v python3 >/dev/null 2>&1 || die "python3 is required to update the AppStream release list"
[[ -f "$CLIFF_CONFIG_PATH" ]] || die "missing git-cliff config: $CLIFF_CONFIG_PATH"
[[ -f "$METAINFO_PATH" ]] || die "missing AppStream metainfo: $METAINFO_PATH"

if [[ -n "$(git status --porcelain)" ]]; then
  die "working tree must be clean before preparing a release"
fi

TAG="$(release_normalize_tag "$VERSION_INPUT")"
VERSION="${TAG#v}"
BRANCH="$(git symbolic-ref --quiet --short HEAD 2>/dev/null || true)"
IS_PRERELEASE=false

release_is_release_tag "$TAG" || die "not a release tag (vX.Y.Z or vX.Y.Z-alpha.N): $TAG"
release_is_prerelease "$TAG" && IS_PRERELEASE=true

git rev-parse --verify "refs/tags/$TAG" >/dev/null 2>&1 && die "tag already exists: $TAG"
git config --get "remote.$SOURCE_REMOTE.url" >/dev/null 2>&1 || die "source remote not found: $SOURCE_REMOTE"

for release_remote in "${RELEASE_REMOTES[@]}"; do
  git config --get "remote.$release_remote.url" >/dev/null 2>&1 || die "release remote not found: $release_remote"
done

mapfile -t NATIVE_CARGO_MANIFESTS < <(release_manifest_paths "$ROOT_DIR")
NATIVE_WORKSPACE_MANIFEST="$ROOT_DIR/$RELEASE_WORKSPACE_MANIFEST"
SDK_LOCKFILE="$ROOT_DIR/packaging/flatpak/native/Cargo.lock"
NATIVE_VERSION_FILES=("${NATIVE_CARGO_MANIFESTS[@]}" "${NATIVE_WORKSPACE_MANIFEST%/*}/Cargo.lock" "$SDK_LOCKFILE")

TEMP_CHANGELOG="$(mktemp "${TMPDIR:-/tmp}/crosshook-changelog.XXXXXX")"
TEMP_NOTES="$(mktemp "${TMPDIR:-/tmp}/crosshook-release-notes.XXXXXX")"

# Before the release commit exists, put back every file this script rewrote, so a
# failed run leaves the tree clean for the next attempt.
cleanup() {
  rm -f "$TEMP_CHANGELOG" "$TEMP_NOTES"
  if [[ -n "$TEMP_SDK_WORKSPACE" ]]; then
    rm -rf -- "$TEMP_SDK_WORKSPACE"
  fi
  if [[ "$COMMITTED" == false && "$BUMPED" == true ]]; then
    git restore --staged --worktree -- "$CHANGELOG_PATH" "$METAINFO_PATH" "${NATIVE_VERSION_FILES[@]}" >/dev/null 2>&1 || true
  fi
}
trap cleanup EXIT

set_native_workspace_version "$VERSION"
sync_native_lockfiles

if [[ "$IS_PRERELEASE" == true ]]; then
  prepare_prerelease
else
  prepare_stable_release
fi

if git diff --cached --quiet; then
  die "release metadata did not change for $TAG"
fi

git commit -m "chore(release): prepare $TAG"
COMMITTED=true
git tag -a "$TAG" -m "Release $TAG"

echo "Prepared release $TAG"
echo "  commit: $(git rev-parse --short HEAD)"
echo "  tag:    $TAG"

if [[ "$PUSH" == true ]]; then
  [[ -n "$BRANCH" ]] || die "cannot push from detached HEAD"

  git push "$SOURCE_REMOTE" "$BRANCH"
  for release_remote in "${RELEASE_REMOTES[@]}"; do
    git push "$release_remote" "refs/tags/$TAG"
  done

  release_remote_list="${RELEASE_REMOTES[*]}"
  echo "Pushed branch $BRANCH to $SOURCE_REMOTE and tag $TAG to $release_remote_list"
else
  if [[ -n "$BRANCH" ]]; then
    echo "Next steps:"
    echo "  git push $SOURCE_REMOTE $BRANCH"
    for release_remote in "${RELEASE_REMOTES[@]}"; do
      echo "  git push $release_remote refs/tags/$TAG"
    done
  else
    echo "Next steps:"
    for release_remote in "${RELEASE_REMOTES[@]}"; do
      echo "  git push $release_remote refs/tags/$TAG"
    done
  fi
fi
