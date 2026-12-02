# E1 checkpoint dry run, 2026-12-02

A dry run of [`scripts/bench/hardware-checkpoint.sh`](../../../../../../scripts/bench/hardware-checkpoint.sh) for [YAN-788](https://linear.app/itcn/issue/YAN-788). It is not the v0.7.0-alpha.1 checkpoint: that one runs on the commit being tagged and goes in `docs/internal/perf/checkpoints/v0.7.0-alpha.1/`, which `release.yml` requires. This directory is outside that path, so no release reads it.

- **Build:** `main` at `a0cf25d1` (release `crosshook-ui` and Classic, the local Flatpak bundle), plus this PR's tooling.
- **Host:** E1, Omarchy/Hyprland 0.56.2, NVIDIA 615.78.08, HDMI-A-1 at 60 Hz. The bundle was installed into an isolated `FLATPAK_USER_DIR`.
- **Result:** [`E1.md`](E1.md) and [`E1.json`](E1.json), which pass `check_checkpoint.py --tag v0.7.0-alpha.1`. Raw runner output is in [`raw/`](raw/), with home paths replaced by `~`.

Status **failed** at the alpha ratio (2×). Each gap has a follow-up:

| Row                   | Value              | Gate (alpha.1)  | Follow-up                                          |
| --------------------- | ------------------ | --------------- | -------------------------------------------------- |
| G3 native idle PSS    | 246.6 MB           | ≤ 240 (2 × 120) | [YAN-2795](https://linear.app/itcn/issue/YAN-2795) |
| G10 installed delta   | +32.1 MB vs v0.6.1 | ≤ +30 MB        | [YAN-2796](https://linear.app/itcn/issue/YAN-2796) |
| G4 native scroll      | not measured       | required        | [YAN-2797](https://linear.app/itcn/issue/YAN-2797) |
| Frame pacing, gamepad | not applicable     | —               | [YAN-2797](https://linear.app/itcn/issue/YAN-2797) |
| E2 (Deck)             | not run            | from alpha.2    | [YAN-2493](https://linear.app/itcn/issue/YAN-2493) |

These gates pass:

- G1 600.9 ms (1.20× the target)
- G2 341.9 ms (1.37×)
- G7 0.18 % CPU and 0.80 wakeups/s on the UI main thread
- G8 11.1 ms p95 frame interval with 4.2 MB growth
- G5 route switch 17.1 ms

G7 counts wakeups of the main thread only. The NVIDIA driver's own 100 Hz thread in the process is described in [`bench/native/E1-hyprland/bridge-idle/`](../../../../bench/native/E1-hyprland/bridge-idle/README.md).
