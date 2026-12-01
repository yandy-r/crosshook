#!/usr/bin/env bash
# Local rehearsal of the signed Flatpak repository (scripts/flatpak-repo.sh).
#
# Runs in the CI Flatpak image (Docker) against a repository served over
# loopback HTTP (like Pages; OSTree skips checksums for file:// sources) with a
# throwaway, passphrase-protected signing key that never leaves the
# container's temporary work directory. Real CrossHook release bundles are
# published to `stable` and `beta`, then a client checks:
#   - remote-add from crosshook.flatpakrepo and a signed install from stable;
#   - switching stable <-> beta keeps ~/.var/app data;
#   - updates arrive, and a repo-linked bundle install updates from the repo;
#   - migrating from a pre-repo bundle install keeps data;
#   - tampered objects, unsigned commits, other-key commits and a revoked key
#     are rejected, and the publisher refuses a revoked key;
#   - the pruned repository size, measured.
#
# Usage: scripts/tests/flatpak-repo/run.sh [--bundles DIR] [--keep DIR]
#   --bundles DIR  directory with CrossHook_<version>_amd64.flatpak bundles
#                  (default: download the six newest release bundles with gh)
#   --keep DIR     keep the container's work directory (throwaway keys included)
# Needs docker (and gh without --bundles). Not run in CI: it pulls a large
# image and real release bundles.
set -euo pipefail

IMAGE="ghcr.io/flathub-infra/flatpak-github-actions:gnome-50"
APP_ID="dev.crosshook.CrossHook"

host_main() {
  local root bundles="" work status=0 keep=""
  root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --bundles) bundles="$(cd "${2?--bundles needs a value}" && pwd)"; shift 2 ;;
      --keep) keep="${2?--keep needs a value}"; shift 2 ;;
      --help|-h) sed -n '2,22p' "${BASH_SOURCE[0]}"; exit 0 ;;
      *) echo "unknown argument: $1" >&2; exit 2 ;;
    esac
  done
  command -v docker >/dev/null || { echo "docker is required" >&2; exit 2; }
  work="$(mktemp -d)"
  if [[ -z "$bundles" ]]; then
    bundles="$work/release-bundles"
    mkdir -p "$bundles"
    gh release list --repo yandy-r/crosshook --limit 6 --json tagName --jq '.[].tagName' \
      | while IFS= read -r tag; do
        gh release download "$tag" --repo yandy-r/crosshook --pattern '*.flatpak' --dir "$bundles"
      done
  fi
  mkdir -p "$work/out"
  docker run --rm --privileged \
    -v "$root:/src:ro" -v "$bundles:/bundles:ro" -v "$work/out:/work" \
    "$IMAGE" bash /src/scripts/tests/flatpak-repo/run.sh --in-container || status=$?
  cat "$work/out/report.md" 2>/dev/null || true
  ((status == 0)) || tail -n 30 "$work/out/publish.log" 2>/dev/null || true
  if [[ -n "$keep" ]]; then
    mv "$work/out" "$keep"
    echo "work directory kept in $keep (root-owned; remove it with docker)" >&2
  fi
  # The container wrote as root; remove its files from inside the image.
  docker run --rm -v "$work/out:/work" "$IMAGE" sh -c 'rm -rf /work/* /work/.[!.]*' || true
  rm -rf "$work"
  exit "$status"
}

# ---- In the container ------------------------------------------------------

W=/work
BASE="http://127.0.0.1:8080"
REPORT="$W/report.md"
FAILURES=0

note() { printf '%s\n' "$*" | tee -a "$REPORT" >&2; }
pass() { note "- PASS: $*"; }
fail() { note "- FAIL: $*"; FAILURES=$((FAILURES + 1)); }

# client NAME CMD...: runs CMD with its own HOME, so its own --user installation.
client() {
  local name="$1"
  shift
  mkdir -p "$W/clients/$name"
  HOME="$W/clients/$name" XDG_DATA_HOME="$W/clients/$name/.local/share" "$@"
}

