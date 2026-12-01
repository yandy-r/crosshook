# shellcheck shell=bash
# GPG helpers for scripts/flatpak-repo.sh (sourced; uses its die/log).
#
# Secret material is passed in shell variables that are never exported, so no
# child process inherits it, and it reaches gpg only through stdin.

# prepare_public_key SRC DST: writes the binary keyring to DST and prints the
# fingerprints of the keys that sign (not revoked, not expired).
prepare_public_key() {
  local src="$1" dst="$2" listing
  [[ -s "$src" ]] || die "public key not found: $src (generate it offline; see packaging/flatpak/README.md)"
  if grep -q -- '-----BEGIN PGP' "$src"; then
    gpg --batch --dearmor <"$src" >"$dst"
  else
    cp "$src" "$dst"
  fi
  listing="$(gpg --batch --with-colons --show-keys "$dst")" || die "cannot read public key: $src"
  if grep -q '^sec' <<<"$listing"; then
    die "$src contains secret key material; commit only the public key"
  fi
  awk -F: '$1 == "pub" { want = ($2 != "r" && $2 != "e"); next }
           $1 == "fpr" && want != "" { if (want) print $10; want = "" }' <<<"$listing"
}

# setup_signing SECRET_KEYS PASSPHRASE FPR...: imports the armored secret key(s)
# into a throwaway GNUPGHOME (GPG_HOME, removed by the caller's cleanup),
# presets the passphrase, proves each key can sign, and sets SIGNER_KEYIDS to
# the key IDs its signatures carry (a signing subkey's ID when there is one).
setup_signing() {
  local secret="$1" passphrase="$2" fpr grip preset sig keyid
  shift 2
  [[ -n "$secret" ]] || die "CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY is not set"
  # Short path: the agent socket lives here and Unix socket paths are limited.
  GPG_HOME="$(mktemp -d /tmp/chgpg.XXXXXX)"
  chmod 700 "$GPG_HOME"
  export GNUPGHOME="$GPG_HOME"
  printf 'allow-preset-passphrase\n' >"$GNUPGHOME/gpg-agent.conf"
  printf '%s\n' "$secret" | gpg --batch --quiet --import 2>/dev/null \
    || die "cannot import CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY"
  for fpr in "$@"; do
    gpg --batch --list-secret-keys "$fpr" >/dev/null 2>&1 \
      || die "no secret key for $fpr; the signing secret does not match the committed public key"
  done
  if [[ -n "$passphrase" ]]; then
    preset="$(gpgconf --list-dirs libexecdir)/gpg-preset-passphrase"
    [[ -x "$preset" ]] || die "gpg-preset-passphrase not found"
    while IFS= read -r grip; do
      printf '%s' "$passphrase" | "$preset" --preset "$grip"
    done < <(gpg --batch --with-colons --with-keygrip --list-secret-keys "$@" \
      | awk -F: '$1 == "grp" { print $10 }')
  fi
  SIGNER_KEYIDS=()
  sig="$GNUPGHOME/probe.sig"
  for fpr in "$@"; do
    printf 'probe' | gpg --batch --no-tty --local-user "$fpr" --detach-sign -o "$sig" 2>/dev/null \
      || die "cannot sign with $fpr (wrong passphrase or no signing capability)"
    keyid="$(gpg --batch --list-packets "$sig" 2>/dev/null \
      | sed -nE 's/.*:signature packet:.* keyid ([0-9A-Fa-f]{16}).*/\1/p' | head -1)"
    [[ -n "$keyid" ]] || die "cannot read the signing key ID of $fpr"
    SIGNER_KEYIDS+=("${keyid^^}")
    rm -f "$sig"
  done
}

# missing_signers REPO COMMIT: prints the SIGNER_KEYIDS with no signature on COMMIT.
missing_signers() {
  local shown keyid
  shown="$(ostree --repo="$1" show --gpg-homedir="$GNUPGHOME" "$2" 2>&1)" \
    || die "cannot read commit $2: $(tail -1 <<<"$shown")"
  for keyid in "${SIGNER_KEYIDS[@]}"; do
    grep -qi "key ID $keyid" <<<"$shown" || printf '%s\n' "$keyid"
  done
}
