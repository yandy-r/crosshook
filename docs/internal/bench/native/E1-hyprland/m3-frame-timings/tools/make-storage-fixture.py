#!/usr/bin/env python3
"""make-storage-fixture.py ROOT: 2,001 sibling Wine prefixes (drive_c, five 1-64 KiB files and a
system.reg each) plus one profile whose runtime.prefix_path is p00000, so the native prefix
storage scan discovers every sibling. ROOT is the isolated bench root (XDG_CONFIG_HOME=ROOT/config)."""
import os, sys
root = sys.argv[1]
prefixes = os.path.join(root, "prefixes")
for i in range(2001):
    d = os.path.join(prefixes, f"p{i:05d}", "drive_c", "windows", "system32")
    os.makedirs(d, exist_ok=True)
    for j in range(5):
        with open(os.path.join(d, f"f{j}.dll"), "wb") as fh:
            fh.write(b"\0" * (1024 * (1 + (i * 7 + j) % 64)))
    with open(os.path.join(prefixes, f"p{i:05d}", "system.reg"), "w") as fh:
        fh.write("WINE REGISTRY Version 2\n")
profiles = os.path.join(root, "config", "crosshook", "profiles")
os.makedirs(profiles, exist_ok=True)
with open(os.path.join(profiles, "storage-scan.toml"), "w") as fh:
    fh.write(f'[game]\nname = "Storage Scan Fixture"\nexecutable_path = "{root}/home/game.exe"\n\n'
             f'[launch]\nmethod = "proton_run"\n\n[runtime]\nprefix_path = "{prefixes}/p00000"\n')