# expect_rejected NAME DESCRIPTION REGEX CMD...: CMD must fail with REGEX in its output.
expect_rejected() {
  local name="$1" what="$2" regex="$3" out
  shift 3
  if out="$(client "$name" "$@" 2>&1)"; then
    fail "$what: accepted"
  elif grep -qiE "$regex" <<<"$out"; then
    pass "$what: rejected ($(grep -iE "$regex" <<<"$out" | head -1 | cut -c1-160))"
  else
    fail "$what: failed for another reason: $(tail -1 <<<"$out")"
  fi
}

gen_key() { # gen_key HOME NAME PASSPHRASE -> prints fingerprint
  GNUPGHOME="$1" gpg --batch --pinentry-mode loopback --passphrase "$3" \
    --quick-gen-key "$2 <rehearsal@invalid>" rsa4096 sign 1d >/dev/null 2>&1
  GNUPGHOME="$1" gpg --batch --check-trustdb >/dev/null 2>&1
  GNUPGHOME="$1" gpg --batch --with-colons --list-secret-keys "=$2 <rehearsal@invalid>" 2>/dev/null | awk -F: '$1=="fpr"{print $10; exit}'
}

builddir_from_bundle() { # BUNDLE DEST
  local tmp ref
  tmp="$(mktemp -d)"
  ostree --repo="$tmp" init --mode=archive-z2
  flatpak build-import-bundle "$tmp" "$1" >/dev/null
  ref="$(ostree --repo="$tmp" refs | grep '^app/')"
  rm -rf "$2"
  ostree --repo="$tmp" checkout -U "$ref" "$2"
  rm -rf "$tmp"
}

# run_publish VERSION BRANCH BUILDDIR BUNDLE_OUT [EXTRA...]: publishes into site.next.
run_publish() {
  local version="$1" branch="$2" builddir="$3" bundle_out="$4"
  shift 4
  rm -rf "$W/site.next" "$bundle_out"
  # Relative --site-out and --bundle-out, as the workflow passes them.
  (cd "$W" && CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY="$SECRET_KEY" CROSSHOOK_FLATPAK_GPG_PASSPHRASE="$PASSPHRASE" \
    bash /src/scripts/flatpak-repo.sh publish --builddir "$builddir" --branch "$branch" \
    --version "$version" --site-out site.next --bundle-out "${bundle_out#"$W"/}" \
    --site-url "$BASE/site" --public-key "$PUB" "$@")
}

publish() { # VERSION BRANCH BUILDDIR [EXTRA...]: publishes and replaces the site.
  local version="$1" branch="$2" builddir="$3"
  shift 3
  run_publish "$version" "$branch" "$builddir" \
    "$W/out-bundles/CrossHook_${version}_${branch}.flatpak" "$@" >>"$W/publish.log" 2>&1 \
    || { tail -n 5 "$W/publish.log" >&2; return 1; }
  rm -rf "$W/site"
  mv "$W/site.next" "$W/site"
}

# expect_publish_refused DESCRIPTION REGEX VERSION BRANCH BUILDDIR [EXTRA...]
expect_publish_refused() {
  local what="$1" regex="$2" out
  shift 2
  if out="$(run_publish "$1" "$2" "$3" "$W/refused.flatpak" "${@:4}" 2>&1)"; then
    fail "$what: accepted"
  elif grep -qE "$regex" <<<"$out"; then
    pass "$what: refused ($(grep -E "$regex" <<<"$out" | head -1))"
  else
    fail "$what: failed for another reason: $(tail -1 <<<"$out")"
  fi
  rm -rf "$W/site.next" "$W/refused.flatpak"
}

installed_commit() { # CLIENT BRANCH
  client "$1" flatpak --user info --show-commit "$APP_ID//$2"
}

# client_on CLIENT SITE_DIR: CLIENT gets the genuine remote, then points it at SITE_DIR.
client_on() {
  client "$1" flatpak --user remote-add --if-not-exists crosshook "$BASE/site/crosshook.flatpakrepo"
  client "$1" flatpak --user remote-modify --url="$BASE/${2#"$W"/}/repo" crosshook
}

