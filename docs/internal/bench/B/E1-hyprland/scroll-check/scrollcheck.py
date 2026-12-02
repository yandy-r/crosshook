#!/usr/bin/env python3
"""scrollcheck.py <label> <geom 'x,y wxh'> <cursor_x> <cursor_y> [header_h] [mask x0-x1,...]
Wheel-driven native scroll check (Hyprland natural_scroll=true, so +1 scrolls content down)."""
import json, os, subprocess, sys, time
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw
label, geom, cx, cy = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4]
header_h = int(sys.argv[5]) if len(sys.argv) > 5 else 0
masks = [tuple(int(v) for v in m.split("-")) for m in sys.argv[6].split(",")] if len(sys.argv) > 6 and sys.argv[6] else []
out = Path(os.environ.get("SCROLLCHECK_OUT", Path.home() / ".cache/crosshook-scrollcheck")) / label
out.mkdir(parents=True, exist_ok=True)
uin = str(Path(__file__).resolve().with_name("uin.py"))
def shot(name):
    p = out / f"{name}.ppm"; subprocess.run(["grim", "-t", "ppm", "-g", geom, str(p)], check=True); return p
def diff(a, b, box=None):
    A, B = Image.open(a).convert("L"), Image.open(b).convert("L")
    for x0, x1 in masks:
        for im in (A, B): ImageDraw.Draw(im).rectangle((x0, 0, x1, im.height), fill=0)
    if box: A, B = A.crop(box), B.crop(box)
    return ImageChops.difference(A, B).getbbox()
def wheel(d, n, ms, post="0.3"):
    import os
    subprocess.run([uin, "wheel", str(d), str(n), str(ms)], check=True, env={**os.environ, "UIN_POST": post})
subprocess.run(["hyprctl", "dispatch", f"hl.dsp.cursor.move({{ x = {cx}, y = {cy} }})"], check=True, capture_output=True)
time.sleep(0.6)
r = {"label": label}
wheel(-1, int(__import__("os").environ.get("END_NOTCHES", "400")) + 30, 4); time.sleep(1.5)
s0 = shot("s0"); time.sleep(1.0); s0b = shot("s0b"); r["idle_change"] = diff(s0, s0b)
moved = []
prev = s0b
for i in range(3):
    wheel(1, 1, 0); time.sleep(0.6); cur = shot(f"notch{i}"); moved.append(diff(prev, cur) is not None); prev = cur
r["single_notch_moved"] = moved
# settle after a 10-notch burst: grab frames until two consecutive grabs are identical
wheel(1, 10, 30, post="0"); t0 = time.monotonic(); prev = shot("settle-0"); settle = None
for i in range(1, 40):
    cur = shot(f"settle-{i}")
    if diff(prev, cur) is None:
        settle = round((time.monotonic() - t0) * 1000); break
    prev = cur
r["settle_ms_after_last_notch_upper_bound"] = settle
END = int(__import__("os").environ.get("END_NOTCHES", "400")); wheel(1, END, 4); time.sleep(1.5); e1 = shot("end1")
wheel(1, 30, 40); time.sleep(1.2); e2 = shot("end2")
r["at_end_extra_notches_changed"] = diff(e1, e2)
if header_h: r["header_changed_top_vs_end"] = diff(s0b, e1, (0, 0, Image.open(s0b).width, header_h))
wheel(-1, END + 30, 4); time.sleep(1.5); t1 = shot("top1")
r["back_to_top_matches_start"] = diff(s0b, t1) is None
print(json.dumps(r)); (out / "result.json").write_text(json.dumps(r, indent=1))
