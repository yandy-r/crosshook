#!/usr/bin/env bash
# Shared dependency installation and preflight for the host-built release
# binaries: crosshook-native (Classic, the Tauri app) and crosshook-ui (the
# native UI on gpui). Both need the toolchain packages; the toolkit libraries
# live in separate sets so a Classic-only build can install and check only what
# it links. install-native-build-deps.sh is the entry point.
#
# Scopes: all (both binaries, the default), tauri (Classic only) and native
# (crosshook-ui only). CI installs through the same entry point, so every
# workflow and local build share one package list per scope.

native_build_deps_scope_ok() {
  case "$1" in all | tauri | native) return 0 ;; *) return 1 ;; esac
}

native_build_deps_manager() {
  local os_release="${CROSSHOOK_OS_RELEASE_FILE:-/etc/os-release}"
  local ID="" ID_LIKE="" family
  [[ -r "$os_release" ]] || { echo "Cannot read $os_release" >&2; return 1; }
  # shellcheck disable=SC1090
  source "$os_release"
  if [[ -e /run/ostree-booted ]]; then
    echo "Immutable OSTree host: build in a mutable Toolbox/Distrobox container; host package installation requires layering and a reboot." >&2
    return 1
  fi
  for family in $ID $ID_LIKE; do
    case "$family" in
      arch | manjaro) echo pacman; return ;;
      debian | ubuntu) echo apt-get; return ;;
      fedora | rhel | centos) echo dnf; return ;;
      opensuse* | suse | sles) echo zypper; return ;;
    esac
  done
  echo "Unsupported Linux distribution: ${ID:-unknown}. Use a supported mutable Debian/Ubuntu, Fedora, Arch, or openSUSE build environment." >&2
  return 1
}

native_build_deps_privileged() {
  if (( EUID == 0 )); then
    "$@"
  elif command -v sudo >/dev/null 2>&1; then
    sudo "$@"
  else
    echo "sudo is required to install system packages" >&2
    return 1
  fi
}

# Compiler, pkg-config and the small tools every release build runs.
native_build_deps_tool_packages() {
  case "$1" in
    pacman) printf '%s\n' base-devel curl file pkgconf ;;
    apt-get) printf '%s\n' build-essential curl file pkg-config ;;
    dnf | zypper) printf '%s\n' curl file gcc gcc-c++ make pkgconf-pkg-config ;;
  esac
}

# Classic's toolkit chain: GTK3, libsoup3, WebKitGTK 4.1 and OpenSSL.
native_build_deps_tauri_packages() {
  case "$1" in
    pacman) printf '%s\n' gtk3 libsoup3 openssl webkit2gtk-4.1 ;;
    apt-get) printf '%s\n' libgtk-3-dev libsoup-3.0-dev libssl-dev libwebkit2gtk-4.1-dev ;;
    dnf) printf '%s\n' gtk3-devel libsoup3-devel openssl-devel webkit2gtk4.1-devel ;;
    zypper) printf '%s\n' gtk3-devel 'pkgconfig(libsoup-3.0)' libopenssl-devel 'pkgconfig(webkit2gtk-4.1)' ;;
  esac
}

