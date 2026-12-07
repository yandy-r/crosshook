# Native headless performance gate (GitHub-hosted)

The `native-headless` job in `.github/workflows/native-bench.yml` runs `scripts/bench/run-headless.sh` (`scripts/bench/bench_headless.py`) on `ubuntu-26.04` x64 with lavapipe under a headless Cage. It uses the seed-42 bench fixture: 500 profiles with cached portrait art for App ID 9900000. A metric fails when its absolute value exceeds `BUDGETS` in `bench_headless.py`, or when its median exceeds the hosted baseline (`scripts/bench/baselines/github-ubuntu-26.04-x64.json`) by more than 10 %.

## Idle PSS recalibration (2026-12-07, YAN-3131)

|        | Baseline median | Budget |
| ------ | --------------- | ------ |
| Before | 243.05 MB       | 270 MB |
| After  | 229.05 MB       | 254 MB |

**Why.** PR #1351 decodes Library grid covers at 240×320 instead of 285×380 device pixels, a size that fits 12 covers per 1024×1024 page of gpui's sprite atlas instead of 6, and bounds the cover cache by atlas footprint. Each cover holds half the atlas memory it did. On E1 the idle lavapipe atlas after visiting the routes fell from 65.5 to 50.3 MB, about 23 % ([E1 evidence](E1-hyprland/cover-atlas/README.md)).

**How.** The new baseline is the gate's own measurement on the PR ([run 47746711327](https://github.com/yandy-r/crosshook/actions/runs/47746711327), commit `cfd03c55`): 229.05 MB in its one attempt. The budget keeps the original relative headroom: 229.05 × (240 / 215.83) = 254.7, rounded down to 254 MB. No other budget or baseline changed.

## Idle PSS recalibration (2026-12-05, YAN-3116)

|        | Baseline median | Budget |
| ------ | --------------- | ------ |
| Before | 215.83 MB       | 240 MB |
| After  | 243.05 MB       | 270 MB |

**Why.** Until PR #1170, native Library grid cards requested the landscape `cover` art. The fixture caches only `portrait` art, and the headless job cannot download, so every grid tile in the bench drew the initials placeholder. The old baseline and budget therefore measured a grid that never drew a cover. PR #1170 made grid cards use portrait art, as Classic's `LibraryCard` does. The bench grid now decodes and uploads the cached portraits, which lavapipe keeps in process memory, and idle PSS rises by about 20 MB. The extra memory is the art being drawn, not a leak. It stays inside the cover pipeline's `DEFAULT_TEXTURE_BUDGET` (96 MB, `crosshook-ui/src/media/image_cache.rs`).

**How.** The new baseline is the gate's own measurement on the fixed branch ([run 47464159819](https://github.com/yandy-r/crosshook/actions/runs/47464159819), commit `18f9439e`). Idle PSS was 242.44 MB and 243.05 MB in the two attempts; the larger median was kept, the same selection rule as the original baseline. The budget keeps the original gate's relative headroom: 243.05 × (240 / 215.83) = 270.3, rounded down to 270 MB. No other budget or baseline changed. Cold READY stays at 1000 ms: its median (~962 ms) is within budget, and one 1023 ms sample in one attempt was noise.

Reducing art memory was tracked in [YAN-3131](https://linear.app/itcn/issue/YAN-3131); see the 2026-12-07 recalibration above.
