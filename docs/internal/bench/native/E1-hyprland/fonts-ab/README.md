# Native UI embedded-font registration on E1 (A/B)

[YAN-2673](https://linear.app/itcn/issue/YAN-2673) ([#842](https://github.com/yandy-r/crosshook/issues/842)), captured 2026-12-02 on a real display. It complements the targeted headless measurement in [`../../../headless-fonts-register.md`](../../../headless-fonts-register.md).

## Result

Registering the six embedded faces costs about **10 ms of warm start** and **about 1 MB of idle PSS** in the full `crosshook-ui` process. Both are within run-to-run noise of the gates (G2 p95 ≤ 250 ms, G3 ≤ 120 MB) and neither moves a verdict.

| Build                                  | G2 warm READY p50 / p95 / max (ms, n=20) | G3 idle PSS (MB), round 1 / 2 | USS (MB)      | RSS (MB)      |
| -------------------------------------- | ---------------------------------------- | ----------------------------- | ------------- | ------------- |
| `base`: normal six-face registration   | 255.7 / 287.7 / 288.0                    | 226.0 / 223.9                 | 218.2 / 216.0 | 363.0 / 360.9 |
| `nofonts`: the `register` call omitted | 246.1 / 270.3 / 280.2                    | 223.9 / 223.5                 | 216.0 / 215.6 | 361.2 / 360.7 |
| Difference (base − nofonts)            | +9.6 / +17.4 / +7.8                      | +2.1 / +0.4                   | +2.2 / +0.4   | +1.8 / +0.2   |

The process tree was one process in every run (`crosshook-ui` starts no helper processes), so the per-process RSS is the RSS column. The headless probe measured 0.032 ms and 848 KiB for the registration call alone; on the real display the startup difference is larger because the window's first text layout then shapes with the embedded faces instead of the system fallback, and the difference is about the size of the run-to-run spread (base p50 was 258.7 ms in round 1 and 254.4 ms in round 2).

## Method

- **Host:** E1 (RTX 5070 Laptop GPU, NVIDIA 615.78.08, kernel `7.2.15-4-omarchy`, governor `powersave`), Omarchy/Hyprland 0.56.2. The window opened on HDMI-A-1 (NVIDIA scan-out, 3840×2160 at 60 Hz, scale 1), tiled to 2688×1620. Renderer `auto` with only the NVIDIA Vulkan ICD visible (`VK_LOADER_DRIVERS_SELECT='nvidia*'`); without it gpui picked the RX 9070 XT (RADV).
- **Builds:** both from `main` at `a0cf25d1` in one detached worktree, `cargo build --release -p crosshook-ui`; the control applies only [`control.diff`](control.diff) (bench-only, never committed; no user-facing switch). sha256 prefixes: base `712ca65eb49f8c10`, nofonts `ea5c5b1059badfcf`.
- **Harness:** YAN-785's native runner (`scripts/bench/bench_headless.py`) on the real session (`--display host`, added in this PR), through [`../tools/ab_driver.py`](../tools/ab_driver.py). G2 is the runner's warm series (an untimed warm-up launch, then 10 hyperfine launches to compositor-presented `READY`); G3 is the production shell (`CROSSHOOK_BENCH_NATIVE_IDLE=1`) after a 20 s settle, from `smaps_rollup` of the process tree. Fixtures: the `--empty` seed-42 tree. Order base, nofonts, base, nofonts, under the exclusive bench lock with no build running.

```sh
VK_LOADER_DRIVERS_SELECT='nvidia*' dbus-run-session -- python3 docs/internal/bench/native/E1-hyprland/tools/ab_driver.py \
  --repo . --out <out> --generator <bench_fixtures> \
  --variant base=<crosshook-ui-base> --variant nofonts=<crosshook-ui-nofonts> --fixture empty --g2 --idle --rounds 2
python3 docs/internal/bench/native/E1-hyprland/tools/summarize_ab.py <out>
```

Raw output: [`results.json`](results.json), [`summary.jsonl`](summary.jsonl) and per run `g2/hyperfine.json`, `g2/startup.jsonl`, `idle/pidstat.txt`, `idle/perf-stat.txt`. Home paths are replaced by `~`.

## Limitations

- One host, one compositor (Hyprland), a 60 Hz output. The M0-06 E1 desktop (Fedora/KDE, 180 Hz) is gone, so these numbers do not compare with the spike tables.
- The page cache was warm (G2); a cold G1 needs a root page-cache drop and was not run.
- G3 is one sample per run after the settle, two runs per build.