# crosshook-ui links xkbcommon, xkbcommon-x11 and xcb, and its font crates'
# build scripts need the fontconfig and freetype development packages; libudev
# is for gilrs (controller support, not on main yet). gpui loads libwayland and
# the Vulkan loader with dlopen at run time, so the Wayland, Vulkan and Mesa
# packages are what the app needs to open a window on the build host. Nothing
# links libX11-xcb today; it rounds out the XCB stack the toolkit uses.
native_build_deps_native_ui_packages() {
  case "$1" in
    pacman)
      # Arch ships no -devel split: libxkbcommon-x11 and wayland carry their
      # headers, libX11-xcb is in libx11 and libudev's headers in systemd-libs.
      # The Mesa Vulkan drivers are per GPU; swrast is lavapipe.
      printf '%s\n' libxkbcommon libxkbcommon-x11 wayland vulkan-headers vulkan-icd-loader \
        vulkan-intel vulkan-radeon vulkan-swrast mesa fontconfig freetype2 libx11 libxcb systemd-libs
      ;;
    apt-get)
      printf '%s\n' libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev mesa-vulkan-drivers \
        libfontconfig1-dev libfreetype-dev libx11-xcb-dev libxcb1-dev libudev-dev
      ;;
    dnf)
      # libX11-devel provides x11-xcb.pc and systemd-devel provides libudev.pc.
      printf '%s\n' libxkbcommon-devel libxkbcommon-x11-devel wayland-devel vulkan-headers vulkan-loader-devel \
        mesa-vulkan-drivers fontconfig-devel freetype-devel libX11-devel libxcb-devel systemd-devel
      ;;
    zypper)
      # Tumbleweed splits the Mesa Vulkan drivers by GPU (lvp is lavapipe);
      # libX11-devel provides x11-xcb.pc and systemd-devel provides libudev.pc.
      printf '%s\n' libxkbcommon-devel libxkbcommon-x11-devel wayland-devel vulkan-headers vulkan-devel \
        libvulkan_intel libvulkan_radeon libvulkan_lvp fontconfig-devel freetype2-devel \
        libX11-devel libxcb-devel systemd-devel
      ;;
  esac
}

# Arguments: assume_yes, with_flatpak, scope, no_recommends (skip weak or
# recommended packages), with_node (0 when nothing in this build runs npm).
native_build_deps_install() {
  local assume_yes="$1" with_flatpak="$2" scope="${3:-all}" no_recommends="${4:-0}" with_node="${5:-1}" manager
  native_build_deps_scope_ok "$scope" || {
    echo "Unknown dependency scope: $scope" >&2
    return 1
  }
  manager="$(native_build_deps_manager)" || return 1
  command -v "$manager" >/dev/null 2>&1 || {
    echo "Expected package manager $manager is unavailable" >&2
    return 1
  }
  local -a packages=() set=() cmd=() rust_packages=(rust cargo)
  mapfile -t packages < <(native_build_deps_tool_packages "$manager")
  case "$scope" in
    all | tauri)
      mapfile -t set < <(native_build_deps_tauri_packages "$manager")
      packages+=("${set[@]}")
      ;;
  esac
  case "$scope" in
    all | native)
      mapfile -t set < <(native_build_deps_native_ui_packages "$manager")
      packages+=("${set[@]}")
      ;;
  esac
  case "$manager" in
    pacman)
      rust_packages=(rust)
      (( with_flatpak )) && packages+=(flatpak flatpak-builder librsvg imagemagick desktop-file-utils appstream)
      cmd=(pacman -S --needed)
      (( assume_yes )) && cmd+=(--noconfirm)
      ;;
    apt-get)
      rust_packages=(rustc cargo)
      (( with_flatpak )) && packages+=(flatpak flatpak-builder librsvg2-bin imagemagick desktop-file-utils appstream)
      native_build_deps_privileged apt-get update || return 1
      cmd=(apt-get install)
      (( assume_yes )) && cmd+=(-y)
      (( no_recommends )) && cmd+=(--no-install-recommends)
      ;;
    dnf)
      (( with_flatpak )) && packages+=(flatpak flatpak-builder librsvg2-tools ImageMagick desktop-file-utils appstream)
      cmd=(dnf install)
      (( assume_yes )) && cmd+=(-y)
      (( no_recommends )) && cmd+=(--setopt=install_weak_deps=False)
      ;;
    zypper)
      (( with_flatpak )) && packages+=(flatpak flatpak-builder rsvg-convert ImageMagick desktop-file-utils AppStream)
      cmd=(zypper)
      (( assume_yes )) && cmd+=(--non-interactive)
      cmd+=(install)
      (( no_recommends )) && cmd+=(--no-recommends)
      ;;
  esac
  command -v cargo >/dev/null 2>&1 && command -v rustc >/dev/null 2>&1 || packages+=("${rust_packages[@]}")
  # Only the Tauri build runs Node.js.
  if [[ "$scope" != native ]] && (( with_node )); then
    command -v node >/dev/null 2>&1 || packages+=(nodejs)
    command -v npm >/dev/null 2>&1 || packages+=(npm)
  fi
  echo "Installing host build dependencies with $manager..."
  native_build_deps_privileged "${cmd[@]}" "${packages[@]}"
}