# expect_no_update CLIENT SITE_DIR DESCRIPTION: an installed client must not move
# to the tampered head (flatpak reports a bad summary as a non-fatal warning).
expect_no_update() {
  local before after out
  before="$(installed_commit "$1" stable)"
  client "$1" flatpak --user remote-modify --url="$BASE/${2#"$W"/}/repo" crosshook
  out="$(client "$1" flatpak --user update -y --noninteractive "$APP_ID//stable" 2>&1)" || true
  after="$(installed_commit "$1" stable)"
  client "$1" flatpak --user remote-modify --url="$BASE/site/repo" crosshook
  if [[ "$before" == "$after" ]]; then
    pass "$3 (update): refused, installed commit unchanged ($(grep -iE 'warning|error' <<<"$out" | head -1 | cut -c1-140))"
  else
    fail "$3 (update): client moved to $after"
  fi
}

NEXT_PATCH=100 # rehearsal versions 99.0.<n> are newer than every release bundle

tampered_copy() { # NAME -> prints the copy's path
  rm -rf "$W/evil-$1"
  cp -a "$W/site" "$W/evil-$1"
  printf '%s\n' "$W/evil-$1"
}

container_main() {
  local fpr evil_fpr key2 key3 bundle v obj data commit_before commit_after keyhome evilhome ref out
  : >"$REPORT"
  python3 -m http.server 8080 --bind 127.0.0.1 --directory "$W" >"$W/http.log" 2>&1 &
  until curl -s -o /dev/null "$BASE/"; do sleep 0.2; done
  note "## Flatpak repository rehearsal ($(flatpak --version), $(ostree --version | awk '/Version/{print "libostree " $2}'))"
  note ""
  mkdir -p "$W/keys" "$W/builds" "$W/out-bundles"
  keyhome="$(mktemp -d /tmp/chkey.XXXXXX)"
  evilhome="$(mktemp -d /tmp/chevil.XXXXXX)"
  chmod 700 "$keyhome" "$evilhome"
  PASSPHRASE="$(head -c 24 /dev/urandom | base64)"
  fpr="$(gen_key "$keyhome" "CrossHook rehearsal (throwaway)" "$PASSPHRASE")"
  evil_fpr="$(gen_key "$evilhome" "Attacker (throwaway)" "")"
  PUB="$W/keys/crosshook.gpg"
  GNUPGHOME="$keyhome" gpg --batch --export "$fpr" >"$PUB"
  SECRET_KEY="$(GNUPGHOME="$keyhome" gpg --batch --pinentry-mode loopback --passphrase "$PASSPHRASE" \
    --armor --export-secret-keys "$fpr")"

  mapfile -t BUNDLES < <(find /bundles -name 'CrossHook_*_amd64.flatpak' | sort -V)
  ((${#BUNDLES[@]} >= 3)) || { note "need at least 3 release bundles"; exit 2; }
  for bundle in "${BUNDLES[@]}"; do
    v="$(basename "$bundle" | sed -E 's/^CrossHook_(.*)_amd64\.flatpak$/\1/')"
    builddir_from_bundle "$bundle" "$W/builds/$v"
  done
  VERSIONS=()
  for bundle in "${BUNDLES[@]}"; do
    VERSIONS+=("$(basename "$bundle" | sed -E 's/^CrossHook_(.*)_amd64\.flatpak$/\1/')")
  done

  note "### Publish"
  expect_publish_refused "first publish without --bootstrap" 'pass --bootstrap only' \
    "${VERSIONS[0]}" stable "$W/builds/${VERSIONS[0]}"
  publish "${VERSIONS[0]}" stable "$W/builds/${VERSIONS[0]}" --bootstrap
  for v in "${VERSIONS[@]:1}"; do
    publish "$v" stable "$W/builds/$v"
  done
  for v in "${VERSIONS[@]: -3}"; do
    publish "$v" beta "$W/builds/$v"
  done
  pass "published ${#VERSIONS[@]} releases to stable and 3 to beta (signed, deltas, pruned)"
  expect_publish_refused "--bootstrap over a live repository" 'already live' \
    "${VERSIONS[-1]}" stable "$W/builds/${VERSIONS[-1]}" --bootstrap
  expect_publish_refused "older version than the published stable" 'is not newer' \
    "${VERSIONS[0]}" stable "$W/builds/${VERSIONS[0]}"
  expect_publish_refused "branch outside BRANCHES" 'is not one of' \
    "${VERSIONS[-1]}" nightly "$W/builds/${VERSIONS[-1]}"
  GNUPGHOME="$evilhome" gpg --batch --export "$evil_fpr" >"$W/keys/other.gpg"
  expect_publish_refused "signing secret that does not match the committed key" 'no secret key' \
    "${VERSIONS[-1]}" stable "$W/builds/${VERSIONS[-1]}" --public-key "$W/keys/other.gpg"
  GNUPGHOME="$evilhome" gpg --batch --pinentry-mode loopback --passphrase '' \
    --armor --export-secret-keys "$evil_fpr" >"$W/keys/secret-in-public.asc"
  expect_publish_refused "public key file holding secret material" 'secret key material' \
    "${VERSIONS[-1]}" stable "$W/builds/${VERSIONS[-1]}" --public-key "$W/keys/secret-in-public.asc"
  v="$PASSPHRASE"
  PASSPHRASE="wrong-$v"
  expect_publish_refused "wrong passphrase" 'cannot sign' \
    "${VERSIONS[-1]}" stable "$W/builds/${VERSIONS[-1]}"
  PASSPHRASE="$v"

  note "### Client"
  data="$W/clients/a/.var/app/$APP_ID/config/crosshook"
  client a flatpak --user remote-add --if-not-exists crosshook "$BASE/site/crosshook.flatpakrepo"
  grep -q 'gpg-verify=true' "$W/clients/a/.local/share/flatpak/repo/config" \
    && pass "remote-add from crosshook.flatpakrepo enables GPG verification" \
    || fail "remote has no gpg-verify=true"
  if client a flatpak --user install -y --noninteractive crosshook "$APP_ID//stable" >/dev/null; then
    pass "signed install from stable ($(client a flatpak --user info "$APP_ID//stable" | awk '/Subject:/{$1=""; print}'))"
  else
    fail "install from stable"
  fi
  mkdir -p "$data"
  printf 'theme = "rehearsal"\n' >"$data/settings.toml"
  client a flatpak --user install -y --noninteractive crosshook "$APP_ID//beta" >/dev/null
  client a flatpak --user make-current "$APP_ID" beta >/dev/null
  client a flatpak --user make-current "$APP_ID" stable >/dev/null
  client a flatpak --user uninstall -y --noninteractive "$APP_ID//beta" >/dev/null
  [[ -f "$data/settings.toml" ]] && pass "switch stable -> beta -> stable and uninstall beta keep ~/.var/app data" \
    || fail "branch switch lost ~/.var/app data"

  commit_before="$(installed_commit a stable)"
  cp -a "$W/builds/${VERSIONS[-1]}" "$W/builds/next"
  printf 'rehearsal update\n' >"$W/builds/next/files/share/crosshook-rehearsal-update"
  publish "99.0.$((++NEXT_PATCH))" stable "$W/builds/next"
  client a flatpak --user update -y --noninteractive "$APP_ID//stable" >/dev/null
  commit_after="$(installed_commit a stable)"
  [[ "$commit_before" != "$commit_after" ]] && pass "update from stable arrives and verifies" \
    || fail "update did not change the installed commit"

  note "### Bundles"
  client b flatpak --user install -y --noninteractive --bundle \
    "$W/out-bundles/CrossHook_${VERSIONS[-1]}_stable.flatpak" >/dev/null
  commit_before="$(installed_commit b stable)"
  client b flatpak --user update -y --noninteractive "$APP_ID//stable" >/dev/null
  commit_after="$(installed_commit b stable)"
  [[ "$commit_before" != "$commit_after" && "$commit_after" == "$(installed_commit a stable)" ]] \
    && pass "repo-linked bundle installs (signature required) and updates from the repo; remote: $(client b flatpak --user remotes --columns=name,url | tr '\t' ' ' | paste -sd ';')" \
    || fail "repo-linked bundle did not update from the repo"

  data="$W/clients/c/.var/app/$APP_ID"
  client c flatpak --user install -y --noninteractive --bundle "${BUNDLES[-1]}" >/dev/null
  mkdir -p "$data/config/crosshook/profiles" "$data/data/crosshook"
  printf 'name = "Rehearsal"\n' >"$data/config/crosshook/profiles/rehearsal.toml"
  printf 'theme = "rehearsal"\n' >"$data/config/crosshook/settings.toml"
  printf 'metadata\n' >"$data/data/crosshook/metadata.db"
  client c flatpak --user remote-add --if-not-exists crosshook "$BASE/site/crosshook.flatpakrepo"
  client c flatpak --user install -y --noninteractive crosshook "$APP_ID//stable" >/dev/null
  client c flatpak --user make-current "$APP_ID" stable >/dev/null
  client c flatpak --user uninstall -y --noninteractive "$APP_ID//master" >/dev/null
  if [[ -f "$data/config/crosshook/profiles/rehearsal.toml" && -f "$data/config/crosshook/settings.toml" \
    && -f "$data/data/crosshook/metadata.db" ]] \
    && client c flatpak --user list --app --columns=ref,origin | grep -q "stable.*crosshook"; then
    pass "migration from a ${VERSIONS[-1]} release bundle (branch master) to crosshook//stable keeps profiles, settings and metadata; remotes left: $(client c flatpak --user remotes --columns=name | paste -sd ' ')"
  else
    fail "bundle migration"
  fi

  note "### Tampering"
  # Fresh clients install straight from each tampered copy, served over HTTP
  # like Pages (OSTree trusts file:// sources and skips checksums there).
  obj="$(tampered_copy object)"
  rm -rf "$obj/repo/deltas" "$obj/repo/delta-indexes"
  v="$(ostree --repo="$W/site/repo" ls -C "app/$APP_ID/x86_64/stable" /files/bin/crosshook-native | awk '{print $5}')"
  printf 'X' | dd of="$obj/repo/objects/${v:0:2}/${v:2}.filez" bs=1 seek=4096 conv=notrunc status=none
  client_on d "$obj"
  expect_rejected d "tampered file object (the app binary)" 'checksum|corrupt|invalid' \
    flatpak --user install -y --noninteractive crosshook "$APP_ID//stable"

  obj="$(tampered_copy delta)"
  find "$obj/repo/deltas" -type f -name '[0-9]*' -exec sh -c \
    'printf X | dd of="$1" bs=1 seek=64 conv=notrunc status=none' _ {} \;
  client_on e "$obj"
  if out="$(client e flatpak --user install -y --noninteractive crosshook "$APP_ID//stable" 2>&1)"; then
    if [[ "$(installed_commit e stable)" == "$(ostree --repo="$W/site/repo" rev-parse "app/$APP_ID/x86_64/stable")" ]] \
      && client e ostree --repo="$W/clients/e/.local/share/flatpak/repo" fsck >/dev/null 2>&1; then
      pass "tampered static deltas: corrupt parts discarded, genuine commit installed and fsck-clean"
    else
      fail "tampered static deltas: installed content does not verify"
    fi
  elif grep -qiE 'checksum|corrupt|invalid|delta' <<<"$out"; then
    pass "tampered static deltas: rejected ($(grep -iE 'checksum|corrupt|invalid|delta' <<<"$out" | head -1 | cut -c1-160))"
  else
    fail "tampered static deltas: failed for another reason: $(tail -1 <<<"$out")"
  fi

  obj="$(tampered_copy unsigned)"
  printf 'unsigned\n' >"$W/builds/next/files/share/crosshook-rehearsal-update"
  flatpak build-export --no-update-summary "$obj/repo" "$W/builds/next" stable >/dev/null 2>&1
  rm -f "$obj"/repo/summary*.sig
  flatpak build-update-repo "$obj/repo" >/dev/null 2>&1
  client_on f "$obj"
  expect_rejected f "unsigned commit and summary (fresh install)" 'gpg|signature|sign' \
    flatpak --user install -y --noninteractive crosshook "$APP_ID//stable"
  expect_no_update a "$obj" "unsigned commit and summary"

  obj="$(tampered_copy otherkey)"
  printf 'other key\n' >"$W/builds/next/files/share/crosshook-rehearsal-update"
  flatpak build-export --gpg-sign="$evil_fpr" --gpg-homedir="$evilhome" --no-update-summary \
    "$obj/repo" "$W/builds/next" stable >/dev/null 2>&1
  flatpak build-update-repo --gpg-sign="$evil_fpr" --gpg-homedir="$evilhome" "$obj/repo" >/dev/null 2>&1
  client_on g "$obj"
  expect_rejected g "commit and summary signed by another key (fresh install)" 'gpg|signature|sign|trusted' \
    flatpak --user install -y --noninteractive crosshook "$APP_ID//stable"
  expect_no_update a "$obj" "commit and summary signed by another key"

  note "### Key rotation"
  key2="$(gen_key "$keyhome" "CrossHook rehearsal rotated (throwaway)" "$PASSPHRASE")"
  GNUPGHOME="$keyhome" gpg --batch --export "$key2" >"$W/keys/key2.gpg"
  GNUPGHOME="$keyhome" gpg --batch --export "$fpr" "$key2" >"$W/keys/both.gpg"
  SECRET_KEY="$(GNUPGHOME="$keyhome" gpg --batch --pinentry-mode loopback --passphrase "$PASSPHRASE" \
    --armor --export-secret-keys "$fpr" "$key2")"
  PUB="$W/keys/both.gpg"
  publish "99.0.$((++NEXT_PATCH))" stable "$W/builds/next"
  v=0
  while IFS= read -r ref; do
    while IFS= read -r commit_after; do
      grep -q "key ID ${key2: -16}" <<<"$(ostree --repo="$W/site/repo" show "$commit_after" 2>&1)" || v=1
    done < <(ostree --repo="$W/site/repo" log "$ref" | awk '$1 == "commit" { print $2 }')
  done < <(ostree --repo="$W/site/repo" refs)
  if ((v == 0)); then
    pass "rotation step 1 (both keys): every kept commit also signed by the new key"
  else
    fail "rotation step 1: some kept commits lack the new key's signature"
  fi
  client a flatpak --user remote-modify --gpg-import="$W/keys/key2.gpg" crosshook
  SECRET_KEY="$(GNUPGHOME="$keyhome" gpg --batch --pinentry-mode loopback --passphrase "$PASSPHRASE" \
    --armor --export-secret-keys "$key2")"
  PUB="$W/keys/key2.gpg"
  if publish "99.0.$((++NEXT_PATCH))" stable "$W/builds/next"; then
    pass "rotation step 2 (new key only): the history mirrors and verifies with the new key alone"
  else
    fail "rotation step 2 publish"
  fi
  commit_before="$(installed_commit a stable)"
  client a flatpak --user update -y --noninteractive "$APP_ID//stable" >/dev/null 2>&1 || true
  if [[ "$(installed_commit a stable)" != "$commit_before" ]]; then
    pass "a client that imported the new key updates after rotation"
  else
    fail "a client with the new key did not update after rotation"
  fi
  client h flatpak --user remote-add --if-not-exists crosshook "$BASE/site/crosshook.flatpakrepo"
  if client h flatpak --user install -y --noninteractive crosshook "$APP_ID//stable" >/dev/null 2>&1; then
    pass "fresh install (static deltas) from the rotated crosshook.flatpakrepo"
  else
    fail "fresh install after rotation"
  fi

  note "### Size (full history, before the revocation reset)"
  note "$(ostree --repo="$W/site/repo" refs | sort | while IFS= read -r ref; do
    printf -- '- %s: %s commits\n' "$ref" "$(ostree --repo="$W/site/repo" log "$ref" | grep -c '^commit ')"
  done)"
  note "- deltas: $(du -sh "$W/site/repo/deltas" | cut -f1), objects: $(du -sh "$W/site/repo/objects" | cut -f1), whole site: $(du -sh "$W/site" | cut -f1) ($(du -sb "$W/site" | cut -f1) bytes)"
  note "- input bundles: $(du -ch "${BUNDLES[@]}" | tail -1 | cut -f1) for ${#BUNDLES[@]} releases"

  note "### Live verification"
  v="$(ostree --repo="$W/site/repo" rev-parse "app/$APP_ID/x86_64/stable")"
  obj="$(sha256sum "$W/site/repo/summary" | cut -d' ' -f1)"
  if bash /src/scripts/flatpak-repo.sh verify-live --branch stable --head "$v" --summary-sha256 "$obj" \
    --timeout 0 --site-url "$BASE/site" >/dev/null 2>&1; then
    pass "verify-live accepts the served head and summary"
  else
    fail "verify-live rejected the served site"
  fi
  if bash /src/scripts/flatpak-repo.sh verify-live --branch stable --head "${obj}" --summary-sha256 "$obj" \
    --timeout 0 --site-url "$BASE/site" >/dev/null 2>&1; then
    fail "verify-live accepted a head the site does not serve"
  else
    pass "verify-live fails when the site serves another head (stale CDN)"
  fi

  note "### Revocation"
  sed 's/^:-----BEGIN/-----BEGIN/' "$keyhome/openpgp-revocs.d/$key2.rev" \
    | GNUPGHOME="$keyhome" gpg --batch --import >/dev/null 2>&1
  GNUPGHOME="$keyhome" gpg --batch --export "$key2" >"$W/keys/revoked.gpg"
  client r flatpak --user remote-add --if-not-exists crosshook "$BASE/site/crosshook.flatpakrepo"
  client r flatpak --user remote-modify --gpg-import="$W/keys/revoked.gpg" crosshook
  expect_rejected r "install after importing the key's revocation" 'gpg|signature|sign|revoked' \
    flatpak --user install -y --noninteractive crosshook "$APP_ID//stable"
  expect_publish_refused "publish with only a revoked key" 'no valid' \
    "99.0.$((++NEXT_PATCH))" stable "$W/builds/next" --public-key "$W/keys/revoked.gpg"
  key3="$(gen_key "$keyhome" "CrossHook rehearsal replacement (throwaway)" "$PASSPHRASE")"
  GNUPGHOME="$keyhome" gpg --batch --export "$key3" "$key2" >"$W/keys/key3.gpg"
  SECRET_KEY="$(GNUPGHOME="$keyhome" gpg --batch --pinentry-mode loopback --passphrase "$PASSPHRASE" \
    --armor --export-secret-keys "$key3")"
  PUB="$W/keys/key3.gpg"
  expect_publish_refused "keeping a history signed by the revoked key" '^error:.*(GPG|gpg|[Ss]ignature|revoked)' \
    "99.0.$((++NEXT_PATCH))" stable "$W/builds/next"
  if publish "99.0.$((++NEXT_PATCH))" stable "$W/builds/next" --reset; then
    pass "--reset starts a new history signed by the replacement key"
  else
    fail "--reset publish"
  fi
  commit_before="$(installed_commit a stable)"
  client a flatpak --user remote-modify --gpg-import="$W/keys/key3.gpg" crosshook
  client a flatpak --user update -y --noninteractive "$APP_ID//stable" >/dev/null 2>&1 || true
  if [[ "$(installed_commit a stable)" != "$commit_before" ]]; then
    pass "a client that imports the new keyring (replacement key + revocation) updates to the new history"
  else
    fail "the client did not update to the reset history"
  fi

  note ""
  note "Failures: $FAILURES"
  ((FAILURES == 0))
}

if [[ "${1-}" == --in-container ]]; then
  container_main
else
  host_main "$@"
fi
