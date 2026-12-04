#!/usr/bin/env bash
#
# check-app-deps.sh — fail if a UI-free crate's dependency tree pulls in a
# banned crate. Each package in CHECKS has its own cargo-tree edge set and
# banned-name regexes:
#   - crosshook-app (normal edges): no UI toolkit (tauri, wry, webkit2gtk, gtk,
#     glib, iced, gpui, winit and their families: gtk4, glib-sys,
#     tauri-runtime, iced_core, ...).
#   - crosshook-view-model (normal, build and dev edges): no UI toolkit and no
#     async runtime (tokio, mio, async-std, smol, async-executor,
#     futures-executor and their families: tokio-util, tokio_stream).
#   - crosshook-core, crosshook-cli (normal edges): no UI toolkit.
#   - crosshook-ui (normal edges): gpui is its toolkit (ADR-0006); no other UI
#     toolkit (tauri, wry, webkit2gtk, gtk, glib, iced, winit and families).
#   - crosshook-widgets (normal edges): as crosshook-ui, and no crosshook-app or
#     crosshook-core (widgets never call either; only crosshook-ui/src/bridge/ does).
# Every row also bans the rest of the gtk3 stack (gdk, gio, gobject, pango,
# cairo, atk, soup3, javascriptcore, rfd, tao, muda and families). deny.toml
# can only confine those by direct parent; this check is transitive (GitHub #26).
# Trees cover every target platform (`--target all`).
# It also pins every zbus to its non-tokio backend (zbus 5 and older:
# `async-io`; zbus 6: `default-rt`, its own zruntime runtime): Cargo unifies
# zbus features per binary, and `tokio` makes every zbus user on a non-tokio
# thread (native UI toolkits, ashpd, accesskit_unix) panic (YAN-2475).
#
# Usage: ./scripts/check-app-deps.sh [--help|-h] [--selftest]
# Exit codes: 0 = clean, 1 = banned dependency / cargo failure / selftest failure.
#
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="src/crosshook-native/Cargo.toml"

# Exact name, or name followed by - _ or a digit (gtk4, glib-sys, iced_core).
# `glibc`, `winitx`, etc. do not match.
TOOLKIT_RE='^(tauri|wry|webkit2gtk|gtk|glib|iced|gpui|winit)([-_0-9].*)?$'
# The rest of the gtk3 stack, same matching rule as TOOLKIT_RE (gdk-pixbuf,
# cairo-rs, gio-sys). `atkinson`, `taobao`, etc. do not match.
GTK3_RE='^(gdk|gio|gobject|pango|cairo|atk|soup3|javascriptcore|rfd|tao|muda)([-_0-9].*)?$'
# TOOLKIT_RE minus gpui: every toolkit except the one ADR-0006 selected.
# Tauri is matched by its own crate families only, because gpui's
# notify-rust pulls `tauri-winrt-notification` (a Windows toast crate, not
# Tauri) on Windows targets.
OTHER_TOOLKIT_RE='^(tauri|tauri-(runtime|plugin|build|macros|codegen|utils)([-_].*)?|(wry|webkit2gtk|gtk|glib|iced|winit)([-_0-9].*)?)$'
# The workspace crates a reusable widget must never reach (exact names).
SERVICE_RE='^(crosshook-app|crosshook-core)$'
# Exact name, or name followed by - or _ (tokio-util, tokio_stream,
# async-std-macros). `tokioz`, `smolder`, `futures-util`, etc. do not match.
ASYNC_RE='^(tokio|mio|async-std|smol|async-executor|futures-executor)([-_].*)?$'

# package|cargo-tree edges|space-separated banned regexes. The regexes contain
# `|`, so split only on the first two separators (see the main loop).
CHECKS=(
  "crosshook-app|normal|$TOOLKIT_RE $GTK3_RE"
  "crosshook-view-model|normal,build,dev|$TOOLKIT_RE $GTK3_RE $ASYNC_RE"
  "crosshook-core|normal|$TOOLKIT_RE $GTK3_RE"
  "crosshook-cli|normal|$TOOLKIT_RE $GTK3_RE"
  "crosshook-ui|normal|$OTHER_TOOLKIT_RE $GTK3_RE"
  "crosshook-widgets|normal|$OTHER_TOOLKIT_RE $GTK3_RE $SERVICE_RE"
)

