# Library cover art in gpui's atlas on E1: footprint-weighted budget and packed textures

[YAN-2850](https://linear.app/itcn/issue/YAN-2850) ([#1334](https://github.com/yandy-r/crosshook/issues/1334)) and [YAN-3131](https://linear.app/itcn/issue/YAN-3131) ([#1335](https://github.com/yandy-r/crosshook/issues/1335)), captured 2026-12-07 on E1 with the 500-profile fixture. It follows [`../idle-memory/`](../idle-memory/README.md), which left one scroll growth: gpui's sprite atlas.

## Result

After two full Library scrolls over all 500 covers, gpui's atlas holds about a third of what it did. Idle memory after visiting the routes drops too, and scrolling is unchanged.

| Renderer (runs per build)      | Measure                          | Base: after routes | After scroll 1 | After scroll 2 | PR: after routes | After scroll 1 | After scroll 2 |
| ------------------------------ | -------------------------------- | ------------------ | -------------- | -------------- | ---------------- | -------------- | -------------- |
| lavapipe (3)                   | atlas `memfd: allocation fd`, MB | 65.5               | 229.1          | 229.1          | 50.3             | 89.9           | 89.9           |
| lavapipe (3)                   | whole-process PSS, MB            | 263.0              | 425.4          | 426.1          | 253.7            | 292.5          | 293.3          |
| NVIDIA (1)                     | per-process framebuffer, MB      | 143                | 271            | 271            | 127              | 191            | 191            |
| `auto` = RADV, the default (2) | whole-process PSS, MB            | 149.1              | 148.1          | 148.6          | 151.9            | 151.8          | 152.5          |

Medians of the runs ([`summary.md`](summary.md); every phase of every run is in it). On RADV the atlas lives in VRAM, outside PSS, so its PSS does not move; the 3 MB difference is file-backed pages, which vary by that much between runs of one binary ([`../idle-memory/`](../idle-memory/README.md#whether-g3-is-met-depends-on-file-backed-pages-not-on-the-app)).

- **YAN-2850 criterion 1 (lavapipe):** PSS after a full scroll rose by 38.8 MB over the idle value (253.7 → 292.5), inside the 48 MiB cover budget. Base rose by 162.4 MB with a 96 MB budget.
- **YAN-2850 criterion 2 (NVIDIA):** the framebuffer grew by 64 MB during a scroll, against 128 MB before.
- **No growth slope:** the second scroll adds nothing in either build. Base was already bounded, at the budget times its packing loss. The PR's 48 MiB budget is an accounting limit, not a hard ceiling: the atlas exceeds it while the wanted covers alone are larger, and by a few MB when evictions leave partly used shelves (see the re-check below).
- **YAN-3131 (idle):** after the routes, the lavapipe atlas holds 15.2 MB less (65.5 → 50.3) and PSS is 9.3 MB lower. The NVIDIA framebuffer is 16 MB lower.

### Final build re-check

Review found that covers trimmed in `want()` while a view draws were not dropped from the atlas (see [What changed](#what-changed-crosshook-uisrcmedia)). The fixed build (`f018ffc6`, see [Method](#method)) was re-measured: three lavapipe runs (two of them with four scroll cycles) and one NVIDIA run, labelled `final-*` in [`summary.md`](summary.md).

| Run            | After routes | Scroll 1 | Scroll 2 | Scroll 3 | Scroll 4 |
| -------------- | ------------ | -------- | -------- | -------- | -------- |
| lavapipe r1    | 49.7         | 101.5    | 105.3    | –        | –        |
| lavapipe r2    | 50.3         | 90.0     | 90.0     | 90.0     | 90.0     |
| lavapipe r3    | 49.6         | 90.0     | 90.0     | 90.0     | 90.0     |
| NVIDIA r1 (fb) | 143          | 207      | 207      | –        | –        |

Values are the lavapipe atlas `memfd` and the NVIDIA framebuffer, in MB. The median matches the first PR build. Lavapipe r1 kept 11–15 MB more: which tiles share a shelf depends on load timing, and a shelf is reused only once all its tiles are freed ([What only gpui could fix](#what-only-gpui-could-fix)). Its PSS after scroll 2 was 55.5 MB over the idle value, 5 MB beyond the budget; the median run's was 39.8 MB. The NVIDIA framebuffer grew by 64 MB, as with the first PR build; its idle value moves by about 16 MB between runs.

Scroll presentation intervals were the same (medians of all scroll cycles, p50 / p95 in ms): lavapipe 36.5 / 49.3 before and 36.3 / 48.7 after, RADV 36.4 / 50.8 and 35.5 / 50.7, NVIDIA 35.8 / 50.7 and 35.7 / 50.3. The uinput driver sends a notch every 40 ms, so input paces these; they show no added stall, and are not a G4 frame-time capture.

## Why the atlas grew

gpui-pre 0.3.14's `gpui_wgpu::WgpuAtlas` stores images on pages of at least 1024×1024 BGRA (4 MiB), packed by etagere 0.2's bucketed shelf allocator. A shelf is as tall as its tiles (rounded up to 32 px for covers), and its space is reused only when every tile in it is freed; a page is freed only when all its tiles are. The cover cache weighed each cover by its decoded bytes, so its 96 MiB budget held about 230 covers of 285×380 px. Those pack 6 to a page (3 per shelf row, 2 shelves, the rest of the page unused), so the atlas held 39 pages, 156 MiB, for them. That is the 143–163 MB scroll growth measured on lavapipe here and in YAN-2795: the budget times the packing loss, not a leak. Evictions did free their tiles and pages.

## What changed (`crosshook-ui/src/media`)

- **`atlas.rs`** models the page and shelf rules above: `footprint(size)` is a tile's share of its page. A unit test checks the model against etagere 0.2.15 itself, which `crosshook-ui` now has as a dev-dependency at the version gpui already uses.
- **The cover cache weighs covers by their atlas footprint**, so its budget accounts for the atlas (an accounting limit: wanted covers and partly used shelves can take it over), and the default budget is 48 MiB (144 grid covers).
- **Covers still wanted are never evicted.** The visible range plus one prefetch row stays cached even when it is larger than the budget, so a large window cannot thrash. Covers that scroll out of the wanted range are evicted at the next `want`, down to the budget, which counts footprints; partly used shelves can still hold a few MB more ([What only gpui could fix](#what-only-gpui-could-fix)). Views call `want` while drawing, when gpui has taken the window out of the app and `cx.drop_image(.., None)` cannot reach its atlas, so those drops are deferred with `cx.defer` (a gpui test checks `Window::has_image_atlas_entry`). The profile editor's backdrops have the same pre-existing problem: [YAN-3297](https://linear.app/itcn/issue/YAN-3297).
- **Grid textures pack the atlas.** `packed_size` picks, between 1.25× and 1.5× the 190 px minimum card, the width that needs the least atlas per tile, and the widest among equals. That is 240×320 at scale 1 (12 per page, 341 KiB each, from 683 KiB at 285×380), 384×512 at 1.5 (4 per page, from 2), and 512×683 at 2 (2 per page, from 1).

The cover pipeline is otherwise unchanged: loads, cancellation, placeholders, release of the CPU pixels after the first paint, the atlas-reset reload, and the `game_image_cache` rows. Nothing is persisted.

## What only gpui could fix

A page stays alive while any tile on it is, and a shelf's free space is reused only when the whole shelf is free. Evictions out of load order (a jump, or load timing) can therefore leave partly used shelves and pages: 11–15 MB in one of six PR runs, and up to 4 MiB in the seeded-jump test. Compacting the atlas or freeing tiles individually needs a gpui change; it is not needed at today's numbers, and is noted for the gpui bump (YAN-906).

## Art quality

Base and PR were captured side by side in a nested sway (`WLR_BACKENDS=wayland`) at output scale 1 and 2, with the first 40 fixture rows pointing at real Steam `library_600x900.jpg` covers. The grid art is indistinguishable at both scales. At scale 1 a 240×320 texture covers cells up to 1.26× the 190 px minimum card without upscaling, and at scale 2 512×683 covers 1.35×. With four or more columns the column fit never stretches a cell that far. With three or fewer columns (a Library pane narrower than about 800 px) cells can be wider, and covers are upscaled where base's 285 px texture was not, by up to about 1.2× at two columns; at one column both builds upscale (up to 1.65×, from 1.39×). We accepted that for narrow windows rather than reload covers on every resize. List thumbnails are unchanged. The screenshots are not committed (third-party cover art).

## Method

- **Host:** E1 (`g7`), Omarchy/Hyprland 0.57.2, kernel `7.3.6-11-omarchy`, Mesa 26.3.1 (RADV, RX 9070 XT), NVIDIA 620.73.04 (RTX 5070 Laptop). lavapipe is Mesa's `vulkan-swrast` 26.2.5 from the pacman cache, extracted into a private directory and selected with `VK_DRIVER_FILES`, with `__EGL_VENDOR_LIBRARY_FILENAMES` pointing at a missing file; it was not installed.
- **Builds:** release `crosshook-ui`. Base: `main` at `d2390b7c` (sha256 `794ed65c…`). PR: `1d5b6a5d` (sha256 `f1e12667…`), before the review fix. Final: `f018ffc6` (sha256 `c7f9d401…`), with it.
- **Driver:** [`../idle-memory/tools/memrun.py`](../idle-memory/tools/memrun.py) with `--phases start,routes,scroll --scroll-cycles 2`: the production shell under the bench presentation shim in an isolated XDG tree, the window floating at 2688×1620 on HDMI-A-1, 20 s settles, each scroll 700 wheel notches down and 700 up at 40 ms through a uinput pointer. Base and PR runs alternated (lavapipe ×3, RADV ×2, NVIDIA ×1 each) under the exclusive bench lock, with no build running. `--scroll-cycles` and the Settings click position in `nav.json` are new in this PR (the sidebar moved since YAN-2795).
- **Summary:** [`tools/summarize_atlas.py`](tools/summarize_atlas.py) `runs/*` writes [`summary.md`](summary.md).
- Per-run samples and scroll presentation stats: [`runs/`](runs/). Raw `smaps` and screenshots are not committed.

```sh
flock -x ~/.cache/crosshook-orch/build.lock python3 docs/internal/bench/native/E1-hyprland/idle-memory/tools/memrun.py \
  --repo . --binary <crosshook-ui> --generator <bench_fixtures> --out <dir> --vk lvp|auto|nvidia \
  [--lvp-icd <lvp_icd.json> --env __EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent.json] \
  --phases start,routes,scroll --scroll-cycles 2
python3 docs/internal/bench/native/E1-hyprland/cover-atlas/tools/summarize_atlas.py <dir>...
```

## Regression test

`media::image_cache::budget_tests` scrolls a 500-cover, 11-column grid down and up three times, applies every eviction to a model of gpui's atlas pages on the real etagere allocator, and checks that the atlas stays within the budget plus the wanted covers and one page, and does not grow from one scroll to the next. A second test jumps 300 times between seeded random rows and checks the same bound plus two pages (it peaks at 52 MiB). With the base weighting (decoded bytes), 285×380 covers and a 96 MiB budget, the same test fails: the atlas peaks at 160 MiB.

## Limitations

- One host and one window size. Cover counts per screen, and so the wanted set, scale with the window.
- The hosted `native-headless` gate (lavapipe) is measured by this PR's CI; see [`../../github-hosted-gate.md`](../../github-hosted-gate.md).
- The atlas model mirrors gpui-pre 0.3.14 and etagere 0.2.15. The gpui bump (YAN-906) must re-check it; the model test fails if etagere's packing changes.
