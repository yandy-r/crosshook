#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/build-paths.sh
source "$ROOT_DIR/scripts/lib/build-paths.sh"
# shellcheck source=lib/pick-free-port.sh
source "$ROOT_DIR/scripts/lib/pick-free-port.sh"
# shellcheck source=lib/runtime-helpers.sh
source "$ROOT_DIR/scripts/lib/runtime-helpers.sh"
NATIVE_DIR="$ROOT_DIR/src/crosshook-native"

# The renderers crosshook-ui accepts for --renderer (crates/crosshook-ui/README.md).
NATIVE_UI_RENDERERS=(auto vulkan gl lavapipe llvmpipe-gl)
# Dev filter for crosshook-ui's log file. An exported RUST_LOG wins.
NATIVE_UI_RUST_LOG_DEFAULT="info,crosshook_ui=debug,crosshook_app=debug,crosshook_core=debug"
NATIVE_UI_LOG_FILE="${XDG_DATA_HOME:-$HOME/.local/share}/crosshook/logs/crosshook.log"

# tauri (default) runs Classic, native the crosshook-ui binary, browser the mock IPC.
MODE=tauri
NATIVE_UI_RENDERER=""
NATIVE_UI_RELEASE=0

TAURI_DEV_MERGE_CFG=""

usage() {
  cat <<'EOF'
Usage: ./scripts/dev-native.sh [--native [--renderer <value>] [--release] | --browser | --web]

Run a CrossHook dev app.

  (no flag)
      Classic (Tauri) dev app with hot-reload. Its startup policy disables the
      WebKitGTK DMA-BUF renderer only when an NVIDIA GPU is detected; an
      exported WEBKIT_DISABLE_DMABUF_RENDERER is inherited unchanged and always
      wins. If the first launch fails in a Wayland session, retry once with X11.

  --native
      The native UI: `cargo run -p crosshook-ui` (no WebKit settings). Needs
      the native UI libraries from ./scripts/install-native-build-deps.sh.
      RUST_LOG defaults to a dev filter and an exported RUST_LOG wins; logs go
      to ~/.local/share/crosshook/logs/crosshook.log, not the terminal.
    --renderer <auto|vulkan|gl|lavapipe|llvmpipe-gl>
      Renderer for this run (passed to crosshook-ui). Without this flag, the app
      uses CROSSHOOK_RENDERER, then the [ui].renderer setting, then auto.
    --release
      Run the release profile (slower to build).

  --browser, --web
      Browser-only dev mode: starts Vite at http://127.0.0.1:5173 with mock IPC.
      Does not require cargo or the Rust toolchain.
      Loopback only (--host 0.0.0.0 unsupported per security policy).
      Real Tauri behavior must be re-verified with ./scripts/dev-native.sh before merge.

  Classic dev (no flag) picks a free loopback port starting at 1420 so it can
  run alongside browser mode on port 5173.

  Cargo artifacts use CARGO_TARGET_DIR (default: XDG cache). Override with env if needed.

  --help, -h  Show this help text.

  CROSSHOOK_SKIP_HOOK_CHECK=1
      Skip the one-line reminder to install Lefthook git hooks (./scripts/setup-dev-hooks.sh).
EOF
}

die() {
  echo "Error: $*" >&2
  exit 1
}

warn_uninstalled_hooks() {
  if [[ -n "${CROSSHOOK_SKIP_HOOK_CHECK:-}" ]]; then
    return 0
  fi
  if ! "$ROOT_DIR/scripts/setup-dev-hooks.sh" --check >/dev/null 2>&1; then
    echo "Note: Git hooks are not installed. Run: ./scripts/setup-dev-hooks.sh (same checks as CI pre-commit)" >&2
  fi
}

cleanup_tauri_dev_port() {
  rm -f "${TAURI_DEV_MERGE_CFG:-}"
}

setup_tauri_dev_port() {
  local tauri_dev_port tauri_hmr_port

  if [[ -n "${CROSSHOOK_TAURI_DEV_PORT:-}" ]]; then
    tauri_dev_port="$CROSSHOOK_TAURI_DEV_PORT"
  else
    tauri_dev_port="$(pick_free_port 1420)"
  fi
  export CROSSHOOK_TAURI_DEV_PORT="$tauri_dev_port"

  if [[ -n "${CROSSHOOK_TAURI_HMR_PORT:-}" ]]; then
    tauri_hmr_port="$CROSSHOOK_TAURI_HMR_PORT"
  else
    tauri_hmr_port="$(pick_free_port $((tauri_dev_port + 1)) "$tauri_dev_port")"
  fi
  export CROSSHOOK_TAURI_HMR_PORT="$tauri_hmr_port"

  TAURI_DEV_MERGE_CFG="$(mktemp)"
  printf '{"build":{"devUrl":"http://localhost:%s"}}' "$tauri_dev_port" >"$TAURI_DEV_MERGE_CFG"
  trap cleanup_tauri_dev_port EXIT
}

# The app's startup policy (`WebKitEnvPolicy`, src-tauri/src/env_policy.rs)
# disables WebKitGTK's DMA-BUF renderer only when it detects an NVIDIA GPU, so
# an exported WEBKIT_DISABLE_DMABUF_RENDERER is inherited unchanged here.
run_tauri_dev() {
  CARGO_TARGET_DIR="$CARGO_TARGET_DIR" npm exec -- tauri dev --config "$TAURI_DEV_MERGE_CFG"
}

