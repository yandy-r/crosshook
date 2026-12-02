# Native Library search latency and scroll frame time on E1 (KWin)

These are captures from 2026-12-02 for [YAN-2692](https://linear.app/itcn/issue/YAN-2692) ([#884](https://github.com/yandy-r/crosshook/issues/884)). They measure the production native Library page (`crosshook-ui`) with the 500-profile fixture: keystroke-to-photon in `library.search`, and frame time while scrolling `library.grid` and `library.list`. They use the opt-in `library_search` (G5), `library_grid` and `library_list` (G4) scenarios. Unlike the default native scenarios, which drive a stand-in bench view, these run the real shell. See [Native Library scenarios](../../README.md#native-library-scenarios).

## Result

| Check                                                   | Budget (E1)                    | Measured                                                                            | Verdict                   |
| ------------------------------------------------------- | ------------------------------ | ----------------------------------------------------------------------------------- | ------------------------- |
| Search keystroke-to-photon p95, 500 profiles            | ≤ 25 ms                        | 12.9–13.7 ms per run; 13.4 ms over all 120 trials                                   | **Pass**                  |
| Scroll p95 / p99 frame time, grid and list              | ≤ 8.3 / 12.5 ms (120 Hz class) | p95 5.73–5.77 ms, p99 5.78–9.79 ms in every completed run                           | **Pass**                  |
| Scroll pacing: frames over 1.5× the refresh interval    | < 0.5 %                        | 0.17–0.45 % in four run rows; 1.94 % (grid, s1) and 2.53 % (list, s4) in two others | **Fail** (not consistent) |
| Scroll pacing: frames dropped (discarded by compositor) | < 1 %                          | 0–0.67 % in most iterations; 1.3–9.0 % in six iterations                            | **Fail** (not consistent) |

E2 (Steam Deck, ≤ 40 ms search budget) was not measured. This host has no Deck, so that run stays with [YAN-2493](https://linear.app/itcn/issue/YAN-2493).

The scroll pacing failure is tracked in [YAN-2801](https://linear.app/itcn/issue/YAN-2801). Most iterations present every vblank at 180 Hz. Some miss vblanks for part of the 3 s scroll, and the compositor then also discards commits. In one iteration (s3, grid 2) 9.0 % of commits were discarded, so the runner aborted that run (`DISCARD_RATE`).

## Environment

E1 hardware: AMD Radeon RX 9070 XT (`card0`, RADV) drives DP-3, and the NVIDIA GeForce RTX 5070 Laptop GPU (`card1`, NVIDIA 615.78.08) drives HDMI-A-1. Kernel `7.2.15-4-omarchy`, governor `powersave`. The host desktop is Omarchy/Hyprland. Like [`../../B/E1-kwin/`](../../B/E1-kwin/README.md), every capture ran in a bare KWin 6.8.1 DRM session on tty8 ([`run-kwin.sh`](run-kwin.sh), [`session.sh`](session.sh)), because the drivers need KWin's window and input D-Bus API. That session had no Plasma shell and composited with OpenGL ES. The window was on DP-3 at 3840×2160, 180.06 Hz, scale 1.7 ([`kscreen-outputs.txt`](kscreen-outputs.txt)), at 1280×900 logical.

The app used its default renderer. gpui picked the **NVIDIA RTX 5070 Laptop GPU (Vulkan)**, as the app log of s2 shows (`Selected GPU adapter: "NVIDIA GeForce RTX 5070 Laptop GPU" (Vulkan)`). DP-3 is scanned out by the AMD card, so every frame crosses GPUs. The issue did not ask for both GPUs. RADV was run once as a diagnostic for YAN-2801 (see below).

Build: release `crosshook-ui` with sha256 `f3e8bce973d1b358`, built from `f495b702`. The provenance records `5f040e3f`, the same commit after `cargo fmt`, with whitespace-only changes in one file. Fixture: `bench_fixtures --seed 42` (500 profiles). Each capture held the exclusive bench lock, so no build or other capture ran beside it.

## Search (G5 `library_search`)

The probe focuses `library.search`. Each trial alternates `q` (no fixture name contains it, so the grid empties) and Backspace (the 500 cards come back). Latency is the time from the uinput key write to the compositor's presentation of the first frame that shows the filtered result. Each run had 2 iterations of 20 trials; the clock-mapping uncertainty was 0.002 ms.

| Run | p50 ms | p95 ms | p99 ms | Measured | Ambiguous / timeout / early | Status   |
| --- | ------ | ------ | ------ | -------- | --------------------------- | -------- |
| s1  | 9.54   | 13.41  | 13.44  | 40       | 0 / 0 / 0                   | captured |
| s2  | 10.27  | 13.75  | 19.22  | 40       | 0 / 0 / 0                   | captured |
| s3  | 10.38  | 12.88  | 19.08  | 40       | 0 / 0 / 0                   | captured |

All 120 trials: p50 10.1 ms, p95 13.4 ms, max 22.4 ms. Emptying the grid (`q`) took a p50 of 9.7 ms and a p95 of 14.2 ms. Refilling it (Backspace) took a p50 of 10.3 ms and a p95 of 12.5 ms. At 180 Hz that is about two refresh intervals from key to photon. Per-trial evidence: `s*-g5/G5-library_search.csv`.

## Scroll (G4 `library_grid`, `library_list`)

The Library scenarios send a wheel notch every 4 ms (250/s) for 3 s, in legs of 75 down and 75 up. The default G4 scenarios send a notch every 33 ms. gpui moves content by a whole notch per event, with no smooth-scroll animation. At a 33 ms cadence it presents once per notch, so the frame intervals would only measure the input rate. At 250/s, scroll input is pending at every vblank, so the intervals measure whether the renderer keeps up with the display. The probe waits until the 500 cards are loaded (the list scenario first switches to the list), and the runner then waits for the page to go idle. Each run had 3 iterations per scenario.

| Run | Scenario | p50 ms | p95 ms | p99 ms | Over 1.5× % | Intervals | Status                               |
| --- | -------- | ------ | ------ | ------ | ----------- | --------- | ------------------------------------ |
| s1  | grid     | 5.55   | 5.77   | 9.77   | 1.94        | 1751      | captured                             |
| s1  | list     | 5.55   | 5.75   | 5.85   | 0.45        | 1770      | captured                             |
| s2  | grid     | 5.55   | 5.73   | 5.78   | 0.28        | 1774      | captured                             |
| s2  | list     | 5.55   | 5.74   | 5.83   | 0.28        | 1774      | captured                             |
| s3  | grid     | —      | —      | —      | —           | —         | failed: `DISCARD_RATE` (iteration 2) |
| s4  | grid     | 5.55   | 5.74   | 5.82   | 0.17        | 1774      | captured                             |
| s4  | list     | 5.56   | 5.76   | 9.79   | 2.53        | 1742      | captured                             |

The runner pools iterations, so `pacing.csv` in each `s*-g4*` directory splits each run by iteration. It is computed from the raw shim logs by [`pacing.py`](pacing.py) and also gives each iteration's discard share. Most iterations had 0–0.85 % of intervals over 1.5 periods and 0–0.67 % discarded. The outliers:

| Run, scenario, iteration | Over 1.5× % | p95 ms | Discarded % |
| ------------------------ | ----------- | ------ | ----------- |
| s1 grid 1                | 1.88        | 5.75   | 1.84        |
| s1 grid 3                | 2.74        | 5.81   | 1.35        |
| s1 list 1                | 1.36        | 5.75   | 1.34        |
| s3 grid 2                | 10.13       | 9.67   | 9.03        |
| s4 list 1                | 2.40        | 5.81   | 2.34        |
| s4 list 3                | 5.24        | 9.49   | 4.98        |

The p95 and p99 targets hold, apart from two iterations with a p95 of about 9.5 ms. The pacing criteria do not hold run to run, so this is filed as [YAN-2801](https://linear.app/itcn/issue/YAN-2801) and not tuned here.

**RADV diagnostic** (`s4-g4-radv`, `VK_DRIVER_FILES` set to the RADV ICD, so the AMD card both renders and scans out): grid iteration 1 had 66 % of intervals over 1.5 periods, p95 11.1 ms and 16 % discarded, and the run aborted with `DISCARD_RATE`. Rendering on the display GPU is worse, not better, so the cross-GPU copy alone does not explain the misses.

## Files

- `s1-g4`, `s2-g4`, `s3-g4`, `s4-g4`, `s4-g4-radv`: `G4.csv` (where captured), `pacing.csv`, `meta.json`, `provenance.json`.
- `s1-g5`, `s2-g5`, `s3-g5`: `G5.csv`, `G5-library_search.csv` (per trial), `meta.json`, `provenance.json`.
- [`run-kwin.sh`](run-kwin.sh), [`session.sh`](session.sh): the tty8 session (`YAN2692_PLAN=full` for s1–s3, `scroll-gpus` for s4). s2 ran with `--keep` to read the app log for the adapter.

Home paths are replaced by `~`. The raw shim logs are not committed.

A first session (not recorded here) failed with `BEGIN_TIMEOUT` in all but one iteration. A warm 500-profile load finished before the first presented frame, so the probe sent `BENCH_BEGIN` before READY, and the runner ignores markers that arrive before READY. The probe now holds its markers until READY.