usage() {
  cat <<'EOF'
Usage: ./scripts/check-app-deps.sh [OPTIONS]

Fails if a UI-free crate's transitive dependencies include a banned crate:
  crosshook-app         normal edges; no UI toolkit crate (tauri, wry,
                        webkit2gtk, gtk, glib, iced, gpui, winit and families
                        such as gtk4, glib-sys, tauri-runtime, iced_core).
  crosshook-view-model  normal, build and dev edges; no UI toolkit crate and
                        no async runtime (tokio, mio, async-std, smol,
                        async-executor, futures-executor and families such
                        as tokio-util, tokio_stream).
  crosshook-core,       normal edges; no UI toolkit crate.
  crosshook-cli
  crosshook-ui          normal edges; gpui (ADR-0006) and no other UI
                        toolkit crate (tauri, wry, webkit2gtk, gtk, glib,
                        iced, winit and families).
  crosshook-widgets     as crosshook-ui, and no crosshook-app or
                        crosshook-core.
Every package also rejects the rest of the gtk3 stack (gdk, gio, gobject,
pango, cairo, atk, soup3, javascriptcore, rfd, tao, muda and families).
Dependency trees cover every target platform (cargo tree --target all).
Every zbus in the workspace must use its non-tokio backend (async-io up to
zbus 5, default-rt from zbus 6) and must not enable the tokio feature (Cargo
unifies zbus features across a binary).

Options:
  -h, --help    Print this help and exit 0.
  --selftest    Run every CHECKS row against canned dependency trees; exit 0 on success.

Exit codes: 0 = clean, 1 = banned dependency, cargo failure, or selftest failure.
EOF
}

# check_tree <regex>...: reads `cargo tree --prefix none --format '{p}'` output
# on stdin. Prints offending package names; returns 1 on any hit or empty input.
check_tree() {
  local line name re seen=0 bad=0
  while IFS= read -r line; do
    name="${line%% *}"
    [[ -z "$name" ]] && continue
    seen=1
    for re in "$@"; do
      if [[ "$name" =~ $re ]]; then
        echo "banned dependency: $line" >&2
        bad=1
        break
      fi
    done
  done
  if (( ! seen )); then
    echo "error: empty dependency tree" >&2
    return 1
  fi
  return "$bad"
}

# check_zbus_backend: reads `cargo tree -i zbus@<v> --depth 0 --format '{p}|{f}'`
# output on stdin (one `zbus vX|feat,feat` line per zbus version). Returns 1
# if any zbus enables `tokio` or lacks its non-tokio backend feature (`async-io`
# up to zbus 5, `default-rt` from zbus 6), or if no zbus line is read
# (crosshook-core depends on zbus, so an empty set means the check broke).
check_zbus_backend() {
  local line pkg feats major backend bad=0 seen=0
  while IFS= read -r line; do
    [[ -z "$line" ]] && continue
    seen=1
    pkg="${line%%|*}"
    feats=",${line#*|},"
    major="${pkg#zbus v}"
    major="${major%%.*}"
    if [[ ! "$major" =~ ^[0-9]+$ ]]; then
      echo "zbus backend: cannot parse the zbus version from '$pkg'" >&2
      bad=1
      continue
    fi
    if (( major >= 6 )); then
      backend="default-rt"
    else
      backend="async-io"
    fi
    if [[ "$feats" == *,tokio,* ]]; then
      echo "zbus backend: $pkg enables the tokio feature (use $backend only)" >&2
      bad=1
    elif [[ "$feats" != *,"$backend",* ]]; then
      echo "zbus backend: $pkg does not enable the $backend feature" >&2
      bad=1
    fi
  done
  if (( ! seen )); then
    echo "zbus backend: no zbus found in the workspace dependency tree" >&2
    return 1
  fi
  return "$bad"
}

