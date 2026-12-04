#!/bin/sh
# /app/bin/crosshook-native in the CrossHook Flatpak (M5-06).
#
# `crosshook-native` was the Flatpak command until the native UI became the default. Exported
# desktop entries carry `flatpak run --command=crosshook-native dev.crosshook.CrossHook`, and so
# do Steam non-Steam shortcuts, pinned launchers and user scripts created from them. This shim
# keeps every one of those working: it replaces itself with the native UI, so argv (none, or
# whatever Steam or a launcher appends), the exit status and signals pass through unchanged.
#
# Support escape hatch: CROSSHOOK_SHIM_TARGET=classic starts the Classic UI instead, for
# example `flatpak override --user --env=CROSSHOOK_SHIM_TARGET=classic dev.crosshook.CrossHook`.
# Any other value, or none, starts the native UI.
#
# It runs inside the sandbox and starts only CrossHook's own binaries, so the ADR-0001 host
# gateway does not apply.
case "${CROSSHOOK_SHIM_TARGET-}" in
  classic) exec /app/bin/crosshook-classic "$@" ;;
  *) exec /app/bin/crosshook-ui "$@" ;;
esac
