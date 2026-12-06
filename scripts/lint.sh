#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NATIVE_DIR="$ROOT_DIR/src/crosshook-native"
# shellcheck source=lib/modified-files.sh
source "$ROOT_DIR/scripts/lib/modified-files.sh"

usage() {
  cat <<'EOF'
Usage: ./scripts/lint.sh [--fix] [--staged] [--unstaged] [--modified]
                         [--rust] [--ts] [--shell] [--deny] [--app-deps]
                         [--ui-layering] [--host-gateway]
                         [--legacy-palette] [--schema-version] [--startup-path]
                         [--async-commands] [--agent-rules] [--widget-icons] [--theme-tokens]
                         [--release] [--all]

Run linters across the full stack.

  --fix              Apply auto-fixes where possible
  --staged           Limit file-based linting to staged files (git diff --cached)
  --unstaged         Limit file-based linting to unstaged + untracked files
  --modified         Shorthand for --staged --unstaged (staged ∪ unstaged ∪ untracked)
                     Scope flags are additive; combining --staged --unstaged equals --modified.
                     Guardrail checks always scan the full tree, because a violation
                     introduced in an unmodified file must not escape a focused run.
  --rust             Rust only (clippy + rustfmt check)
  --ts               TypeScript only (biome + tsc)
  --shell            Shell scripts only (shellcheck)
  --deny             Cargo dependency policy only (always full workspace)
  --app-deps         UI-free dependency trees only (always full workspace)
  --ui-layering      crosshook-ui bridge layering and named regions (always full-tree scan)
  --host-gateway     Host-command gateway check only (ADR-0001; always full-tree scan)
  --legacy-palette   Legacy palette check only (token migration; always full-tree scan)
  --schema-version   Schema-version drift check only (SUPPORTED_MAX_VERSION vs docs; always full-tree scan)
  --startup-path     Startup ordering guardrail only (always full-tree scan)
  --async-commands   Async #[tauri::command] guardrail only (src-tauri; always full-tree scan)
  --agent-rules      Agent rule files drift check only (CLAUDE.md/AGENTS.md sync, crate map; always full-tree)
  --secrets-policy   1Password secrets policy check only (always full-tree scan)
  --widget-icons     crosshook-widgets Icon enum and Lucide selection up-to-date check only
  --theme-tokens     crosshook-widgets theme tokens vs variables.css parity check only
  --release          Release pipeline only (AppStream metainfo, release scripts; needs
                     appstreamcli and git-cliff; always full)
  --all              All checks (default)
EOF
}

