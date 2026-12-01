#!/usr/bin/env bash
# Publish CrossHook to its GPG-signed Flatpak (OSTree) repository.
#
# The repository is a static site (GitHub Pages). Each publish rebuilds the
# whole site from the live one:
#   1. mirror the live repo, verifying every commit and the summary against
#      the committed public key (packaging/flatpak/crosshook.gpg);
#   2. `flatpak build-export --gpg-sign` the new build onto a branch;
#   3. `flatpak build-update-repo --generate-static-deltas --prune
#      --prune-depth=N --gpg-sign`;
#   4. build a repo-linked bundle (`--repo-url`, `--gpg-keys`);
#   5. write the site (repo/, .flatpakrepo, one .flatpakref per branch, the
#      public key), re-verify it with the public key alone, and enforce the
#      Pages size budget.
#
# Signing material comes only from the environment, never from arguments:
#   CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY  armored secret key(s)
#   CROSSHOOK_FLATPAK_GPG_PASSPHRASE   passphrase (may be empty)
# They are moved into unexported variables before anything else runs (no
# child process inherits them) and imported into a throwaway GNUPGHOME that
# is deleted on exit.
# Settings: packaging/flatpak/ostree-repo.conf. Docs: packaging/flatpak/README.md.
set -euo pipefail

SECRET_KEYS="${CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY-}"
SECRET_PASSPHRASE="${CROSSHOOK_FLATPAK_GPG_PASSPHRASE-}"
unset CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY CROSSHOOK_FLATPAK_GPG_PASSPHRASE

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FLATPAK_DIR="$ROOT_DIR/packaging/flatpak"
CONF_FILE="$FLATPAK_DIR/ostree-repo.conf"
PUBLIC_KEY="$FLATPAK_DIR/crosshook.gpg"
CONF_KEYS=(APP_ID ARCH REMOTE_NAME SITE_URL REPO_TITLE REPO_COMMENT HOMEPAGE BRANCHES
  DEFAULT_BRANCH PRUNE_DEPTH SIZE_BUDGET_MB RUNTIME_REPO)

WORK_DIR=""
GPG_HOME=""
SIGNER_KEYIDS=()

# shellcheck source=lib/flatpak-repo-gpg.sh
source "$ROOT_DIR/scripts/lib/flatpak-repo-gpg.sh"
# shellcheck source=lib/flatpak-repo-site.sh
source "$ROOT_DIR/scripts/lib/flatpak-repo-site.sh"

