# Variant B (tuned Tauri) summary

Variant B is Classic with M0-03 (async IPC) and M0-08 (render and runtime pass) merged. This page collects every B capture and check on E1 and points at the rest. Method, metric IDs and thresholds: [`../README.md`](../README.md) and [`../spike-matrix.md`](../spike-matrix.md). Tracking: [YAN-2464](https://linear.app/itcn/issue/YAN-2464) ([#823](https://github.com/yandy-r/crosshook/issues/823)).

## Captures

| Directory                                             | Date          | Host session                                         | Build                                  | Metrics                                     |
| ----------------------------------------------------- | ------------- | ---------------------------------------------------- | -------------------------------------- | ------------------------------------------- |
| [`E1/`](E1/README.md)                                 | 2026-11-26/27 | Fedora 45, KDE Plasma (KWin 6.8.3), NVIDIA 620.73.04 | app `ff035d9d` (native)                | G1–G5, G7–G10 (M0-06 baseline)              |
| [`E1-flatpak/`](E1-flatpak/README.md)                 | 2026-11-26/27 | same                                                 | app `ff035d9d` (Flatpak)               | G1–G5, G7–G9                                |
| [`E1-nvidia-only/`](E1-nvidia-only/README.md)         | 2026-11-28    | same, AMD output off                                 | app `ff035d9d` (native)                | G4, G8                                      |
| [`E1-kwin/`](E1-kwin/README.md)                       | 2026-11-30    | Omarchy, bare KWin DRM on tty8, NVIDIA 615.78.08     | `main` `bc78b9c5` (native)             | G4, G5, G8                                  |
| [`E1-hyprland/`](E1-hyprland/README.md)               | 2026-12-01/02 | Omarchy/Hyprland 0.56.2, NVIDIA 615.78.08            | `main` `72067217` (native and Flatpak) | Scroll and DMA-BUF checks, G2, G3, G10      |
| [`E1-kwin-g8-harness/`](E1-kwin-g8-harness/README.md) | 2026-12-02    | Omarchy, bare KWin DRM on tty8, NVIDIA 615.78.08     | `main` `a0cf25d1` (native)             | G8, pre- and post-YAN-2442 harness          |
| [`E3/`](E3/README.md), [`E3-sw/`](E3-sw/README.md)    | 2026-11-27    | M0-06 host, AMD and llvmpipe                         | app `ff035d9d`                         | see [`spike-matrix.md`](../spike-matrix.md) |

The rows after M0-06 ran on a different desktop and driver, so they are compared only loosely with the baseline.

## E1 results

Times in ms (p50 / p95, or median / IQR / p95 where M0-06 reported it); memory in MB. The M0-06 columns are copied from [`spike-matrix.md`](../spike-matrix.md#e1-nvidia-b-native-and-flatpak).

| Metric                          | M0-06 native         | M0-06 Flatpak        | Later re-checks (native unless noted)                            | Gate (E1)        | Verdict                                   |
| ------------------------------- | -------------------- | -------------------- | ---------------------------------------------------------------- | ---------------- | ----------------------------------------- |
| G1 cold READY                   | 1196 / 23 / 1240     | 1370 / 16 / 1409     | not re-run (needs a root page-cache drop)                        | p95 ≤ 500        | not met                                   |
| G2 warm READY                   | 970 / 13 / 996       | 1029 / 19 / 1066     | Hyprland, CSV: 743.7 / 751.8; Flatpak 1036.5 / 1103.0            | p95 ≤ 250        | not met                                   |
| G3 idle PSS / USS               | 390 / 296            | 482 / 368            | Hyprland: 535 / 437; Flatpak 629 / 487                           | ≤ 120            | not met                                   |
| G4 `library`                    | 200 / 217            | not captured         | KWin DRM: 204.1 / 214.8                                          | p95 ≤ 8.3        | not met                                   |
| G4 `settings`                   | 111 / 244            | not captured         | KWin DRM: 109.7 / 232.2                                          | p95 ≤ 8.3        | not met                                   |
| G4 `console`                    | not captured         | not captured         | NVIDIA-only: 77.6 / 133.3; KWin DRM: 48.7 / 137.5                | p95 ≤ 8.3        | not met                                   |
| G5 `search` / `route_switch`    | 204 / 224, 159 / 187 | 215 / 245, 164 / 246 | KWin DRM: 195.8 / 211.4, 138.6 / 168.2                           | ≤ 25 / ≤ 50      | not met                                   |
| G6 stalls                       | no producer          | no producer          | —                                                                | 0 stalls > 16 ms | waived on E1                              |
| G7 idle CPU / wakeups/s         | 0.90 % / 1.40        | 2.74 % / 3.09        | —                                                                | ≤ 0.2 % / ≤ 2    | not met / met (native), not met (Flatpak) |
| G8 frame p50 / p95              | 194 / 205            | 233 / 250            | NVIDIA-only: 166.5 / 261.0; KWin DRM: 164.4 / 259.7              | p95 ≤ 1 interval | not met                                   |
| G8 memory growth / peak PSS     | 55.2 / 824           | 119.5 / 923          | NVIDIA-only: 74.8 / 847; KWin DRM: 113.9 / 892.7                 | growth ≤ 15      | **not met**                               |
| G9 resize                       | 27.8 / 38.9          | 33.3 / 38.9          | —                                                                | none             | —                                         |
| G10 binary / bundle / installed | 36.8 / 9.1 / 37.0    | (same bundle)        | `72067217`: 30.5 / 18.7 / 62.6 (bundle now ships Native Preview) | binary ≤ 25      | not met                                   |

**G8 memory growth is not under 15 MB.** Every 50,000-line replay grew B by 55 to 195 MB, so the YAN-2464 G8 confirmation fails. [YAN-2667](https://linear.app/itcn/issue/YAN-2667) ran the pre- and post-YAN-2442 harness against one binary on KWin ([`E1-kwin-g8-harness/`](E1-kwin-g8-harness/README.md)): both measured 109–195 MB, so the harness does not explain the gap against M0-06. The growth stays with [YAN-2536](https://linear.app/itcn/issue/YAN-2536).

## Interactive checks (E1, 2026-12-01)

Details: [`E1-hyprland/`](E1-hyprland/README.md).

| Check                                                                          | Native   | Flatpak  |
| ------------------------------------------------------------------------------ | -------- | -------- |
| Default launch logs `decision=disabled_for_nvidia nvidia_gpu=true` and renders | pass     | pass     |
| `WEBKIT_DISABLE_DMABUF_RENDERER=0` logs `decision=user_override` and renders   | pass     | pass     |
| Library grid: wheel scrolls, no JS momentum, no scroll chaining                | pass     | pass     |
| Console drawer (50,000 lines): same                                            | pass     | pass     |
| Hero Detail: wheel over the tab panel scrolls the page                         | **fail** | **fail** |

Hero Detail ignores the wheel over its tab panel when DMA-BUF is off (the NVIDIA default) and scrolls normally with it on; follow-up [YAN-2776](https://linear.app/itcn/issue/YAN-2776).

The 2026-11-25 shipping `v0.6.1` DMA-BUF check is in [`../A/summary.md`](../A/summary.md).

## Open items

- [YAN-2776](https://linear.app/itcn/issue/YAN-2776): Hero Detail wheel scrolling with DMA-BUF off.
- [YAN-2536](https://linear.app/itcn/issue/YAN-2536): G5 `toggle_optimization` `MARK_TIMEOUT` on the KWin re-check.
- G1 and the full G4/G5/G8/G9 set on current `main` need a KWin session and a root page-cache drop; the latest values are the 2026-11-30 KWin DRM re-check.
- E3 on a single-GPU Mesa desktop: [YAN-2054](https://linear.app/itcn/issue/YAN-2054). Steam Deck: [YAN-2492](https://linear.app/itcn/issue/YAN-2492).
