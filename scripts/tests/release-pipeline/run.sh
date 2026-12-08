#!/usr/bin/env bash
# End-to-end test of the release pipeline scripts in a scratch repository.
#
# Builds a small repository with the real release scripts, the real git-cliff config and
# the real AppStream metainfo, tags it v0.6.1, then cuts v0.7.0-alpha.1, -alpha.2, -beta.1,
# -rc.1 and v0.7.0 with scripts/prepare-release.sh and checks that:
#   - release tags sort alpha.1 < alpha.2 < beta.1 < rc.1 < 0.7.0 (versionsort.suffix=-);
#   - pre-release notes come from the commits since the previous release tag, and
#     CHANGELOG.md stays untouched until the final release, which lists every commit;
#   - the AppStream release list gains a development or stable entry per release, in the
#     order appstreamcli validate requires, and the validator stays clean;
#   - a manifest that does not declare the release version fails the version check and
#     prepare-release.sh, leaving no commit, no tag and a clean tree;
#   - validate-release-notes.sh fails without the metainfo entry, with a wrong type, for a
#     tag outside the scheme and for a final release without a changelog section;
#   - --push pushes the branch before the tag.
#
# Usage: scripts/tests/release-pipeline/run.sh
# Needs cargo, git, git-cliff, python3 and appstreamcli. Run by .github/workflows/lint.yml and by the
# pre-commit hook (scripts/lint.sh runs everything when no category flag is given).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
APP_ID="dev.crosshook.CrossHook"
# No bytecode caches in the scratch repository: prepare-release.sh needs a clean tree.
export PYTHONDONTWRITEBYTECODE=1
# Git exports GIT_DIR, GIT_INDEX_FILE and friends to a hook so that the hook's commands find
# the invoking repository (githooks(5)). This script builds a scratch repository of its own:
# under the pre-commit hook those variables would send every `git` below to the real one
# instead. Clear them first, as githooks(5) recommends for a foreign repository.
unset GIT_CONFIG_PARAMETERS
mapfile -t git_env < <(git rev-parse --local-env-vars)
unset "${git_env[@]}"
FAILURES=0
W=""

pass() { echo "- PASS: $*"; }
fail() {
  echo "- FAIL: $*" >&2
  FAILURES=$((FAILURES + 1))
}

# expect_ok DESCRIPTION CMD...: CMD must succeed.
expect_ok() {
  local what="$1"
  shift
  if "$@" >/dev/null 2>"$W/stderr.log"; then
    pass "$what"
  else
    fail "$what: exit $? ($(tail -1 "$W/stderr.log"))"
  fi
}

# expect_fail DESCRIPTION REGEX CMD...: CMD must fail with REGEX in its output.
expect_fail() {
  local what="$1" regex="$2" out
  shift 2
  if out="$("$@" 2>&1)"; then
    fail "$what: accepted"
  elif grep -qE "$regex" <<<"$out"; then
    pass "$what: rejected ($(grep -E "$regex" <<<"$out" | head -1 | cut -c1-150))"
  else
    fail "$what: failed for another reason: $(tail -1 <<<"$out")"
  fi
}

# expect_same DESCRIPTION EXPECTED ACTUAL
expect_same() {
  if [[ "$2" == "$3" ]]; then
    pass "$1"
  else
    fail "$1: expected [$2], got [$3]"
  fi
}

# commit MESSAGE: a tracked scratch file changes with the message.
commit() {
  echo "$1" >> WORK.txt
  git add WORK.txt
  git commit -q -m "$1"
}

# release_versions: the <release> versions of the scratch metainfo, top first.
release_versions() {
  grep -o '<release version="[^"]*"[^>]*' "$REPO/packaging/flatpak/$APP_ID.metainfo.xml" \
    | sed -E 's/<release version="([^"]*)".*type="([^"]*)".*/\1:\2/; s/<release version="([^"]*)".*/\1:stable/'
}

