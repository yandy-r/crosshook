#!/bin/bash
# wc.sh IX IY : click at screenshot-display coords (2000-wide shot of the 2688x1620 window at 576,283)
X=$(python3 -c "print(round(576+$1*1.344))"); Y=$(python3 -c "print(round(283+$2*1.344))")
$HOME/.cache/crosshook-orch/yan-3237/tools/click.sh $X $Y