usage() {
  cat <<'EOF'
Usage:
  scripts/flatpak-repo.sh descriptors --out DIR [--site-url URL] [--public-key FILE]
  scripts/flatpak-repo.sh publish --builddir DIR --branch BRANCH --version VERSION
                                  --site-out DIR --bundle-out FILE
                                  [--bootstrap | --reset] [--allow-downgrade]
                                  [--site-url URL] [--public-key FILE]
  scripts/flatpak-repo.sh verify-live --branch BRANCH --head COMMIT --summary-sha256 SHA
                                      [--timeout SECONDS] [--site-url URL]

descriptors  Render crosshook.flatpakrepo and one crosshook-<branch>.flatpakref
             per branch into DIR.
publish      Mirror the live repo, sign and export BUILDDIR onto BRANCH, update
             and prune the repo, and write the new site to --site-out and a
             repo-linked bundle to --bundle-out. --bootstrap is required for
             the first publish (no live repo yet) and refused afterwards.
             --reset discards the live history and starts a new one (after a
             signing key revocation). VERSION must be newer than the branch's
             published version unless --allow-downgrade.
verify-live  Wait until the live site serves COMMIT as BRANCH's head and the
             summary with SHA (CDN caches converge), or fail at the timeout.

--site-url overrides SITE_URL from packaging/flatpak/ostree-repo.conf
(https://; local rehearsals may also use loopback http:// or file://).
Environment (publish): CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY, CROSSHOOK_FLATPAK_GPG_PASSPHRASE.
EOF
}

die() {
  echo "Error: $*" >&2
  exit 1
}

log() {
  echo "[flatpak-repo] $*" >&2
}

cleanup() {
  if [[ -n "$GPG_HOME" && -d "$GPG_HOME" ]]; then
    GNUPGHOME="$GPG_HOME" gpgconf --kill all >/dev/null 2>&1 || true
    rm -rf "$GPG_HOME"
  fi
  [[ -n "$WORK_DIR" ]] && rm -rf "$WORK_DIR"
  return 0
}
trap cleanup EXIT

# ---- Settings --------------------------------------------------------------

load_conf() {
  local line key value
  [[ -f "$CONF_FILE" ]] || die "settings not found: $CONF_FILE"
  while IFS= read -r line || [[ -n "$line" ]]; do
    [[ -z "$line" || "$line" == \#* ]] && continue
    [[ "$line" =~ ^([A-Z_]+)=(.*)$ ]] || die "bad line in $CONF_FILE: $line"
    key="${BASH_REMATCH[1]}"
    value="${BASH_REMATCH[2]}"
    [[ " ${CONF_KEYS[*]} " == *" $key "* ]] || die "unknown setting in $CONF_FILE: $key"
    printf -v "CONF_$key" '%s' "$value"
  done <"$CONF_FILE"
  for key in "${CONF_KEYS[@]}"; do
    value="CONF_$key"
    [[ -n "${!value-}" ]] || die "missing setting in $CONF_FILE: $key"
  done
  [[ "$CONF_APP_ID" =~ ^[A-Za-z][A-Za-z0-9_-]*(\.[A-Za-z][A-Za-z0-9_-]*)+$ ]] \
    || die "APP_ID is not a valid application ID: $CONF_APP_ID"
  [[ "$CONF_ARCH" =~ ^[a-z0-9_]+$ ]] || die "invalid ARCH: $CONF_ARCH"
  [[ "$CONF_PRUNE_DEPTH" =~ ^[1-9][0-9]*$ ]] || die "PRUNE_DEPTH must be a positive integer"
  [[ "$CONF_SIZE_BUDGET_MB" =~ ^[1-9][0-9]*$ ]] || die "SIZE_BUDGET_MB must be a positive integer"
  for key in $CONF_BRANCHES; do
    [[ "$key" =~ ^[a-z0-9][a-z0-9._-]*$ ]] || die "invalid branch name in BRANCHES: $key"
  done
  is_branch "$CONF_DEFAULT_BRANCH" || die "DEFAULT_BRANCH is not listed in BRANCHES"
  check_url "$CONF_SITE_URL" https
  check_url "$CONF_HOMEPAGE" https
  check_url "$CONF_RUNTIME_REPO" https
}

is_branch() {
  [[ " $CONF_BRANCHES " == *" $1 "* ]]
}

# check_url URL https|any — https only, or also loopback http:// and file://
# for local rehearsals (scripts/tests/flatpak-repo/run.sh).
check_url() {
  [[ "$1" =~ ^https://[A-Za-z0-9.-]+(:[0-9]+)?(/[A-Za-z0-9._~/-]*)?$ ]] && return 0
  if [[ "$2" == any ]]; then
    [[ "$1" =~ ^http://(127\.0\.0\.1|localhost)(:[0-9]+)?(/[A-Za-z0-9._~/-]*)?$ ]] && return 0
    [[ "$1" =~ ^file:///[A-Za-z0-9._~/-]+$ ]] && return 0
  fi
  die "URL not allowed: $1"
}

# ---- Repository ------------------------------------------------------------

# live_repo_exists URL: 0 when a repo is served at URL, 1 when there is none.
live_repo_exists() {
  local url="$1" code
  if [[ "$url" == file://* ]]; then
    [[ -f "${url#file://}/config" ]]
    return
  fi
  code="$(curl -sS -o /dev/null -w '%{http_code}' --retry 3 --max-time 60 "$url/config")" \
    || die "cannot reach $url"
  case "$code" in
    200) return 0 ;;
    404) return 1 ;;
    *) die "unexpected HTTP $code from $url/config" ;;
  esac
}

# mirror_live_repo REPO URL PUBKEY HISTORY: verified mirror of every ref and
# its pruned history. HISTORY: keep (default), bootstrap (first publish) or
# reset (new history after a key revocation).
mirror_live_repo() {
  local repo="$1" url="$2" pubkey="$3" history="$4"
  ostree --repo="$repo" init --mode=archive-z2
  if live_repo_exists "$url"; then
    [[ "$history" != bootstrap ]] || die "--bootstrap given, but a repository is already live at $url"
    if [[ "$history" == reset ]]; then
      log "resetting: the live history at $url is discarded"
      return 0
    fi
    log "mirroring $url (signatures verified against the committed key)"
    ostree --repo="$repo" remote add --set=gpg-verify=true --set=gpg-verify-summary=true \
      --gpg-import="$pubkey" live "$url"
    ostree --repo="$repo" pull --mirror --depth=-1 live
    ostree --repo="$repo" remote delete live
    rm -f "$repo"/live.trustedkeys.gpg
  else
    [[ "$history" == bootstrap ]] || die "no repository at $url; pass --bootstrap only for the first publish"
    log "bootstrapping a new repository"
  fi
}

# commits_of REPO: every commit kept in REPO's history, one per line.
commits_of() {
  local refs ref log
  refs="$(ostree --repo="$1" refs)" || die "cannot list refs of $1"
  for ref in $refs; do
    log="$(ostree --repo="$1" log "$ref")" || die "cannot read the history of $ref"
    awk '$1 == "commit" { print $2 }' <<<"$log"
  done
}

# sign_history REPO: every kept commit carries a signature from every signing
# key, so a rotated-in key verifies the whole history.
sign_history() {
  local repo="$1" commits commit missing i
  commits="$(commits_of "$repo")"
  while IFS= read -r commit; do
    [[ -n "$commit" ]] || continue
    missing="$(missing_signers "$repo" "$commit")"
    [[ -z "$missing" ]] && continue
    for i in "${!SIGNER_KEYIDS[@]}"; do
      grep -qx "${SIGNER_KEYIDS[i]}" <<<"$missing" || continue
      log "adding a signature by ${SIGNING_FPRS[i]} to $commit"
      ostree --repo="$repo" gpg-sign --gpg-homedir="$GNUPGHOME" "$commit" "${SIGNING_FPRS[i]}"
    done
    missing="$(missing_signers "$repo" "$commit")"
    [[ -z "$missing" ]] || die "commit $commit still lacks signatures by: $missing"
  done <<<"$commits"
}

# published_version REPO REF: the version in REF's head subject, or nothing
# when REF does not exist.
published_version() {
  local subject
  ostree --repo="$1" rev-parse "$2" >/dev/null 2>&1 || return 0
  subject="$(ostree --repo="$1" show "$2" | awk '/^    / { sub(/^ +/, ""); print; exit }')"
  [[ "$subject" == "$CONF_APP_ID "* ]] || die "cannot read the published version of $2 (subject: $subject)"
  printf '%s\n' "${subject#"$CONF_APP_ID "}"
}

# version_gt A B: A is newer than B (SemVer precedence; build metadata ignored).
version_gt() {
  local a="${1%%+*}" b="${2%%+*}" pa="" pb="" i
  local -a ca cb
  [[ "$a" == *-* ]] && pa="${a#*-}"
  [[ "$b" == *-* ]] && pb="${b#*-}"
  IFS=. read -r -a ca <<<"${a%%-*}"
  IFS=. read -r -a cb <<<"${b%%-*}"
  for i in 0 1 2; do
    ((10#${ca[i]:-0} > 10#${cb[i]:-0})) && return 0
    ((10#${ca[i]:-0} < 10#${cb[i]:-0})) && return 1
  done
  [[ -z "$pa" && -n "$pb" ]] && return 0
  [[ -z "$pa" || "$pa" == "$pb" ]] && return 1
  [[ -n "$pb" && "$(printf '%s\n%s\n' "$pa" "$pb" | sort -V | tail -1)" == "$pa" ]]
}

# self_check SITE PUBKEY REF: the published site verifies with the public key
# alone, and REF's head carries a signature from every signing key.
self_check() {
  local site ref="$3" pubkey="$2" check="$WORK_DIR/self-check" missing
  site="$(realpath "$1")"
  ostree --repo="$check" init --mode=archive-z2
  ostree --repo="$check" remote add --set=gpg-verify=true --set=gpg-verify-summary=true \
    --gpg-import="$pubkey" self "file://$site/repo"
  ostree --repo="$check" pull --mirror --commit-metadata-only --depth=-1 self \
    || die "self-check failed: the new site does not verify with the committed key"
  missing="$(missing_signers "$site/repo" "$(ostree --repo="$site/repo" rev-parse "$ref")")"
  [[ -z "$missing" ]] || die "self-check failed: $ref lacks signatures by: $missing"
}

# ---- Commands --------------------------------------------------------------

init_common() {
  load_conf
  SITE_URL="${SITE_URL_OVERRIDE:-$CONF_SITE_URL}"
  SITE_URL="${SITE_URL%/}"
  check_url "$SITE_URL" any
  REPO_URL="$SITE_URL/repo"
  WORK_DIR="$(mktemp -d)"
  PUBKEY_BIN="$WORK_DIR/crosshook.gpg"
  mapfile -t SIGNING_FPRS < <(prepare_public_key "$PUBLIC_KEY" "$PUBKEY_BIN")
  ((${#SIGNING_FPRS[@]} > 0)) || die "no valid (unrevoked, unexpired) key in $PUBLIC_KEY"
  # shellcheck disable=SC2034 # read by render() in lib/flatpak-repo-site.sh
  GPG_KEY_B64="$(base64 -w0 "$PUBKEY_BIN")"
}

cmd_descriptors() {
  [[ -n "$OUT_DIR" ]] || die "--out is required"
  init_common
  mkdir -p "$OUT_DIR"
  # shellcheck disable=SC2086 # BRANCHES is a validated word list
  write_descriptors "$OUT_DIR" $CONF_BRANCHES
  log "wrote descriptors to $OUT_DIR"
}

cmd_publish() {
  local repo sign_args=() fpr metadata ref current branch published=()
  [[ -n "$BUILDDIR" && -n "$BRANCH" && -n "$VERSION" && -n "$SITE_OUT" && -n "$BUNDLE_OUT" ]] \
    || die "publish needs --builddir, --branch, --version, --site-out and --bundle-out"
  # Absolute paths: file:// URLs and later directory changes need them.
  BUILDDIR="$(realpath -m "$BUILDDIR")" SITE_OUT="$(realpath -m "$SITE_OUT")"
  BUNDLE_OUT="$(realpath -m "$BUNDLE_OUT")" PUBLIC_KEY="$(realpath -m "$PUBLIC_KEY")"
  init_common
  is_branch "$BRANCH" || die "branch '$BRANCH' is not one of: $CONF_BRANCHES"
  [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?(\+[0-9A-Za-z.]+)?$ ]] \
    || die "invalid version (want X.Y.Z[-pre][+build]): $VERSION"
  metadata="$BUILDDIR/metadata"
  [[ -f "$metadata" && -d "$BUILDDIR/files" ]] || die "not a finished Flatpak build directory: $BUILDDIR"
  grep -qx "name=$CONF_APP_ID" "$metadata" || die "$BUILDDIR is not a build of $CONF_APP_ID"
  [[ ! -e "$SITE_OUT" ]] || [[ -d "$SITE_OUT" && -z "$(ls -A "$SITE_OUT")" ]] \
    || die "--site-out must be a new or empty directory: $SITE_OUT"
  [[ ! -e "$BUNDLE_OUT" ]] || die "--bundle-out already exists: $BUNDLE_OUT"

  setup_signing "$SECRET_KEYS" "$SECRET_PASSPHRASE" "${SIGNING_FPRS[@]}"
  SECRET_KEYS="" SECRET_PASSPHRASE=""
  for fpr in "${SIGNING_FPRS[@]}"; do
    sign_args+=("--gpg-sign=$fpr")
  done
  sign_args+=("--gpg-homedir=$GNUPGHOME")

  repo="$WORK_DIR/repo"
  mirror_live_repo "$repo" "$REPO_URL" "$PUBKEY_BIN" "$HISTORY"
  ref="app/$CONF_APP_ID/$CONF_ARCH/$BRANCH"
  current="$(published_version "$repo" "$ref")"
  if [[ -n "$current" ]] && ! version_gt "$VERSION" "$current"; then
    ((ALLOW_DOWNGRADE)) || die "$VERSION is not newer than $current on $BRANCH; pass --allow-downgrade to publish it anyway"
    log "warning: publishing $VERSION over newer $current on $BRANCH (--allow-downgrade)"
  fi
  sign_history "$repo"

  log "exporting $CONF_APP_ID $VERSION to branch $BRANCH"
  flatpak build-export "${sign_args[@]}" --arch="$CONF_ARCH" --no-update-summary \
    --subject="$CONF_APP_ID $VERSION" "$repo" "$BUILDDIR" "$BRANCH"
  log "updating the repository (static deltas, prune depth $CONF_PRUNE_DEPTH)"
  flatpak build-update-repo "${sign_args[@]}" \
    --title="$CONF_REPO_TITLE" --comment="$CONF_REPO_COMMENT" --homepage="$CONF_HOMEPAGE" \
    --default-branch="$CONF_DEFAULT_BRANCH" \
    --generate-static-deltas --prune --prune-depth="$CONF_PRUNE_DEPTH" "$repo"

  log "building the repo-linked bundle"
  mkdir -p "$(dirname "$BUNDLE_OUT")"
  flatpak build-bundle --arch="$CONF_ARCH" --repo-url="$REPO_URL/" --gpg-keys="$PUBKEY_BIN" \
    --runtime-repo="$CONF_RUNTIME_REPO" "$repo" "$BUNDLE_OUT" "$CONF_APP_ID" "$BRANCH"

  mkdir -p "$SITE_OUT"
  mv "$repo" "$SITE_OUT/repo"
  for branch in $CONF_BRANCHES; do
    ostree --repo="$SITE_OUT/repo" rev-parse "app/$CONF_APP_ID/$CONF_ARCH/$branch" \
      >/dev/null 2>&1 && published+=("$branch")
  done
  write_descriptors "$SITE_OUT" "${published[@]}"
  cp "$PUBKEY_BIN" "$SITE_OUT/crosshook.gpg"
  write_index "$SITE_OUT"
  self_check "$SITE_OUT" "$PUBKEY_BIN" "$ref"
  report_and_check_size "$SITE_OUT"
  if [[ -n "${GITHUB_OUTPUT-}" ]]; then
    {
      echo "head=$(ostree --repo="$SITE_OUT/repo" rev-parse "$ref")"
      echo "summary_sha256=$(sha256sum "$SITE_OUT/repo/summary" | cut -d' ' -f1)"
    } >>"$GITHUB_OUTPUT"
  fi
  log "site ready in $SITE_OUT; bundle at $BUNDLE_OUT"
}

# cmd_verify_live: polls the live site until it serves the expected head and
# summary, so the next publish mirrors this one and not a stale CDN copy.
cmd_verify_live() {
  local deadline ref live_head live_sum
  [[ -n "$BRANCH" && -n "$HEAD" && -n "$SUMMARY_SHA256" ]] \
    || die "verify-live needs --branch, --head and --summary-sha256"
  [[ "$HEAD" =~ ^[0-9a-f]{64}$ && "$SUMMARY_SHA256" =~ ^[0-9a-f]{64}$ ]] || die "invalid --head or --summary-sha256"
  [[ "$TIMEOUT" =~ ^[0-9]+$ ]] || die "invalid --timeout"
  load_conf
  is_branch "$BRANCH" || die "branch '$BRANCH' is not one of: $CONF_BRANCHES"
  SITE_URL="${SITE_URL_OVERRIDE:-$CONF_SITE_URL}"
  SITE_URL="${SITE_URL%/}"
  check_url "$SITE_URL" any
  ref="app/$CONF_APP_ID/$CONF_ARCH/$BRANCH"
  deadline=$((SECONDS + TIMEOUT))
  while :; do
    live_head="$(curl -fsS --max-time 30 "$SITE_URL/repo/refs/heads/$ref" 2>/dev/null | tr -d '[:space:]')" || live_head=""
    live_sum="$(curl -fsS --max-time 60 "$SITE_URL/repo/summary" 2>/dev/null | sha256sum | cut -d' ' -f1)" || live_sum=""
    if [[ "$live_head" == "$HEAD" && "$live_sum" == "$SUMMARY_SHA256" ]]; then
      log "live site serves $ref at $HEAD"
      return 0
    fi
    ((SECONDS < deadline)) || die "live site still serves ${live_head:-nothing} for $ref after ${TIMEOUT}s"
    sleep 15
  done
}

# ---- Arguments -------------------------------------------------------------

COMMAND="${1-}"
[[ $# -gt 0 ]] && shift
OUT_DIR="" BUILDDIR="" BRANCH="" VERSION="" SITE_OUT="" BUNDLE_OUT="" HISTORY=keep
SITE_URL_OVERRIDE="" ALLOW_DOWNGRADE=0 HEAD="" SUMMARY_SHA256="" TIMEOUT=1200
while [[ $# -gt 0 ]]; do
  case "$1" in
    --out) OUT_DIR="${2?--out needs a value}"; shift 2 ;;
    --builddir) BUILDDIR="${2?--builddir needs a value}"; shift 2 ;;
    --branch) BRANCH="${2?--branch needs a value}"; shift 2 ;;
    --version) VERSION="${2?--version needs a value}"; shift 2 ;;
    --site-out) SITE_OUT="${2?--site-out needs a value}"; shift 2 ;;
    --bundle-out) BUNDLE_OUT="${2?--bundle-out needs a value}"; shift 2 ;;
    --site-url) SITE_URL_OVERRIDE="${2?--site-url needs a value}"; shift 2 ;;
    --public-key) PUBLIC_KEY="${2?--public-key needs a value}"; shift 2 ;;
    --allow-downgrade) ALLOW_DOWNGRADE=1; shift ;;
    --head) HEAD="${2?--head needs a value}"; shift 2 ;;
    --summary-sha256) SUMMARY_SHA256="${2?--summary-sha256 needs a value}"; shift 2 ;;
    --timeout) TIMEOUT="${2?--timeout needs a value}"; shift 2 ;;
    --bootstrap|--reset)
      [[ "$HISTORY" == keep ]] || die "--bootstrap and --reset are mutually exclusive"
      HISTORY="${1#--}"; shift ;;
    --help|-h) usage; exit 0 ;;
    *) die "unknown argument: $1" ;;
  esac
done

case "$COMMAND" in
  descriptors) cmd_descriptors ;;
  publish) cmd_publish ;;
  verify-live) cmd_verify_live ;;
  --help|-h|help) usage ;;
  *) usage >&2; exit 2 ;;
esac