# versions_with GIT_CONFIG_ARGS: the release tags of the scratch repository, oldest first.
tags_sorted() {
  git -C "$REPO" "$@" tag --sort=v:refname --list 'v[0-9]*' | tr '\n' ' ' | sed 's/ $//'
}

# corrupt_manifest RELATIVE_PATH: give MANIFEST a wrong version that the version sync
# cannot rewrite (another field sits between the name and the version).
corrupt_manifest() {
  local manifest="$REPO/$1"
  if grep -q '^version\.workspace = true$' "$manifest"; then
    sed -i 's/^version\.workspace = true$/edition = "2021"\nversion = "0.0.1"/' "$manifest"
  else
    sed -i 's/^version = "[^"]*"$/edition = "2021"\nversion = "0.0.1"/' "$manifest"
  fi
}

# write_semver_order_fixture DEST: the scratch metainfo with the 0.7.0 entries in semver
# order (the final release above its own pre-releases). That is not AppStream's order.
write_semver_order_fixture() {
  python3 - "$REPO/packaging/flatpak/$APP_ID.metainfo.xml" "$1" <<'PY'
import re, sys
source, dest = sys.argv[1:]
text = open(source, encoding="utf-8").read()
entry = re.compile(r"    <release version=\"(0\.7\.0(?:-[a-z]+\.\d+)?)\"[^\n]*\n.*?</release>\n", re.S)
entries = {m.group(1): m.group(0) for m in entry.finditer(text)}
def semver_key(version):
    match = re.fullmatch(r"0\.7\.0-(alpha|beta|rc)\.(\d+)", version)
    return (0, ["alpha", "beta", "rc"].index(match.group(1)), int(match.group(2))) if match else (1, 0, 0)
body = "".join(entries[v] for v in sorted(entries, key=semver_key, reverse=True))
matches = list(entry.finditer(text))
assert body, "no 0.7.0 entries"
open(dest, "w", encoding="utf-8").write(text[: matches[0].start()] + body + text[matches[-1].end():])
PY
}