# crosshook-ui logs to its file only, so the filter and the file are printed here.
run_native_ui_dev() {
  local profile=debug
  local -a cargo_args=(run -p crosshook-ui)
  if (( NATIVE_UI_RELEASE )); then
    profile=release
    cargo_args+=(--release)
  fi
  if [[ -n "$NATIVE_UI_RENDERER" ]]; then
    cargo_args+=(-- --renderer "$NATIVE_UI_RENDERER")
  fi
  export RUST_LOG="${RUST_LOG-$NATIVE_UI_RUST_LOG_DEFAULT}"

  # Release builds have no source-tree fallback in runtime_helpers::resolve,
  # so stage the helpers next to the binary cargo is about to run.
  if (( NATIVE_UI_RELEASE )); then
    local staged_helpers staged_helper
    staged_helpers="$(stage_runtime_helpers "$CARGO_TARGET_DIR/$profile")" \
      || die "failed to stage runtime helpers into $CARGO_TARGET_DIR/$profile"
    echo "Runtime helpers:"
    while IFS= read -r staged_helper; do
      printf '  %s\n' "$staged_helper"
    done <<< "$staged_helpers"
  fi

  echo "Starting CrossHook native UI (crosshook-ui)..."
  echo "  profile=$profile"
  echo "  renderer=${NATIVE_UI_RENDERER:-<CROSSHOOK_RENDERER, [ui].renderer, or auto>}"
  echo "  RUST_LOG=$RUST_LOG (written to the log file; the app does not mirror logs to stdout)"
  echo "  log file: $NATIVE_UI_LOG_FILE"
  echo "  CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
  exec cargo "${cargo_args[@]}"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --native)
      [[ "$MODE" != browser ]] || die "--native and --browser are mutually exclusive"
      MODE=native
      shift
      ;;
    --browser|--web)
      [[ "$MODE" != native ]] || die "--native and --browser are mutually exclusive"
      MODE=browser
      shift
      ;;
    --release) NATIVE_UI_RELEASE=1; shift ;;
    --renderer)
      [[ -n "${2:-}" && "$2" != -* ]] || die "--renderer needs a value (${NATIVE_UI_RENDERERS[*]})"
      NATIVE_UI_RENDERER="$2"
      shift 2
      ;;
    --renderer=*)
      NATIVE_UI_RENDERER="${1#--renderer=}"
      [[ -n "$NATIVE_UI_RENDERER" ]] || die "--renderer needs a value (${NATIVE_UI_RENDERERS[*]})"
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      echo "Error: unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "$MODE" != native ]] && { (( NATIVE_UI_RELEASE )) || [[ -n "$NATIVE_UI_RENDERER" ]]; }; then
  die "--release and --renderer are crosshook-ui options; pass --native"
fi

case "$MODE" in
  browser)
    cd "$NATIVE_DIR"
    if [[ ! -x "$NATIVE_DIR/node_modules/.bin/vite" ]]; then
      echo "Installing local npm dependencies..."
      npm ci
    fi
    warn_uninstalled_hooks
    exec npm run dev:browser
    ;;
  native)
    if [[ -n "$NATIVE_UI_RENDERER" ]] && ! printf '%s\n' "${NATIVE_UI_RENDERERS[@]}" | grep -Fqx -- "$NATIVE_UI_RENDERER"; then
      die "unknown renderer '$NATIVE_UI_RENDERER' (expected one of: ${NATIVE_UI_RENDERERS[*]})"
    fi
    command -v cargo >/dev/null 2>&1 || die "cargo is required (https://rustup.rs)"
    warn_uninstalled_hooks
    cd "$NATIVE_DIR"
    crosshook_build_paths_init || exit 1
    export CARGO_TARGET_DIR
    run_native_ui_dev
    ;;
esac

command -v npm >/dev/null 2>&1 || {
  echo "Error: npm is required" >&2
  exit 1
}

cd "$NATIVE_DIR"

if [[ ! -x "$NATIVE_DIR/node_modules/.bin/tauri" ]]; then
  echo "Installing local npm dependencies..."
  npm ci
fi

warn_uninstalled_hooks

crosshook_build_paths_init || exit 1
export CARGO_TARGET_DIR
setup_tauri_dev_port

echo "Starting CrossHook Classic dev app..."
if [[ -v WEBKIT_DISABLE_DMABUF_RENDERER ]]; then
  echo "  WEBKIT_DISABLE_DMABUF_RENDERER=$WEBKIT_DISABLE_DMABUF_RENDERER (inherited from the environment; wins over the startup policy)"
else
  echo "  WEBKIT_DISABLE_DMABUF_RENDERER=<unset; the startup policy disables it only on NVIDIA GPUs>"
fi
echo "  CARGO_TARGET_DIR=$CARGO_TARGET_DIR"
echo "  CROSSHOOK_TAURI_DEV_PORT=$CROSSHOOK_TAURI_DEV_PORT (devUrl http://localhost:$CROSSHOOK_TAURI_DEV_PORT)"
echo "  CROSSHOOK_TAURI_HMR_PORT=$CROSSHOOK_TAURI_HMR_PORT"

if run_tauri_dev; then
  exit 0
fi

if [[ -n "${WAYLAND_DISPLAY:-}" || "${XDG_SESSION_TYPE:-}" == "wayland" ]]; then
  echo
  echo "Wayland launch failed. Retrying with X11 fallback..."
  echo "  GDK_BACKEND=x11"
  GDK_BACKEND=x11 run_tauri_dev
  exit 0
fi

exit 1
