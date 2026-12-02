#!/usr/bin/env bash
# YAN-2692: bare KWin DRM session on tty8 running session.sh. Called as: flock -x -o build.lock run-kwin.sh
# Needs passwordless (cached) sudo for chvt and systemd-run; checked before the screen is taken.
set -uo pipefail
Z="$HOME/.cache/crosshook-orch/yan-2692"
LOCK="$HOME/.cache/crosshook-orch/screen.lock.d"
sudo -n true || { echo "sudo needs a password"; exit 3; }
until mkdir "$LOCK" 2>/dev/null; do sleep 15; done
echo "YAN-2692 KWin tty8 Library bench session (VT switched away from Hyprland) $(date -Is)" > "$LOCK/owner"
back() {
  sudo -n chvt 1
  sudo -n systemctl stop yan2692-kwin.service 2>/dev/null
  # Only processes running this run's binary copy (never another crosshook-ui).
  for exe in /proc/[0-9]*/exe; do
    [ "$(readlink "$exe" 2>/dev/null)" = "$Z/bin/crosshook-ui" ] && kill -9 "$(basename "$(dirname "$exe")")" 2>/dev/null
  done
  rm -rf "$LOCK"; echo "back on tty1 $(date -Is)"
}
trap back EXIT
sudo -n chvt 8; sleep 2
sudo -n systemd-run --wait --collect --unit=yan2692-kwin --uid="$USER" --gid="$(id -g)" -p PAMName=login -p TTYPath=/dev/tty8 \
  -p StandardInput=tty -p RuntimeMaxSec=2400 -E XDG_SEAT=seat0 -E XDG_VTNR=8 -E XDG_RUNTIME_DIR="/run/user/$(id -u)" \
  -E DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$(id -u)/bus" -E HOME="$HOME" -E YAN2692_PLAN="${YAN2692_PLAN:-full}" \
  /usr/bin/kwin_wayland --drm --no-lockscreen --exit-with-session="$Z/kwin/session.sh"
echo "kwin exit=$? $(date -Is)"