main() {
  local tool
  for tool in cargo git git-cliff python3 appstreamcli; do
    command -v "$tool" >/dev/null 2>&1 || { echo "$tool is required (see the file header)" >&2; exit 2; }
  done
  W="$(mktemp -d "${TMPDIR:-/tmp}/crosshook-release-pipeline.XXXXXX")"
  trap 'rm -rf "$W"' EXIT
  REPO="$W/repo"
  local metainfo="packaging/flatpak/$APP_ID.metainfo.xml"
  local manifests=(
    src/crosshook-native/Cargo.toml
    src/crosshook-native/crates/crosshook-app/Cargo.toml
    src/crosshook-native/crates/crosshook-core/Cargo.toml
    src/crosshook-native/crates/crosshook-cli/Cargo.toml
    src/crosshook-native/crates/crosshook-view-model/Cargo.toml
    src/crosshook-native/crates/crosshook-ui/Cargo.toml
    src/crosshook-native/crates/crosshook-widgets/Cargo.toml
    src/crosshook-native/src-tauri/Cargo.toml
  )
  local literal manifest candidate out crate

  git init -q --initial-branch=main "$REPO"
  git init -q --bare "$W/upstream.git"
  git -C "$REPO" remote add origin "$W/upstream.git"
  git -C "$REPO" config user.email pipeline@example.invalid
  git -C "$REPO" config user.name "Release pipeline test"
  git -C "$REPO" config commit.gpgsign false
  cd "$REPO"

  # The real scripts and configuration, with throwaway manifests and changelog.
  mkdir -p scripts/lib scripts/tests/release-pipeline packaging/flatpak/native src/crosshook-native/crates
  cp "$ROOT/.git-cliff.toml" .
  cp "$ROOT/scripts/"{prepare-release,render-release-notes,validate-release-notes,check-release-versions}.sh scripts/
  cp "$ROOT/scripts/appstream-releases.py" scripts/
  cp "$ROOT/scripts/lib/release-version.sh" scripts/lib/
  cp "$ROOT/$metainfo" "$metainfo"
  cp "$ROOT/packaging/flatpak/native/workspace.py" packaging/flatpak/native/
  for manifest in "${manifests[@]}"; do
    mkdir -p "$(dirname "$manifest")"
    if [[ "$manifest" == src/crosshook-native/Cargo.toml ]]; then
      # Reuse the real workspace and toolkit declarations. The stub members
      # need no dependencies or patched third-party packages.
      sed '/^\[patch\.crates-io\]/,$d' "$ROOT/$manifest" >"$manifest"
      sed -i '/^\[workspace.package\]/,+1 s/^version = .*/version = "0.6.1"/' "$manifest"
      continue
    fi
    crate="$(basename "$(dirname "$manifest")")"
    literal=true
    [[ "$manifest" =~ /crates/crosshook-(app|view-model|ui|widgets)/Cargo\.toml$ ]] && literal=false
    {
      if $literal; then
        printf '[package]\nname = "%s"\nversion = "0.6.1"\nedition = "2021"\n' "$crate"
      else
        printf '[package]\nname = "%s"\nversion.workspace = true\nedition = "2021"\n' "$crate"
      fi
    } >"$manifest"
    mkdir "$(dirname "$manifest")/src"
    touch "$(dirname "$manifest")/src/lib.rs"
  done
  cargo generate-lockfile --offline --manifest-path src/crosshook-native/Cargo.toml
  cp src/crosshook-native/Cargo.lock packaging/flatpak/native/Cargo.lock
  {
    head -5 "$ROOT/CHANGELOG.md"
    printf '## [v0.6.1] - 2026-10-23\n\n### Features\n\n- **baseline:** Feature before the pre-releases\n\n'
  } >CHANGELOG.md
  # shellcheck source=../../lib/release-version.sh
  source scripts/lib/release-version.sh
  echo WORK >WORK.txt
  git add -A
  commit "feat(baseline): Feature before the pre-releases"
  git tag -a v0.6.1 -m "Release v0.6.1"

  echo "## Release pipeline ($(git-cliff --version | awk '{print $2}'), $(appstreamcli --version | awk '{print $3}'))"
  echo "### Scheme"
  toml_pattern="$(sed -n 's/^ignore_tags = "\(.*\)"$/\1/p' .git-cliff.toml | sed 's/\\\\/\\/g')"
  expect_same "git-cliff ignore_tags equals the pre-release pattern" "-(alpha|beta|rc|spike)\.[0-9]+$" "$toml_pattern"
  expect_same "the pre-release pattern equals git-cliff's ignore_tags" "$toml_pattern" "$RELEASE_PRERELEASE_PATTERN"
  expect_same "appstream-releases.py uses the same pattern" "$RELEASE_PRERELEASE_PATTERN" \
    "$(python3 -c 'import re, sys; sys.path.insert(0, "scripts"); import importlib.util; spec = importlib.util.spec_from_file_location("a", "scripts/appstream-releases.py"); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); print(m.PRERELEASE.pattern)')"
  expect_ok "the shipped metainfo is valid" appstreamcli validate --no-net "$metainfo"
  expect_ok "the shipped release list is in order" python3 scripts/appstream-releases.py check --metainfo "$metainfo"
  expect_ok "the 8 scratch manifests declare 0.6.1" scripts/check-release-versions.sh v0.6.1

  echo "### Pre-releases"
  commit "feat(ui): Library shell for the first alpha"
  commit "fix(launch): Crash fix for the first alpha"
  commit "chore(release): Noise that no release notes should list"
  expect_ok "prepare-release.sh cuts v0.7.0-alpha.1" scripts/prepare-release.sh --tag v0.7.0-alpha.1
  expect_same "the release commit is chore(release): prepare v0.7.0-alpha.1" "chore(release): prepare v0.7.0-alpha.1" "$(git log -1 --format=%s)"
  expect_ok "v0.7.0-alpha.1 is an annotated tag" git cat-file -t v0.7.0-alpha.1
  expect_same "v0.7.0-alpha.1 points at the release commit" "$(git rev-parse HEAD)" "$(git rev-parse "v0.7.0-alpha.1^{commit}")"
  expect_ok "CHANGELOG.md is untouched by the pre-release" git diff --quiet v0.6.1 HEAD -- CHANGELOG.md
  expect_same "a pre-release commits the literal manifests, both locks and the metainfo" \
    "$(printf '%s\n' "$metainfo" src/crosshook-native/Cargo.toml src/crosshook-native/crates/crosshook-core/Cargo.toml \
      src/crosshook-native/crates/crosshook-cli/Cargo.toml src/crosshook-native/src-tauri/Cargo.toml \
      src/crosshook-native/Cargo.lock packaging/flatpak/native/Cargo.lock | sort | tr '\n' ' ' | sed 's/ $//')" \
    "$(git diff --name-only HEAD^ HEAD | sort | tr '\n' ' ' | sed 's/ $//')"
  expect_ok "the inherited manifests are untouched and still resolve to the version" \
    git diff --quiet v0.6.1 HEAD -- src/crosshook-native/crates/crosshook-app/Cargo.toml \
      src/crosshook-native/crates/crosshook-view-model/Cargo.toml src/crosshook-native/crates/crosshook-ui/Cargo.toml \
      src/crosshook-native/crates/crosshook-widgets/Cargo.toml
  expect_ok "the manifests declare 0.7.0-alpha.1" scripts/check-release-versions.sh v0.7.0-alpha.1
  expect_ok "both lockfiles carry the prerelease versions" diff src/crosshook-native/Cargo.lock packaging/flatpak/native/Cargo.lock
  expect_ok "the host lockfile resolves with --locked" cargo tree --manifest-path src/crosshook-native/Cargo.toml --locked
  expect_same "the alpha.1 notes cover the commits since v0.6.1 only" \
    "## [v0.7.0-alpha.1] - $(date -u +%F)|### Bug Fixes|- **launch:** Crash fix for the first alpha|### Features|- **ui:** Library shell for the first alpha" \
    "$(scripts/render-release-notes.sh v0.7.0-alpha.1 2>/dev/null | grep -vE '^$' | sed -E 's/ \(\[`[0-9a-f]+`\]\([^)]*\)\)//' | tr '\n' '|' | sed 's/|$//')"
  expect_ok "validate-release-notes.sh accepts the pre-release" scripts/validate-release-notes.sh v0.7.0-alpha.1
  expect_same "the alpha.1 entry is a development release on top of 0.6.1" \
    "0.7.0-alpha.1:development|$(git show v0.6.1:"$metainfo" | grep -o '<release version="[^"]*"' | head -1 | sed 's/<release version="\([^"]*\)"/\1:stable/')" \
    "$(release_versions | head -2 | tr '\n' '|' | sed 's/|$//')"
  expect_ok "the metainfo still validates after alpha.1" appstreamcli validate --no-net "$metainfo"

  commit "feat(ui): Hero detail for the second alpha"
  commit "fix(launch): Crash fix for the second alpha"
  expect_ok "prepare-release.sh cuts v0.7.0-alpha.2" scripts/prepare-release.sh --tag v0.7.0-alpha.2
  out="$(scripts/render-release-notes.sh v0.7.0-alpha.2)"
  grep -q 'Hero detail' <<<"$out" && pass "the alpha.2 notes list the alpha.2 commits" || fail "the alpha.2 notes lack the alpha.2 commits"
  if grep -qE 'Library shell|first alpha|Noise' <<<"$out"; then
    fail "the alpha.2 notes list commits of the alpha.1 range"
  else
    pass "the alpha.2 notes exclude the alpha.1 range"
  fi
  expect_ok "CHANGELOG.md is still untouched" git diff --quiet v0.6.1 HEAD -- CHANGELOG.md

  commit "feat(ui): Beta feature"
  expect_ok "prepare-release.sh cuts v0.7.0-beta.1" scripts/prepare-release.sh --tag v0.7.0-beta.1
  commit "feat(ui): Release candidate feature"
  expect_ok "prepare-release.sh cuts v0.7.0-rc.1" scripts/prepare-release.sh --tag v0.7.0-rc.1
  expect_same "development releases stack up newest first" \
    "0.7.0-rc.1:development 0.7.0-beta.1:development 0.7.0-alpha.2:development 0.7.0-alpha.1:development 0.6.1:stable" \
    "$(release_versions | head -5 | tr '\n' ' ' | sed 's/ $//')"
  expect_ok "the metainfo validates after the pre-releases" appstreamcli validate --no-net "$metainfo"

  echo "### Final release"
  commit "feat(ui): Final feature"
  commit "fix(launch): Final crash fix"
  expect_ok "prepare-release.sh cuts v0.7.0" scripts/prepare-release.sh --tag v0.7.0
  expect_same "CHANGELOG.md gains the v0.7.0 section on top of v0.6.1" "## [v0.7.0]|## [v0.6.1]" \
    "$(grep '^## \[' CHANGELOG.md | sed 's/ - .*//' | tr '\n' '|' | sed 's/|$//')"
  if grep -q '^## \[v0.7.0-' CHANGELOG.md; then
    fail "CHANGELOG.md has a pre-release section"
  else
    pass "CHANGELOG.md has no pre-release section"
  fi
  out="$(scripts/render-release-notes.sh v0.7.0)"
  for candidate in "Library shell" "Crash fix for the second alpha" "Beta feature" "Release candidate feature" "Final feature" "Final crash fix"; do
    grep -qF "$candidate" <<<"$out" && pass "the v0.7.0 notes include: $candidate" || fail "the v0.7.0 notes lack: $candidate"
  done
  if grep -qE 'Noise' <<<"$out"; then
    fail "the v0.7.0 notes list a chore commit"
  else
    pass "the v0.7.0 notes skip chore commits"
  fi
  expect_ok "validate-release-notes.sh accepts v0.7.0" scripts/validate-release-notes.sh v0.7.0
  expect_same "the final release lands under its own pre-releases (AppStream order)" \
    "0.7.0-rc.1:development 0.7.0-beta.1:development 0.7.0-alpha.2:development 0.7.0-alpha.1:development 0.7.0:stable 0.6.1:stable" \
    "$(release_versions | head -6 | tr '\n' ' ' | sed 's/ $//')"
  expect_ok "the metainfo validates after the final release" appstreamcli validate --no-net "$metainfo"
  expect_ok "the release list is in order" python3 scripts/appstream-releases.py check --metainfo "$metainfo" --version 0.7.0 --expect-type stable

  echo "### Tag order"
  expect_same "versionsort.suffix=- sorts alpha.1 < alpha.2 < beta.1 < rc.1 < 0.7.0" \
    "v0.6.1 v0.7.0-alpha.1 v0.7.0-alpha.2 v0.7.0-beta.1 v0.7.0-rc.1 v0.7.0" "$(tags_sorted -c versionsort.suffix=-)"
  expect_same "without it git puts the final release first (the bug the config avoids)" \
    "v0.6.1 v0.7.0 v0.7.0-alpha.1 v0.7.0-alpha.2 v0.7.0-beta.1 v0.7.0-rc.1" "$(tags_sorted)"
  for tag in v0.7.0-alpha.2 v0.7.0-beta.1 v0.7.0-rc.1 v0.7.0; do
    expect_same "versionsort and history agree on the tag before $tag" "$(release_previous_tag "$tag")" \
      "$(git describe --tags --abbrev=0 --match='v[0-9]*' "$tag^")"
  done
  expect_same "the tag before v0.7.0-alpha.1 is v0.6.1" "v0.6.1" "$(release_previous_tag v0.7.0-alpha.1)"

  echo "### Version check"
  for manifest in "${manifests[@]}"; do
    corrupt_manifest "$manifest"
    expect_fail "a wrong version in $manifest fails the check" "^$manifest declares 0\\.0\\.1, expected 0\\.7\\.0$" \
      scripts/check-release-versions.sh v0.7.0
    git restore --worktree -- "$manifest"
  done
  expect_ok "all manifests restored declare 0.7.0" scripts/check-release-versions.sh v0.7.0
  expect_fail "a tag outside the scheme is rejected" "not a release tag" scripts/check-release-versions.sh v0.7.0-test
  commit "feat(ui): Patch feature"
  corrupt_manifest src/crosshook-native/crates/crosshook-widgets/Cargo.toml
  git commit -qam "chore(test): commit a version the release sync cannot update"
  local head_before
  head_before="$(git rev-parse HEAD)"
  expect_fail "prepare-release.sh refuses a manifest that does not take the version" \
    "crosshook-widgets/Cargo.toml declares 0\\.0\\.1, expected 0\\.7\\.1" scripts/prepare-release.sh --tag v0.7.1
  expect_same "the failed run left no tag" "" "$(git tag --list v0.7.1)"
  expect_same "the failed run left the tree clean" "" "$(git status --porcelain)"
  expect_same "the failed run left HEAD alone" "$head_before" "$(git rev-parse HEAD)"
  git restore --source=HEAD^ --worktree -- src/crosshook-native/crates/crosshook-widgets/Cargo.toml
  git commit -qam "chore(test): restore the version"
  expect_ok "the manifests declare 0.7.0 again" scripts/check-release-versions.sh v0.7.0

  echo "### Validation"
  cp "$metainfo" "$W/metainfo.good"
  python3 - "$metainfo" <<'PY'