# zbus_selftest_cases: prints `<0|1>|<label>|<tree>` cases for check_zbus_backend.
zbus_selftest_cases() {
  cat <<'EOF'
0|async-io only|zbus v5.14.0|async-executor,async-fs,async-io,async-lock,async-process,async-task,blocking
1|no zbus found (check broke)|
1|tokio only|zbus v5.14.0|tokio
1|both backends unified|zbus v5.14.0|async-io,tokio
1|no backend feature|zbus v5.14.0|
1|second zbus version with tokio|zbus v5.14.0|async-io\nzbus v4.4.0|tokio
0|tokio-prefixed feature is not tokio|zbus v5.14.0|async-io,tokio-extra
0|zbus 6 default-rt beside zbus 5 async-io|zbus v6.5.0|comms,default-rt,proxy,service\nzbus v5.14.0|async-io
1|zbus 6 without default-rt|zbus v6.5.0|comms,proxy,service
1|zbus 6 async-io is not its backend|zbus v6.5.0|async-io,comms
1|zbus 6 with tokio|zbus v6.5.0|comms,default-rt,tokio
1|zbus 6 tokio-multithread unifies tokio|zbus v6.5.0|comms,default-rt,tokio,tokio-multithread
1|unparsable zbus version|zbus vX.1.0|default-rt
EOF
}

