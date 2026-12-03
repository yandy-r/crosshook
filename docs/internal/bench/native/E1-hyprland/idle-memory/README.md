# Native UI idle memory on E1: breakdown and fixes

[YAN-2795](https://linear.app/itcn/issue/YAN-2795) ([#935](https://github.com/yandy-r/crosshook/issues/935)), captured 2026-12-02 on E1 with the 500-profile fixture. It follows the cover-art run in [`../cover-art/`](../cover-art/README.md), which measured 285 MB idle after visiting the routes and 432 MB after a Library scroll.

## Result

Two changes in `crosshook-ui` cut the memory the app owns. With the default renderer it is halved at idle and down by about 85 % after a full Library scroll. On NVIDIA and lavapipe it is down by 40–44 % at idle and by 72–77 % after a scroll:

- **A fixed glibc mmap threshold.** `platform::allocator::tune()` sets `M_MMAP_THRESHOLD` to 128 KiB at startup.
- **No CPU copy of painted covers.** `media::paint_cover` paints a Library cover, then `Cover::release_pixels` frees its decoded pixels. gpui's atlas keeps its own copy.

The app's private anonymous memory (malloc heap and anonymous mappings) changed as follows. The other numbers are covered below.

| Renderer (window 2688×1620, covers loaded)  | Idle after routes: before | After       | After scrolling all 500 covers: before | After       |
| ------------------------------------------- | ------------------------- | ----------- | -------------------------------------- | ----------- |
| `auto` (RADV, the default on E1), 2 rounds  | 85.0 / 80.1               | 39.7 / 39.9 | 246.8 / 232.6                          | 36.7 / 38.9 |
| NVIDIA (`VK_LOADER_DRIVERS_SELECT=nvidia*`) | 98.1                      | 58.4        | 255.8                                  | 58.0        |
| lavapipe                                    | 123.9                     | 68.8        | 231.9                                  | 65.8        |

Values are MiB of private anonymous memory (the tools divide by 1024; the docs write MB). Whole-process PSS fell by 40–54 MB at idle after routes, and by 166–211 MB after a scroll ([`summary-final.md`](summary-final.md); frame intervals from `runs/*/scroll-frames.json`):

| Run       | PSS after routes: before | After | PSS after scroll: before | After | Scroll frame interval p50 / p95: before | After       |
| --------- | ------------------------ | ----- | ------------------------ | ----- | --------------------------------------- | ----------- |
| `auto` r1 | 236.7                    | 191.0 | 398.6                    | 188.0 | 37.7 / 52.2                             | 38.5 / 52.8 |
| `auto` r2 | 232.1                    | 192.2 | 384.6                    | 191.2 | 37.9 / 51.6                             | 37.9 / 52.4 |
| NVIDIA    | 343.4                    | 302.9 | 502.1                    | 304.0 | 38.0 / 52.6                             | 38.4 / 52.4 |
| lavapipe  | 334.1                    | 280.5 | 589.8                    | 423.6 | 37.9 / 48.4                             | 37.7 / 49.3 |

Values are MB and ms. Frame intervals are compositor presentations during the scroll. The uinput driver sends a notch every 40 ms, so the input rate paces them: the identical p50/p95 shows the change added no stall that the scroll could see, but this is not a frame-time benchmark (G4 is YAN-2797). Every run, before and after, has one presentation gap of 850–900 ms. The app's memory no longer grows with scrolling on a GPU renderer: private anonymous memory after the scroll is at or below its idle-after-routes value, and PSS within about 1 MB of it.

### Whether G3 is met depends on file-backed pages, not on the app

PSS also counts the file pages a process has mapped: the `crosshook-ui` binary and every GPU driver library it loaded. That part is 100–150 MB on E1. It moved by about 50 MB between captures of the same base binary, about an hour apart (times are UTC):

| Mapping class (same base binary, `auto`, idle after routes) | 22:40Z PSS | 22:40Z RSS | 23:45Z PSS | 23:45Z RSS |
| ----------------------------------------------------------- | ---------- | ---------- | ---------- | ---------- |
| `crosshook-ui` binary                                       | 45.4       | 45.4       | 52.6       | 52.6       |
| NVIDIA libraries (loaded and unused under RADV)             | 25.5       | 59.4       | 55.0       | 59.3       |
| `libLLVM` (Mesa's GL driver, loaded and unused)             | 3.7        | 24.9       | 21.5       | 24.7       |

Values are MB. Two effects explain the swing:

- **Shared pages.** The driver libraries had the same resident size in both captures. At 22:40Z other desktop processes mapped the same pages, so PSS split them between the processes. At 23:45Z nothing else did, so PSS equalled RSS. USS was 17 MB below PSS in the early runs and 2–3 MB below it in the late ones.
- **The binary.** Its resident pages are private either way, and its resident size grew by 7 MB. That follows the kernel's page cache, not the app.

The app controls neither. As a result, the PR before review fixes measured 130.9 MB idle after routes at 22:59Z ([`summary-early.md`](summary-early.md), `v1-auto`). The PR at `ee342590` measured 191–192 MB at 23:47–23:52Z. Their private anonymous memory was the same: 39.5 against 39.7–39.9 MB. The review fixes do not change memory behaviour; they only change when pixels are released and add a reload path after an atlas reset.

The checkpoint runner's G3 moves the same way, for base and PR alike: 121.5–125.8 MB at 23:09–23:25Z, and 174.7–176.7 MB at 00:09–00:24Z. See [Checkpoint G3 re-capture](#checkpoint-g3-re-capture).

## Breakdown

Idle after routes, `auto` renderer (RADV), 23:45Z capture ([`breakdown-routes.md`](breakdown-routes.md)):

| Class                   | Before (MB PSS) | After (MB PSS) | What it is                                                                                                                                                                                        |
| ----------------------- | --------------- | -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Anonymous mappings      | 56.8            | 24.8           | malloc arenas of the 60 runtime threads, mmapped allocations, driver allocations                                                                                                                  |
| `[heap]`                | 28.2            | 14.9           | the main-thread malloc heap                                                                                                                                                                       |
| NVIDIA libraries        | 55.0            | 55.0           | `libnvidia-glcore`, `-gpucomp`, `-rtcore`, `-eglcore`, `-glvkspirv`: wgpu enumerates every Vulkan and GL adapter before gpui picks one, which loads the NVIDIA Vulkan ICD and EGL even under RADV |
| `crosshook-ui` binary   | 52.6            | 52.5           | 46 MB of `.text` plus `.rodata`; almost all of it ends up mapped                                                                                                                                  |
| `libLLVM`, `libgallium` | 21.5            | 21.5           | Mesa's GL driver, loaded by the GL adapter enumeration                                                                                                                                            |
| RADV                    | 10.8            | 10.8           | the driver in use                                                                                                                                                                                 |
| Other libraries, fonts  | 10.6            | 10.5           | system fonts are mmapped by `fontdb`; only touched pages count                                                                                                                                    |

`heaptrack` on a symbolized build ([method](#method)) showed 53 MB of live heap at idle after routes. Of that, 23.4 MB was the CPU-side pixels of the 59 cached covers (visible and prefetch), which gpui also holds in its atlas. The rest was a long tail: gpui element state and text layout, and about 1 MB each of glyph rasterization, SQLite page cache and the health report. The remaining 30 MB of anonymous memory on top of the live heap was free space in the glibc arenas that `free` never returned.

### Where the scroll growth went

Before: +162 MB of anonymous memory after scrolling over all 500 covers, of which `malloc_trim(0)` returned 73 MB.

- **About 96 MB** was the cover cache's CPU-side pixels, held up to its budget.
- **The rest** was glibc retention. glibc raises its mmap threshold every time an mmapped chunk is freed. After the first decodes, the decode buffers and textures (0.2–4 MB) were carved from the decode workers' arenas, and freed into fragments that stayed resident.

After the changes the scroll adds nothing on a GPU renderer: decoded pixels are freed once painted, and every buffer of 128 KiB or more is unmapped when freed.

**The atlas copy remains, outside PSS on a GPU.** The NVIDIA framebuffer still grows from 191 to 319 MB during the scroll and does not shrink. Evicted covers do free their atlas tiles (`cx.drop_image`), but a 1024×1024 atlas texture is freed only when none of its tiles is in use, and the scroll leaves partly used textures behind.

On lavapipe the atlas lives in system memory (`memfd: allocation fd`, from 67 to 215 MB), so it still shows up as +143 MB of PSS after a scroll there. That is the remaining gap between the lavapipe rows above.

### Renderers compared

Idle after routes, private anonymous memory and the driver's own mappings, from the final captures:

| Renderer | Private anonymous (MB) | Driver mappings (MB PSS)                                                                        |
| -------- | ---------------------- | ----------------------------------------------------------------------------------------------- |
| RADV     | 39.7–39.9              | RADV 10.8, plus 76.5 of unused NVIDIA and Mesa GL libraries                                     |
| NVIDIA   | 58.4                   | NVIDIA libraries 97.3, `/dev/nvidia*` mappings 61.7; anonymous memory is 19 MB higher than RADV |
| lavapipe | 68.8                   | `libLLVM` 47.7, atlas and swapchain `memfd` 69.0, Mesa shared `memfd` 33.2                      |

On NVIDIA the driver alone takes about 160 MB of the process (libraries plus `/dev/nvidia*`), so G3's 120 MB cannot be met with NVIDIA selected, whatever the app does.

## Checkpoint G3 re-capture

The runner is [`scripts/bench/hardware-checkpoint.sh`](../../../../../../scripts/bench/hardware-checkpoint.sh) with `--skip-classic` (native rows only), renderer `auto`, window placed by Hyprland, the seed-42 fixtures, binaries staged under `~/.cache` (btrfs). Its G3 is the start route without covers: the canonical fixture has no `cover` rows (YAN-2798). The cover change therefore does not show there. Neither does the malloc change: the PR and base differ by less than the run-to-run spread (4 MB).

| Build                       | Renderer | G3 (MB)             | G1 (ms)             | G2 (ms)             | Captured (UTC) |
| --------------------------- | -------- | ------------------- | ------------------- | ------------------- | -------------- |
| base `0f320c42`             | `auto`   | 121.5, 125.6, 125.8 | 341.6, 411.8, 330.0 | 323.8, 295.8, 307.1 | 23:11–23:21Z   |
| this PR before review fixes | `auto`   | 124.5, 124.1, 124.9 | 339.9, 330.3, 351.7 | 315.5, 304.5, 297.1 | 23:09–23:25Z   |
| base `0f320c42`             | NVIDIA   | 241.2               | 659.3               | 395.8               | 23:29Z         |
| this PR before review fixes | NVIDIA   | 237.8               | 681.0               | 398.3               | 23:33Z         |
| this PR, `ee342590`         | `auto`   | 174.7               | 346.4               | 317.7               | 00:09Z         |
| this PR, `ee342590`         | NVIDIA   | 287.8               | 682.6               | 395.8               | 00:13Z         |
| base `0f320c42`             | `auto`   | 176.7               | 485.5               | 351.9               | 00:21Z         |
| this PR, `ee342590`         | `auto`   | 174.8               | 326.6               | 285.5               | 00:24Z         |

The base and the PR measure the same in each window, since this G3 loads no covers. Both moved by about 50 MB between the two windows. Each `E1.md` records the checkout's HEAD as its `Commit`, not the staged binary: the build is in the directory name and in this table.

The [2026-12-02 dry run](../../../../perf/checkpoints/dry-runs/2026-12-02-E1/README.md)'s 246.6 MB matches the NVIDIA rows, not `auto`: the earlier E1 captures in this tree selected NVIDIA with `VK_LOADER_DRIVERS_SELECT='nvidia*'`. The checkpoint JSON does not record the adapter, so the row alone cannot show which GPU it measured.

G5, G7 and G8 did not change beyond run-to-run noise. The re-captured checkpoint files (native rows only, `--skip-classic`, so they report `incomplete`; the NVIDIA one `failed`) are in [`checkpoint/`](checkpoint/), named by build, renderer and capture time.

## Decision needed

`auto` on E1 meets the beta ratio (≤ 150 MB) or misses it depending on whether other desktop processes share the GPU driver libraries' pages, and on the page cache: 124–131 MB in the 22:59–23:25Z captures and 175–192 MB at 23:47–00:24Z, for identical app memory. NVIDIA cannot meet it, because the driver alone takes about 160 MB. Recommendation, not applied here (the gate thresholds are unchanged):

1. Keep G3's 120 MB PSS target, and judge it with the default renderer.
2. Have the checkpoint record the selected adapter, and the split of PSS into private anonymous and file-backed pages, and RSS/USS beside PSS, so a gate failure shows whether the app or its neighbours moved.
3. Track the file-backed part separately:
   - Do not load unused GPU drivers: wgpu's all-backend adapter enumeration loads the NVIDIA ICD and Mesa GL under RADV. That costs 29–76 MB of PSS, and 84 MB of RSS when nothing else shares those pages.
   - Shrink the binary's resident text.

## Method

- **Host:** E1 (`g7`), Omarchy/Hyprland 0.56.2, kernel `7.2.15-4-omarchy`, NVIDIA 615.78.08 (RTX 5070 Laptop), RX 9070 XT (RADV, Mesa 26.2.5).
  - The window was floating at 2688×1620 on HDMI-A-1 (3840×2160, 60 Hz, scale 1).
  - lavapipe is Mesa's `vulkan-swrast` 26.2.5, extracted into a private directory and selected with `VK_DRIVER_FILES`; it was not installed system-wide. `__EGL_VENDOR_LIBRARY_FILENAMES` pointed at a missing file so wgpu could not pick the GL adapter.
- **Builds:** release `crosshook-ui`.
  - base: `main` at `0f320c42` (sha256 `d05beccbfe510a56`).
  - final: this PR at `ee342590` (sha256 `740bd87e87adece1`).
  - The PR's later review commits re-render the Library once after covers release their pixels, and they also reload covers after gpui's frame-error atlas reset.
  - A recheck of the PR head `df86e129` against base (`runs/recheck-*`, 00:42Z) gave the same private anonymous memory as `ee342590`: 39.8 MB after routes and 38.8 MB after a scroll, against 88.5 and 225.0 MB for base.
  - Early runs (`early-*`) used `0f320c42` with `GLIBC_TUNABLES` variants, then the PR before review fixes (`v1`).
- **Fixtures:** seed-42, 500 profiles. The 500 `portrait` cache rows were copied as `cover` rows in the materialized `metadata.db`, so the Library loads the seeded JPEGs offline (YAN-2798).
- **Driver:** [`tools/memrun.py`](tools/memrun.py). It runs the production shell under the bench presentation shim (`CROSSHOOK_BENCH_NATIVE_IDLE=1`), in an isolated XDG tree.
  - **start:** 20 s settle.
  - **routes:** click Install & Run, Health, Host Tools, Proton Manager, Browse, Discover, Compatibility and Settings 3 s apart, then Library; 20 s settle.
  - **scroll:** 700 wheel notches down at 40 ms, then 700 up, through a uinput pointer; 20 s settle.
  - **trim:** `malloc_info` and `malloc_trim(0)` through `sudo -n gdb -p`.
  - Each phase records `/proc/<pid>/smaps` (classified by [`tools/smaps_breakdown.py`](tools/smaps_breakdown.py)) and the NVIDIA framebuffer from `nvidia-smi pmon`. [`tools/summarize.py`](tools/summarize.py) derives PSS, USS and private anonymous memory.
  - Every run held the exclusive bench lock and the screen claim.
- **Heap profile:** `heaptrack --record-only` on a `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`, thin-LTO build. For a live-heap snapshot the app was killed with SIGKILL after the routes phase (`--phases start,routes,kill`), and the snapshot was read with `heaptrack_print -l 1`.

```sh
# Per run (bench lock held exclusively, screen claimed):
flock -x ~/.cache/crosshook-orch/build.lock python3 docs/internal/bench/native/E1-hyprland/idle-memory/tools/memrun.py \
  --repo . --binary <crosshook-ui> --generator <bench_fixtures> --out <dir> --vk auto|nvidia|lvp \
  [--lvp-icd <lvp_icd.json> --env __EGL_VENDOR_LIBRARY_FILENAMES=/nonexistent.json] \
  --phases start,routes,scroll,trim
python3 docs/internal/bench/native/E1-hyprland/idle-memory/tools/summarize.py <dir>...
python3 docs/internal/bench/native/E1-hyprland/idle-memory/tools/smaps_breakdown.py <dir>/smaps-routes.txt
# Heap profile:
python3 .../memrun.py ... --wrap "heaptrack --record-only -o <file>" --phases start,routes,kill
heaptrack_print -f <file>.zst -p 0 -a 0 -T 0 -l 1 -n 60 -s 60 --merge-backtraces=false
# Checkpoint rows:
flock -x ~/.cache/crosshook-orch/build.lock scripts/bench/hardware-checkpoint.sh --env E1 --tag v0.7.0-alpha.1 \
  --out <dir> --raw <raw> --native-binary <crosshook-ui> --generator <bench_fixtures> --skip-classic --perf-sudo
```

Per-run samples: [`runs/`](runs/). Raw `smaps`, heaptrack traces and screenshots are not committed; they are large or show the desktop.

## Limitations

- One host, one compositor, a 60 Hz output. The window position and size are fixed by the driver; the checkpoint runner lets Hyprland place it.
- The file-backed share of PSS varied by about 50 MB between captures of the same binary. Compare runs captured together (the before/after pairs above are interleaved), and use private anonymous memory to compare builds.
- Scroll frame timing comes from the presentation shim, not from a G4 collector (YAN-2797).
- gpui empties its atlas after a lost GPU device and after six consecutive frame errors. Released covers cannot be uploaded again, so `CoverArt` drops and reloads them on the next `want` after gpui logs either event.
  - The detection is matched on gpui-pre 0.3.14's log lines.
  - The reload is unit-tested; neither event was produced on hardware.
- A cached Library tile view holds a clone of its cover until the screen renders again. `paint_cover` notifies the cache's observers when it frees pixels, so that happens on the next frame.