import re, sys
path = sys.argv[1]
text = open(path, encoding="utf-8").read()
text, n = re.subn(r'    <release version="0\.7\.0" [^\n]*\n.*?</release>\n', "", text, flags=re.S)
assert n == 1, n
open(path, "w", encoding="utf-8").write(text)
PY
  expect_fail "validate-release-notes.sh fails without the metainfo entry" "no release entry for 0.7.0" \
    scripts/validate-release-notes.sh v0.7.0
  cp "$W/metainfo.good" "$metainfo"
  sed -i 's/<release version="0.7.0" date="\([^"]*\)" type="stable"/<release version="0.7.0" date="\1" type="development"/' "$metainfo"
  expect_fail "validate-release-notes.sh fails with the wrong entry type" "0.7.0: type development, expected stable" \
    scripts/validate-release-notes.sh v0.7.0
  cp "$W/metainfo.good" "$metainfo"
  expect_fail "validate-release-notes.sh rejects a tag outside the scheme" "not a release tag" scripts/validate-release-notes.sh v0.7.0-test
  expect_fail "render-release-notes.sh fails for a final release without a section" "were not found" scripts/render-release-notes.sh v0.8.0
  write_semver_order_fixture "$W/semver-order.xml"
  expect_fail "appstreamcli rejects the final release above its own pre-releases" "releases-not-in-order" \
    appstreamcli validate --no-net "$W/semver-order.xml"
  expect_fail "the release-list check rejects it too" "releases not in order: 0.7.0 << 0.7.0-rc.1" \
    python3 scripts/appstream-releases.py check --metainfo "$W/semver-order.xml"

  echo "### Push"
  expect_ok "prepare-release.sh --push cuts v0.7.1 and pushes" scripts/prepare-release.sh --tag v0.7.1 --push
  expect_same "the remote branch is the release commit" "$(git rev-parse HEAD)" "$(git -C "$W/upstream.git" rev-parse refs/heads/main)"
  expect_same "the remote tag is the release tag" "$(git rev-parse v0.7.1)" "$(git -C "$W/upstream.git" rev-parse refs/tags/v0.7.1)"
  expect_ok "the pushed tree validates" git -C "$W/upstream.git" cat-file -e "refs/tags/v0.7.1^{commit}:$metainfo"

  echo
  echo "Failures: $FAILURES"
  ((FAILURES == 0))
}

main "$@"
