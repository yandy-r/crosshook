# Native UI cover art on E1: idle PSS, UI-thread decode and texture budget

[YAN-2684](https://linear.app/itcn/issue/YAN-2684) ([#841](https://github.com/yandy-r/crosshook/issues/841)), captured 2026-12-02 on a real display with the 500-profile fixture. These are the hardware criteria split out of YAN-820.

## Results

| Criterion                                                    | Result                                                                                                                                                                                                                                            |
| ------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Idle PSS after visiting all routes ≤ 120 MB                  | **Not met: 285.3 MB** (USS 278.8), flat over 60 s ([`idle-after-routes.csv`](idle-after-routes.csv)). Tracked in [YAN-2795](https://linear.app/itcn/issue/YAN-2795).                                                                              |
| No decode on the UI thread during a fast Library scroll      | **Met.** 0 of 15,416 UI-thread samples had a decode frame; all 19,802 decode samples ran on worker threads ([`perf-decode-threads.txt`](perf-decode-threads.txt)). The debug stall detector (> 4 ms) logged nothing in two debug runs.            |
| Texture memory under the 96 MB budget plus gpui's atlas copy | **Met for the CPU-side cache:** at most 95.85 MB through a scroll over all 500 covers, with 409 evictions, each followed by `cx.drop_image` ([`debug-texture-trace.txt`](debug-texture-trace.txt)).                                               |
| Evicted textures leave the atlas                             | **Bounded, not shown to shrink.** The NVIDIA per-process framebuffer rose from 144 to 272 MB in the first pass over the list and stayed at 272 MB through the later scrolls and evictions. It never grew past that, but it did not shrink either. |

Process memory grows more than the texture budget explains. A release-build scroll over all 500 covers took PSS from 285 to a 498 MB peak and left it at 432.3 MB idle ([`scroll.csv`](scroll.csv), [`idle-after-scroll.csv`](idle-after-scroll.csv)). The debug run went from 381 to 573 MB ([`debug-scroll.csv`](debug-scroll.csv)). The CPU cache is capped at 96 MB, so the rest is somewhere else: allocator retention after evictions, driver mappings, or the atlas. YAN-2795 has the breakdown work.

All nine routes rendered, with route switches taking 8–42 ms ([`routes.txt`](routes.txt)).

## Method

- **Host:** E1, NVIDIA 615.78.08 (renderer `auto` with only the NVIDIA ICD visible; the status bar reported `adapter="NVIDIA GeForce RTX 5070 Laptop GPU" backend=Vulkan`), Omarchy/Hyprland 0.56.2. The window was 2688×1620 on HDMI-A-1 at 60 Hz. The run held the exclusive bench lock and the screen.
- **Builds:** `main` at `a0cf25d1` plus this PR's `tracing::trace!` in `CoverArt::finish`, in release and debug. Release builds do not emit the trace line, so the texture numbers come from the debug build.
- **Fixtures:** seed-42 materialized into an isolated XDG root. The canonical fixture has only `portrait` image rows, while the native Library asks for `cover`. Each run therefore copied the 500 portrait rows as `cover` rows in the materialized `metadata.db`, so cards load the seeded 600×900 JPEG instead of trying the Steam CDN. The fixture fix is [YAN-2798](https://linear.app/itcn/issue/YAN-2798).
- **Input:** a uinput pointer through Hyprland's libinput (the YAN-2464 [`uin.py`](../../../B/E1-hyprland/scroll-check/uin.py); `natural_scroll` on, so +1 scrolls down).
  - **Routes:** sidebar clicks on Install & Run, Health, Host Tools, Proton Manager, Browse, Discover, Compatibility and Settings, 3 s each, then back to Library.
  - **Idle:** 20 s settle, then 60 s sampled.
  - **Scroll:** 700 notches down at 40 ms (to the last row), then 700 up.
  - **Decode profile:** a debug build, 3 × 150 notches down and up at 15 ms, under `sudo perf record -F 999 -g -p <pid> -- sleep 30`.
  - **Eviction:** a debug build, 700 notches down at 150 ms, so covers finish loading and the budget fills.
- **Samplers:** every 0.5 s, `smaps_rollup` PSS/USS and `nvidia-smi pmon -s m` framebuffer MB for the app process. `crosshook-ui` runs as one process.
- Screenshots: [`shots/`](shots/).
