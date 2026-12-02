#!/usr/bin/env bash
# YAN-2667: bare KWin DRM session on tty8 running session.sh. Called as: flock -x -o build.lock run-kwin.sh
# F holds the sudo password (a 0600 file); it is read on stdin by `sudo -S`.
set -uo pipefail
Z="$HOME/.cache/crosshook-orch/yan2667"; F="<sudo password file>"
LOCK="$HOME/.cache/crosshook-orch/screen.lock.d"
until mkdir "$LOCK" 2>/dev/null; do sleep 30; done
echo "YAN-2667 KWin tty8 G8 session (VT switched away from Hyprland) $(date -Is)" > "$LOCK/owner"
back() {
  # shellcheck disable=SC2024
  sudo -S -p '' chvt 1 < "$F"
  for p in $(ps -eo pid,cmd | awk '$2 ~ /yan788\/bin\/crosshook/{print $1}'); do kill -9 "$p" 2>/dev/null; done
  rm -rf "$LOCK"; echo "back on tty1 $(date -Is)"
}
trap back EXIT
rm -rf "$Z"/out-* "$Z"/run-*.log "$Z/session.log"
# shellcheck disable=SC2024 # stdin is the password for sudo -S, not a privileged redirect
sudo -S -p '' chvt 8 < "$F"; sleep 2
# shellcheck disable=SC2024
sudo -S -p '' systemd-run --wait --collect --unit=yan2667-kwin --uid="$USER" --gid="$(id -g)" -p PAMName=login -p TTYPath=/dev/tty8 \
  -p StandardInput=tty -p RuntimeMaxSec=3000 -E XDG_SEAT=seat0 -E XDG_VTNR=8 -E XDG_RUNTIME_DIR="/run/user/$(id -u)" \
  -E DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$(id -u)/bus" -E HOME="$HOME" \
  /usr/bin/kwin_wayland --drm --no-lockscreen --exit-with-session="$Z/session.sh" < "$F"
echo "kwin exit=$? $(date -Is)"
