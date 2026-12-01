# shellcheck shell=bash
# Site helpers for scripts/flatpak-repo.sh (sourced; uses its die/log and CONF_*,
# SITE_URL, REPO_URL, GPG_KEY_B64 and FLATPAK_DIR globals).

# render TEMPLATE OUT [BRANCH]: fills @PLACEHOLDER@s. Replacements are quoted,
# so bash 5.2's patsub_replacement never treats `&` in a value specially.
render() {
  local template="$1" out="$2" branch="${3-}" text
  text="$(<"$template")"
  text="${text//@APP_ID@/"$CONF_APP_ID"}"
  text="${text//@REMOTE_NAME@/"$CONF_REMOTE_NAME"}"
  text="${text//@REPO_TITLE@/"$CONF_REPO_TITLE"}"
  text="${text//@REPO_COMMENT@/"$CONF_REPO_COMMENT"}"
  text="${text//@REPO_URL@/"$REPO_URL/"}"
  text="${text//@HOMEPAGE@/"$CONF_HOMEPAGE"}"
  text="${text//@DEFAULT_BRANCH@/"$CONF_DEFAULT_BRANCH"}"
  text="${text//@RUNTIME_REPO@/"$CONF_RUNTIME_REPO"}"
  text="${text//@BRANCH@/"$branch"}"
  text="${text//@GPG_KEY@/"$GPG_KEY_B64"}"
  [[ "$text" =~ @[A-Z_]+@ ]] && die "unrendered placeholder in $template"
  printf '%s\n' "$text" >"$out"
}

# write_descriptors OUT BRANCH...: crosshook.flatpakrepo plus one
# crosshook-<branch>.flatpakref per listed branch.
write_descriptors() {
  local out="$1" branch
  shift
  render "$FLATPAK_DIR/crosshook.flatpakrepo.in" "$out/crosshook.flatpakrepo"
  for branch in "$@"; do
    render "$FLATPAK_DIR/crosshook.flatpakref.in" "$out/crosshook-$branch.flatpakref" "$branch"
  done
}

html_escape() {
  local s="$1"
  s="${s//&/"&amp;"}"
  s="${s//</"&lt;"}"
  s="${s//>/"&gt;"}"
  printf '%s' "$s"
}

write_index() {
  local out="$1" title remote
  title="$(html_escape "$CONF_REPO_TITLE")"
  remote="$(html_escape "$CONF_REMOTE_NAME")"
  cat >"$out/index.html" <<EOF
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<title>$title Flatpak repository</title>
<h1>$title Flatpak repository</h1>
<p>Signed Flatpak repository for <a href="$(html_escape "$CONF_HOMEPAGE")">$title</a>.</p>
<pre>flatpak remote-add --if-not-exists $remote $(html_escape "$SITE_URL")/crosshook.flatpakrepo
flatpak install $remote $(html_escape "$CONF_APP_ID")//$(html_escape "$CONF_DEFAULT_BRANCH")</pre>
<p>Signing key: <a href="crosshook.gpg">crosshook.gpg</a>.</p>
</html>
EOF
}

# report_and_check_size SITE: prints the size and commits per ref, and fails
# above the Pages budget.
report_and_check_size() {
  local site="$1" bytes mib budget ref refs commits report
  refs="$(ostree --repo="$site/repo" refs | sort)" || die "cannot list refs of $site/repo"
  bytes="$(du -sb "$site" | cut -f1)"
  mib=$(((bytes + 1048575) / 1048576))
  budget="$CONF_SIZE_BUDGET_MB"
  report="$(
    printf '| Ref | Commits kept |\n| --- | --- |\n'
    for ref in $refs; do
      commits="$(ostree --repo="$site/repo" log "$ref" | grep -c '^commit ')"
      printf '| %s | %s |\n' "$ref" "$commits"
    done
  )"
  printf '%s\n\nSite size: %s MiB of a %s MiB budget (%s bytes).\n' "$report" "$mib" "$budget" "$bytes" >&2
  if [[ -n "${GITHUB_STEP_SUMMARY-}" ]]; then
    printf '## Flatpak repository\n\n%s\n\nSite size: %s MiB of a %s MiB budget.\n' \
      "$report" "$mib" "$budget" >>"$GITHUB_STEP_SUMMARY"
  fi
  ((mib <= budget)) || die "site is ${mib} MiB, over the ${budget} MiB Pages budget; lower PRUNE_DEPTH"
  ((mib * 5 <= budget * 4)) || log "warning: site uses more than 80% of the size budget"
}