# parse_check <entry>: splits a CHECKS row into the globals pkg, edges and
# banned (array). Returns 1 if the row is malformed or has no banned regexes.
parse_check() {
  local regexes
  IFS='|' read -r pkg edges regexes <<<"$1"
  read -r -a banned <<<"$regexes"
  if [[ -z "$pkg" || -z "$edges" || ${#banned[@]} -eq 0 ]]; then
    echo "error: CHECKS row has no package, edges or banned regexes: $1" >&2
    return 1
  fi
}

# selftest_cases <package>: prints `<0|1>|<label>|<tree>` cases (tree uses
# literal \n separators) for a CHECKS package; prints nothing for unknown ones.
selftest_cases() {
  case "$1" in
    crosshook-app)
      cat <<'EOF'
0|clean tree|crosshook-app v0.1.0 (/x/tauri-app)\ncrosshook-core v0.1.0 (/x/crates/crosshook-core)\nserde v1.0.200\nglibc-compat v1.0.0\nwinitx v0.1.0\ntaurine v1.0.0\nwryly v2.0.0
1|empty tree|
1|direct tauri|crosshook-app v0.1.0\ntauri v2.0.0
1|transitive webkit2gtk-sys|crosshook-app v0.1.0\nfoo v1.0.0\nwebkit2gtk-sys v2.0.0
1|gtk4 family|crosshook-app v0.1.0\ngtk4 v0.9.0
1|glib-sys|crosshook-app v0.1.0\nglib-sys v0.20.0
1|tauri-runtime|crosshook-app v0.1.0\ntauri-runtime v2.0.0
1|iced_core underscore|crosshook-app v0.1.0\niced_core v0.13.0
1|winit proc-macro marker|crosshook-app v0.1.0\nwinit v0.30.0 (proc-macro)
1|renamed dep (shows real package)|crosshook-app v0.1.0\nmy-ui-shim v1.0.0\nwry v0.45.0 (*)
1|git source|crosshook-app v0.1.0\ngpui v0.1.0 (https://github.com/zed-industries/zed#abc)
1|pango (gtk3 stack)|crosshook-app v0.1.0\npango v0.18.3
1|gdk-pixbuf-sys via intermediate|crosshook-app v0.1.0\nfoo v1.0.0\ngdk-pixbuf-sys v0.18.0
0|async runtimes allowed|crosshook-app v0.1.0\ntokio v1.40.0\nmio v1.0.0\nasync-std v1.13.0\nsmol v2.0.0\nfutures-executor v0.3.31
EOF
      ;;
    crosshook-view-model)
      cat <<'EOF'
0|clean tree (tokioz, miox, smolder, futures-util accepted)|crosshook-view-model v0.1.0 (/x/crates/crosshook-view-model)\ncrosshook-core v0.1.0 (/x/crates/crosshook-core)\nproptest v1.5.0\ntokioz v0.1.0\nmiox v0.1.0\nsmolder v0.1.0\nfutures-util v0.3.31\nfutures-core v0.3.31\nglibc-compat v1.0.0
1|empty tree|
1|tokio|crosshook-view-model v0.1.0\ntokio v1.40.0
1|tokio-util|crosshook-view-model v0.1.0\nfoo v1.0.0\ntokio-util v0.7.0
1|tokio_stream underscore|crosshook-view-model v0.1.0\ntokio_stream v0.1.0
1|mio|crosshook-view-model v0.1.0\nmio v1.0.0
1|tokio-macros proc-macro|crosshook-view-model v0.1.0\ntokio-macros v2.4.0 (proc-macro)
1|async-std|crosshook-view-model v0.1.0\nasync-std v1.13.0
1|smol|crosshook-view-model v0.1.0\nsmol v2.0.0
1|async-executor|crosshook-view-model v0.1.0\nasync-executor v1.13.0
1|futures-executor|crosshook-view-model v0.1.0\nfutures-executor v0.3.31
1|toolkit gtk4|crosshook-view-model v0.1.0\ngtk4 v0.9.0
1|cairo-rs (gtk3 stack)|crosshook-view-model v0.1.0\ncairo-rs v0.18.5
EOF
      ;;
    crosshook-core|crosshook-cli)
      sed "s/^\([01]|[^|]*|\)PKG/\1$1/" <<'EOF'
0|clean tree (tokio, zbus, atkinson, taobao, glibc-compat accepted)|PKG v0.1.0\ntokio v1.40.0\nzbus v5.14.0\natkinson v1.0.0\ntaobao v0.1.0\nglibc-compat v1.0.0
1|empty tree|
1|direct tauri|PKG v0.1.0\ntauri v2.0.0
1|pango via intermediate|PKG v0.1.0\nfoo v1.0.0\npango v0.18.3
1|rfd|PKG v0.1.0\nrfd v0.16.0
1|glib-sys|PKG v0.1.0\nglib-sys v0.18.1
1|soup3-sys|PKG v0.1.0\nsoup3-sys v0.5.0
1|iced|PKG v0.1.0\niced v0.15.0
EOF
      ;;
    crosshook-ui)
      cat <<'EOF'
0|clean gpui tree (gpui family, tokio, zbus, glibc-compat accepted)|crosshook-ui v0.1.0\ngpui-pre v0.3.14\ngpui-kit v0.11.0\ngpui-component v0.11.0\ntokio v1.40.0\nzbus v5.14.0\nglibc-compat v1.0.0
1|empty tree|
1|tauri|crosshook-ui v0.1.0\ntauri v2.0.0
1|tauri-runtime-wry|crosshook-ui v0.1.0\ntauri-runtime-wry v2.0.0
1|tauri-plugin-dialog|crosshook-ui v0.1.0\ntauri-plugin-dialog v2.0.0
0|notify-rust Windows backend is not Tauri|crosshook-ui v0.1.0\nnotify-rust v4.18.2\ntauri-winrt-notification v0.8.1
1|glib-sys via intermediate|crosshook-ui v0.1.0\nashpd v0.11.0\nglib-sys v0.18.1
1|gtk|crosshook-ui v0.1.0\ngtk v0.18.2
1|rfd|crosshook-ui v0.1.0\nrfd v0.16.0
1|winit|crosshook-ui v0.1.0\nwinit v0.30.0
1|iced|crosshook-ui v0.1.0\niced v0.15.0
EOF
      ;;
    crosshook-widgets)
      cat <<'EOF'
0|clean gpui tree (gpui family, crosshook-appx, crosshook-core-types accepted)|crosshook-widgets v0.1.0\ngpui-pre v0.3.14\ngpui-pre-util v0.3.14\nsmol v2.0.0\ncrosshook-appx v0.1.0\ncrosshook-core-types v0.1.0
1|empty tree|
1|crosshook-app|crosshook-widgets v0.1.0\ncrosshook-app v0.1.0 (/x/crates/crosshook-app)
1|crosshook-core via intermediate|crosshook-widgets v0.1.0\nfoo v1.0.0\ncrosshook-core v0.1.0
1|tauri|crosshook-widgets v0.1.0\ntauri v2.0.0
1|gtk|crosshook-widgets v0.1.0\ngtk v0.18.2
1|rfd|crosshook-widgets v0.1.0\nrfd v0.16.0
1|iced|crosshook-widgets v0.1.0\niced v0.15.0
EOF
      ;;
  esac
}