# pkg-config requirements of Classic's GTK/WebKit sys-crate chain.
native_build_deps_tauri_libraries() {
  printf '%s\n' \
    'glib-2.0 >= 2.70' 'gobject-2.0 >= 2.70' 'gio-2.0 >= 2.70' \
    'cairo >= 1.14' 'cairo-gobject >= 1.14' 'pango >= 1.40' \
    'atk >= 2.28' 'gdk-pixbuf-2.0 >= 2.36.8' \
    'gdk-3.0 >= 3.22' 'gdk-x11-3.0 >= 3.22' 'gdk-wayland-3.0 >= 3.22' \
    'gtk+-3.0 >= 3.22' \
    'libsoup-3.0 >= 3.0' 'javascriptcoregtk-4.1 >= 2.38' \
    'webkit2gtk-4.1 >= 2.40' openssl
}

# pkg-config requirements crosshook-ui links or whose build scripts need the
# development package. The installer also supplies the dynamic Wayland and
# Vulkan libraries for running the app, and libudev for controller support.
native_build_deps_native_ui_libraries() {
  printf '%s\n' \
    xkbcommon xkbcommon-x11 xcb \
    fontconfig freetype2 libudev
}

# Arguments: with_flatpak, scope, with_node (0 skips the Node.js tools).
native_build_deps_check() {
  local with_flatpak="${1:-0}" scope="${2:-all}" with_node="${3:-1}" tool library missing=0
  native_build_deps_scope_ok "$scope" || {
    echo "Unknown dependency scope: $scope" >&2
    return 1
  }
  local -a tools=(cargo rustc cc c++ make pkg-config curl file)
  # Only the Tauri build runs Node.js.
  if [[ "$scope" != native ]] && (( with_node )); then
    tools+=(node npm)
  fi
  # Development packages above bring these in transitively. Check the complete
  # toolkit chains so one preflight reports all missing .pc files.
  local -a libraries=() set=()
  case "$scope" in
    all | tauri)
      mapfile -t set < <(native_build_deps_tauri_libraries)
      libraries+=("${set[@]}")
      ;;
  esac
  case "$scope" in
    all | native)
      mapfile -t set < <(native_build_deps_native_ui_libraries)
      libraries+=("${set[@]}")
      ;;
  esac
  (( with_flatpak )) && tools+=(flatpak flatpak-builder rsvg-convert desktop-file-validate appstreamcli)
  for tool in "${tools[@]}"; do
    if ! command -v "$tool" >/dev/null 2>&1; then
      echo "Missing build tool: $tool" >&2
      missing=1
    fi
  done
  if command -v pkg-config >/dev/null 2>&1; then
    for library in "${libraries[@]}"; do
      if ! pkg-config --exists "$library"; then
        echo "Missing or incompatible development library: $library" >&2
        pkg-config --print-errors --exists "$library" >&2 || true
        missing=1
      fi
    done
  fi
  if (( with_flatpak )) && ! command -v magick >/dev/null 2>&1 && ! command -v convert >/dev/null 2>&1; then
    echo "Missing build tool: ImageMagick (magick or convert)" >&2
    missing=1
  fi
  if (( missing )); then
    echo "Run npm run flatpak:setup (or scripts/install-native-build-deps.sh). If packages are installed, check PKG_CONFIG_PATH/PKG_CONFIG_LIBDIR and the selected build environment." >&2
    return 1
  fi
}