FIX=0
SCOPE_STAGED=0
SCOPE_UNSTAGED=0
RUN_RUST=0
RUN_TS=0
RUN_SHELL=0
RUN_DENY=0
RUN_APP_DEPS=0
RUN_UI_LAYERING=0
RUN_HOST_GATEWAY=0
RUN_LEGACY_PALETTE=0
RUN_SCHEMA_VERSION=0
RUN_STARTUP_PATH=0
RUN_ASYNC_COMMANDS=0
RUN_AGENT_RULES=0
RUN_SECRETS_POLICY=0
RUN_WIDGET_ICONS=0
RUN_THEME_TOKENS=0
RUN_RELEASE=0
EXIT_CODE=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --fix) FIX=1; shift ;;
    --staged) SCOPE_STAGED=1; shift ;;
    --unstaged) SCOPE_UNSTAGED=1; shift ;;
    --modified) SCOPE_STAGED=1; SCOPE_UNSTAGED=1; shift ;;
    --rust) RUN_RUST=1; shift ;;
    --ts) RUN_TS=1; shift ;;
    --shell) RUN_SHELL=1; shift ;;
    --deny) RUN_DENY=1; shift ;;
    --app-deps) RUN_APP_DEPS=1; shift ;;
    --ui-layering) RUN_UI_LAYERING=1; shift ;;
    --host-gateway) RUN_HOST_GATEWAY=1; shift ;;
    --legacy-palette) RUN_LEGACY_PALETTE=1; shift ;;
    --schema-version) RUN_SCHEMA_VERSION=1; shift ;;
    --startup-path) RUN_STARTUP_PATH=1; shift ;;
    --async-commands) RUN_ASYNC_COMMANDS=1; shift ;;
    --agent-rules) RUN_AGENT_RULES=1; shift ;;
    --secrets-policy) RUN_SECRETS_POLICY=1; shift ;;
    --widget-icons) RUN_WIDGET_ICONS=1; shift ;;
    --theme-tokens) RUN_THEME_TOKENS=1; shift ;;
    --release) RUN_RELEASE=1; shift ;;
    --all) RUN_RUST=1; RUN_TS=1; RUN_SHELL=1; RUN_DENY=1; RUN_APP_DEPS=1; RUN_UI_LAYERING=1; RUN_HOST_GATEWAY=1; RUN_LEGACY_PALETTE=1; RUN_SCHEMA_VERSION=1; RUN_STARTUP_PATH=1; RUN_ASYNC_COMMANDS=1; RUN_AGENT_RULES=1; RUN_SECRETS_POLICY=1; RUN_WIDGET_ICONS=1; RUN_THEME_TOKENS=1; RUN_RELEASE=1; shift ;;
    --help|-h) usage; exit 0 ;;
    *) echo "Unknown arg: $1" >&2; usage >&2; exit 1 ;;
  esac
done

if (( SCOPE_STAGED && SCOPE_UNSTAGED )); then
  SCOPE="modified"
elif (( SCOPE_STAGED )); then
  SCOPE="staged"
elif (( SCOPE_UNSTAGED )); then
  SCOPE="unstaged"
else
  SCOPE=""
fi
SCOPED=$(( SCOPE_STAGED || SCOPE_UNSTAGED ))

# Default to all if nothing specified
if (( !RUN_RUST && !RUN_TS && !RUN_SHELL && !RUN_DENY && !RUN_APP_DEPS && !RUN_UI_LAYERING && !RUN_HOST_GATEWAY && !RUN_LEGACY_PALETTE && !RUN_SCHEMA_VERSION && !RUN_STARTUP_PATH && !RUN_ASYNC_COMMANDS && !RUN_AGENT_RULES && !RUN_SECRETS_POLICY && !RUN_WIDGET_ICONS && !RUN_THEME_TOKENS && !RUN_RELEASE )); then
  RUN_RUST=1
  RUN_TS=1
  RUN_SHELL=1
  RUN_DENY=1
  RUN_APP_DEPS=1
  RUN_UI_LAYERING=1
  RUN_HOST_GATEWAY=1
  RUN_LEGACY_PALETTE=1
  RUN_SCHEMA_VERSION=1
  RUN_STARTUP_PATH=1
  RUN_ASYNC_COMMANDS=1
  RUN_AGENT_RULES=1
  RUN_SECRETS_POLICY=1
  RUN_WIDGET_ICONS=1
  RUN_THEME_TOKENS=1
  RUN_RELEASE=1
fi

# Clippy for the theme gallery debug feature (`crosshook-ui --gallery`), which the default
# feature set does not compile.
gallery_clippy() {
  echo "=== Rust: clippy (theme gallery debug feature) ==="
  cargo clippy --manifest-path "$NATIVE_DIR/Cargo.toml" -p crosshook-widgets -p crosshook-ui \
    --features crosshook-ui/gallery --all-targets -- -D warnings || EXIT_CODE=1
}