# selftest: parses every CHECKS row exactly as the main loop does and runs that
# package's canned trees against the parsed regexes.
selftest() {
  local ok=1 entry cases want label tree got
  for entry in "${CHECKS[@]}"; do
    if ! parse_check "$entry"; then
      ok=0
      continue
    fi
    cases="$(selftest_cases "$pkg")"
    if [[ -z "$cases" ]]; then
      echo "selftest FAILED: no cases for CHECKS package $pkg" >&2
      ok=0
      continue
    fi
    while IFS='|' read -r want label tree; do
      got=0
      check_tree "${banned[@]}" <<<"$(printf '%b' "$tree")" 2>/dev/null || got=$?
      if [[ "$got" != "$want" ]]; then
        echo "selftest FAILED: $pkg: $label (want $want, got $got)" >&2
        ok=0
      fi
    done <<<"$cases"
  done

  while IFS='|' read -r want label tree; do
    got=0
    check_zbus_backend <<<"$(printf '%b' "$tree")" 2>/dev/null || got=$?
    if [[ "$got" != "$want" ]]; then
      echo "selftest FAILED: zbus backend: $label (want $want, got $got)" >&2
      ok=0
    fi
  done <<<"$(zbus_selftest_cases)"

  if (( ok )); then
    echo "selftest passed: allowed trees accepted, banned trees rejected."
    return 0
  fi
  return 1
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)  usage; exit 0 ;;
    --selftest) selftest; exit $? ;;
    *)          echo "Unknown argument: $1" >&2; usage >&2; exit 1 ;;
  esac
done

cd "$REPO_ROOT"
failed=0
for entry in "${CHECKS[@]}"; do
  parse_check "$entry" || exit 1
  tree_status=0
  tree="$(cargo tree --manifest-path "$MANIFEST" -p "$pkg" -e "$edges" --target all --prefix none --format '{p}')" || tree_status=$?
  if (( tree_status != 0 )); then
    echo "error: cargo tree failed for $pkg (exit $tree_status)" >&2
    exit 1
  fi
  if check_tree "${banned[@]}" <<<"$tree"; then
    echo "app-deps check passed: no banned dependencies in $pkg ($edges edges)."
  else
    echo "app-deps check FAILED: banned dependencies found in $pkg ($edges edges)." >&2
    failed=1
  fi
done

# zbus backend: one line per zbus version in the workspace, with its features.
# --all-features: a `zbus/tokio` behind a non-default feature counts too.
all_pkgs="$(cargo tree --manifest-path "$MANIFEST" --workspace --all-features -e normal,build,dev --target all --prefix none --format '{p}')" || {
  echo "error: cargo tree failed for the zbus backend check" >&2
  exit 1
}
# One `-i zbus@<version>` per version: a bare `-i zbus` is ambiguous when the
# graph holds two zbus versions (deny.toml allows multiple versions).
zbus_tree=""
while IFS= read -r zbus_version; do
  [[ -z "$zbus_version" ]] && continue
  line="$(cargo tree --manifest-path "$MANIFEST" --workspace -i "zbus@$zbus_version" --all-features -e normal,build,dev --target all --depth 0 --prefix none --format '{p}|{f}')" || {
    echo "error: cargo tree -i zbus@$zbus_version failed" >&2
    exit 1
  }
  zbus_tree+="$line"$'\n'
done < <(sed -n 's/^zbus v\([^ ]*\).*/\1/p' <<<"$all_pkgs" | sort -u)
if check_zbus_backend <<<"$zbus_tree"; then
  echo "app-deps check passed: every zbus uses its non-tokio backend workspace-wide."
else
  echo "app-deps check FAILED: every zbus must use its non-tokio backend (async-io / default-rt), not tokio, workspace-wide (YAN-2475)." >&2
  failed=1
fi
exit "$failed"
