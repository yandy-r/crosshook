#!/bin/bash
# click.sh X Y (global layout coords)
hyprctl dispatch "hl.dsp.cursor.move({ x = $1, y = $2 })" >/dev/null
sleep 0.15
YDOTOOL_SOCKET=${YDOTOOL_SOCKET:-/run/user/$(id -u)/y3039.sock} ydotool click 0xC0 >/dev/null 2>&1