if (( RUN_RUST )); then
  if (( SCOPED )); then
    rust_files=()
    mapfile -t rust_files < <(list_scoped_repo_paths "$SCOPE" "src/crosshook-native/" ".rs")

    if (( ${#rust_files[@]} == 0 )); then
      echo "=== Rust ==="
      echo "No modified Rust files."
    else
      echo "=== Rust: rustfmt ==="
      if (( FIX )); then
        cargo fmt --manifest-path "$NATIVE_DIR/Cargo.toml" --all -- "${rust_files[@]}" || EXIT_CODE=1
      else
        cargo fmt --manifest-path "$NATIVE_DIR/Cargo.toml" --all -- --check "${rust_files[@]}" || EXIT_CODE=1
      fi

      echo "=== Rust: clippy (workspace scope) ==="
      if (( FIX )); then
        cargo clippy --manifest-path "$NATIVE_DIR/Cargo.toml" --all-targets --fix --allow-dirty -- -D warnings || EXIT_CODE=1
      else
        cargo clippy --manifest-path "$NATIVE_DIR/Cargo.toml" --all-targets -- -D warnings || EXIT_CODE=1
      fi
      gallery_clippy
    fi
  else
    echo "=== Rust: rustfmt ==="
    if (( FIX )); then
      cargo fmt --manifest-path "$NATIVE_DIR/Cargo.toml" --all || EXIT_CODE=1
    else
      cargo fmt --manifest-path "$NATIVE_DIR/Cargo.toml" --all -- --check || EXIT_CODE=1
    fi

    echo "=== Rust: clippy ==="
    if (( FIX )); then
      cargo clippy --manifest-path "$NATIVE_DIR/Cargo.toml" --all-targets --fix --allow-dirty -- -D warnings || EXIT_CODE=1
    else
      cargo clippy --manifest-path "$NATIVE_DIR/Cargo.toml" --all-targets -- -D warnings || EXIT_CODE=1
    fi
    gallery_clippy
  fi

  echo "=== Rust: release feature graph (no bootstrap-trace) ==="
  for package in crosshook-native crosshook-ui; do
    if release_tree="$(cargo tree --manifest-path "$NATIVE_DIR/Cargo.toml" -e features -p "$package" --edges normal)"; then
      if grep -F -q 'bootstrap-trace' <<<"$release_tree"; then
        echo "error: bootstrap-trace is enabled in the $package release (normal-edge) feature graph" >&2
        EXIT_CODE=1
      fi
    else
      echo "error: cargo tree failed for $package" >&2
      EXIT_CODE=1
    fi
  done

  # Needs cargo, so it rides with the Rust checks instead of --widget-icons.
  echo "=== Rust: widget icon pin ==="
  "$ROOT_DIR/scripts/gen-widget-icons.sh" --check-pin || EXIT_CODE=1

  # Needs cargo and the frontend's Biome, so it also rides with the Rust checks. Scoped
  # runs skip it unless crosshook-core Rust or the generated types are in scope.
  ts_types_in_scope=1
  if (( SCOPED )); then
    ts_types_paths=()
    # The scoped file lists skip deletions, so look up the generated directory directly,
    # deletions included, in the same scope.
    generated_rel="src/crosshook-native/src/types/generated"
    mapfile -t ts_types_paths < <(
      list_scoped_repo_paths "$SCOPE" "src/crosshook-native/crates/crosshook-core/" ".rs"
      if (( SCOPE_STAGED )); then
        git -C "$ROOT_DIR" diff --cached --name-only -- "$generated_rel"
      fi
      if (( SCOPE_UNSTAGED )); then
        git -C "$ROOT_DIR" diff --name-only -- "$generated_rel"
        git -C "$ROOT_DIR" ls-files --others --exclude-standard -- "$generated_rel"
      fi
    )
    (( ${#ts_types_paths[@]} > 0 )) || ts_types_in_scope=0
  fi
  if (( ts_types_in_scope )); then
    echo "=== Rust: ts-rs generated types ==="
    if (( FIX )); then
      "$ROOT_DIR/scripts/gen-ts-types.sh" || EXIT_CODE=1
    else
      "$ROOT_DIR/scripts/gen-ts-types.sh" --check || EXIT_CODE=1
    fi
  fi
fi

if (( RUN_DENY )); then
  echo "=== Rust: cargo-deny ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow cargo-deny; checking the full workspace."
  fi
  if ! cargo deny --version >/dev/null 2>&1; then
    echo "error: cargo-deny is required; install it with 'cargo install --locked cargo-deny@0.20.2'." >&2
    EXIT_CODE=1
  else
    cargo deny --manifest-path "$NATIVE_DIR/Cargo.toml" --locked check || EXIT_CODE=1
  fi
fi

if (( RUN_APP_DEPS )); then
  echo "=== Rust: UI-free dependency guardrail ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow app-deps; checking full dependency trees."
  fi
  "$ROOT_DIR/scripts/check-app-deps.sh" --selftest || EXIT_CODE=1
  "$ROOT_DIR/scripts/check-app-deps.sh" || EXIT_CODE=1
fi

if (( RUN_TS )); then
  if (( SCOPED )); then
    ts_biome_files=()
    ts_typecheck_files=()
    # biome.json scopes linting to src/**/*.{ts,tsx}; listing other
    # extensions here makes the invocation error out when only those are
    # staged (biome: "no files were processed"). Keep this list aligned
    # with biome's `files.includes` glob in src/crosshook-native/biome.json.
    mapfile -t ts_biome_files < <(list_scoped_repo_paths "$SCOPE" "src/crosshook-native/src/" \
      ".ts" ".tsx")
    mapfile -t ts_typecheck_files < <(list_scoped_repo_paths "$SCOPE" "src/crosshook-native/src/" \
      ".ts" ".tsx" ".mts" ".cts")

    if (( ${#ts_biome_files[@]} == 0 )); then
      echo "=== TypeScript ==="
      echo "No modified frontend source files."
    else
      echo "=== TypeScript: biome ==="
      if (( FIX )); then
        (cd "$NATIVE_DIR" && npx @biomejs/biome check --fix "${ts_biome_files[@]}") || EXIT_CODE=1
      else
        (cd "$NATIVE_DIR" && npx @biomejs/biome ci "${ts_biome_files[@]}") || EXIT_CODE=1
      fi
    fi

    if (( ${#ts_typecheck_files[@]} > 0 )); then
      echo "=== TypeScript: tsc (project scope) ==="
      (cd "$NATIVE_DIR" && npx tsc --noEmit) || EXIT_CODE=1
    fi
  else
    echo "=== TypeScript: biome ==="
    if (( FIX )); then
      (cd "$NATIVE_DIR" && npx @biomejs/biome check --fix src/) || EXIT_CODE=1
    else
      (cd "$NATIVE_DIR" && npx @biomejs/biome ci src/) || EXIT_CODE=1
    fi

    echo "=== TypeScript: tsc ==="
    (cd "$NATIVE_DIR" && npx tsc --noEmit) || EXIT_CODE=1
  fi
fi

# Shell scripts embedded in crosshook-app (e.g. the Flatpak host prefix sweep).
APP_SHELL_DIR="src/crosshook-native/crates/crosshook-app/src/"
# Shell scripts installed into the Flatpak (the crosshook-native shim).
FLATPAK_SHELL_DIR="packaging/flatpak/"

if (( RUN_SHELL )); then
  if (( SCOPED )); then
    shell_files=()
    while IFS= read -r shell_file; do
      [[ -f "$shell_file" ]] && shell_files+=("$shell_file")
    done < <(list_scoped_repo_paths "$SCOPE" "scripts/" ".sh"; list_scoped_repo_paths "$SCOPE" "$APP_SHELL_DIR" ".sh"; list_scoped_repo_paths "$SCOPE" "$FLATPAK_SHELL_DIR" ".sh")

    if (( ${#shell_files[@]} == 0 )); then
      echo "=== Shell ==="
      echo "No modified shell scripts."
    else
      echo "=== Shell: shellcheck ==="
      shellcheck --severity=warning "${shell_files[@]}" || EXIT_CODE=1
    fi
  else
    shell_files=()
    while IFS= read -r shell_file; do
      [[ -f "$shell_file" ]] && shell_files+=("$shell_file")
    done < <(list_repo_paths "scripts/" ".sh"; list_repo_paths "$APP_SHELL_DIR" ".sh"; list_repo_paths "$FLATPAK_SHELL_DIR" ".sh")

    if (( ${#shell_files[@]} == 0 )); then
      echo "=== Shell ==="
      echo "No shell scripts found."
    else
      echo "=== Shell: shellcheck ==="
      shellcheck --severity=warning "${shell_files[@]}" || EXIT_CODE=1
    fi
  fi
fi

if (( RUN_HOST_GATEWAY )); then
  echo "=== Host-gateway ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow host-gateway; running full-tree scan."
  fi
  "$ROOT_DIR/scripts/check-host-gateway.sh" || EXIT_CODE=1
fi

if (( RUN_LEGACY_PALETTE )); then
  echo "=== Legacy-palette ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow legacy-palette; running full-tree scan."
  fi
  "$ROOT_DIR/scripts/check-legacy-palette.sh" || EXIT_CODE=1
fi

if (( RUN_WIDGET_ICONS )); then
  echo "=== Widget icons ==="
  "$ROOT_DIR/scripts/gen-widget-icons.sh" --check || EXIT_CODE=1
fi

if (( RUN_THEME_TOKENS )); then
  echo "=== Theme tokens ==="
  "$ROOT_DIR/scripts/gen-theme-tokens.sh" --check || EXIT_CODE=1
fi

if (( RUN_SCHEMA_VERSION )); then
  echo "=== Schema-version ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow schema-version; running full-tree check."
  fi
  "$ROOT_DIR/scripts/check-schema-version.sh" || EXIT_CODE=1
fi

if (( RUN_STARTUP_PATH )); then
  echo "=== Startup-path ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow startup-path; running full-tree check."
  fi
  "$ROOT_DIR/scripts/check-startup-path.sh" || EXIT_CODE=1
fi

if (( RUN_ASYNC_COMMANDS )); then
  echo "=== Async commands ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow async-commands; running full-tree check."
  fi
  "$ROOT_DIR/scripts/check-async-commands.sh" || EXIT_CODE=1
fi

if (( RUN_UI_LAYERING )); then
  echo "=== UI layering ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow ui-layering; running full-tree check."
  fi
  "$ROOT_DIR/scripts/check-ui-layering.sh" || EXIT_CODE=1
  "$ROOT_DIR/scripts/check-ui-regions.sh" || EXIT_CODE=1
fi

if (( RUN_AGENT_RULES )); then
  echo "=== Agent rules ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow agent-rules; running full-tree check."
  fi
  "$ROOT_DIR/scripts/check-agent-rules-sync.sh" || EXIT_CODE=1
fi

if (( RUN_RELEASE )); then
  echo "=== Release pipeline ==="
  if command -v appstreamcli >/dev/null 2>&1; then
    appstreamcli validate --no-net "$ROOT_DIR/packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml" || EXIT_CODE=1
  else
    echo "error: appstreamcli is required (package appstream); the metainfo was not validated." >&2
    EXIT_CODE=1
  fi
  python3 "$ROOT_DIR/scripts/appstream-releases.py" check || EXIT_CODE=1
  (cd "$ROOT_DIR" && python3 -m unittest scripts/test_appstream_releases.py) || EXIT_CODE=1
  "$ROOT_DIR/scripts/tests/release-pipeline/run.sh" || EXIT_CODE=1
fi

if (( RUN_SECRETS_POLICY )); then
  echo "=== Secrets policy ==="
  if (( SCOPED )); then
    echo "note: scope flags do not narrow secrets-policy; running full-tree check."
  fi
  "$ROOT_DIR/scripts/check-secrets-policy.sh" || EXIT_CODE=1
fi

exit "$EXIT_CODE"
