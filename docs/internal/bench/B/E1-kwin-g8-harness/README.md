# Classic G8 memory growth: pre- and post-YAN-2442 harness on KWin E1

[YAN-2667](https://linear.app/itcn/issue/YAN-2667) ([#839](https://github.com/yandy-r/crosshook/issues/839)), captured 2026-12-02 on a bare KWin DRM session on tty8. It answers whether the YAN-2442 harness change explains the 113.9 MB G8 growth in [`../E1-kwin/`](../E1-kwin/README.md) against 55.2 MB in M0-06 ([`../E1/`](../E1/README.md)).

## Result

**The harness does not explain the gap.** With the same binary, fixtures, compositor, display mode and iteration count, the pre-PR harness (`4409bb6a`) measured as much growth as the post-PR harness (`bc78b9c5`). Both are about twice M0-06's 55.2 MB.

| Run     | Harness    | Iteration | Baseline PSS | Tail PSS | Growth | Peak PSS | Baseline / tail USS |
| ------- | ---------- | --------- | ------------ | -------- | ------ | -------- | ------------------- |
| round 1 | `4409bb6a` | 1         | 520.5        | 657.3    | 136.8  | 901.7    | 390.0 / 527.3       |
| round 1 | `4409bb6a` | 2         | 528.2        | 655.3    | 127.1  | 898.1    | 397.6 / 525.2       |
| round 1 | `bc78b9c5` | 1         | 532.7        | 641.6    | 108.9  | 893.2    | 402.2 / 511.9       |
| round 1 | `bc78b9c5` | 2         | 518.6        | 636.2    | 117.6  | 893.4    | 387.9 / 506.0       |
| round 2 | `4409bb6a` | 1         | 520.7        | 647.2    | 126.5  | 894.9    | 390.2 / 517.4       |
| round 2 | `4409bb6a` | 2         | 518.3        | 648.4    | 130.2  | 904.9    | 387.7 / 518.6       |
| round 2 | `bc78b9c5` | 1         | 538.1        | 733.0    | 194.9  | 917.6    | 407.4 / 602.9       |
| round 2 | `bc78b9c5` | 2         | 546.9        | 655.7    | 108.8  | 901.2    | 416.4 / 525.7       |

All values in MB, medians of the runner's baseline and tail phases per iteration ([`iterations.csv`](iterations.csv)). Pre-PR growth: 126.5–136.8 MB (median 128.7). Post-PR growth: 108.8–194.9 MB (median 113.2; the 194.9 MB iteration is the only outlier). The runner's per-run rows ([`G8-*.csv`](.)) report 131.9 and 128.3 MB (pre) and 113.2 and 151.8 MB (post).

Both harness versions sampled the same six processes in every iteration: `crosshook-native`, two `bwrap`, `glycin-svg`, `WebKitNetworkProcess` and `WebKitWebProcess` ([`provenance/`](provenance/)). Frame pacing was the same too (p50 170 ms, p95 264–266 ms in every run).

So the growth belongs to the app and host, not the harness change. It still fails the M0 G8 gate (≤ 15 MB), as every E1 capture has (see [`../summary.md`](../summary.md)); it stays tracked in [YAN-2536](https://linear.app/itcn/issue/YAN-2536).

## What still differs from M0-06

| Item           | M0-06 (`../E1/`)                        | This run                                                                            |
| -------------- | --------------------------------------- | ----------------------------------------------------------------------------------- |
| Host session   | Fedora 45, full KDE Plasma (KWin 6.8.3) | Omarchy, bare `kwin_wayland --drm` 6.8.1 on tty8, no Plasma shell                   |
| Kernel, driver | 7.3.6-300.fc45, NVIDIA 620.73.04        | 7.2.15-4-omarchy, NVIDIA 615.78.08                                                  |
| WebKitGTK      | 2.54.3                                  | 2.54.1                                                                              |
| Output         | DP-1 3840×2160 at 180.06 Hz, scale 1.05 | DP-3 3840×2160 at 180.06 Hz, scale 1.7                                              |
| Classic binary | app `ff035d9d`                          | `main` `a0cf25d1` (sha256 `dd97d1b510b4eda4`; Classic code identical to `72067217`) |

Any of these can change WebKit's memory during the replay, the 1.7 scale most visibly (larger backing surfaces per console line). They cannot be isolated on this host: the M0-06 desktop no longer exists.

## Method

- One Classic release binary for every run. Each harness came from its own detached worktree at the named commit, with its own `bench_fixtures` build and seed-42 fixtures (500 profiles, 50,000-line log).
- Order: pre, post, pre, post, each `--metric G8 --collect presentation --iterations 2 --refresh-hz 180.06`, inside one KWin session ([`session.sh`](session.sh)), started by [`run-kwin.sh`](run-kwin.sh) under the exclusive bench lock: `chvt 8`, then `systemd-run --uid=yandy -p PAMName=login -p TTYPath=/dev/tty8 … kwin_wayland --drm --no-lockscreen --exit-with-session=session.sh`, then `chvt 1`. All runs exited 0 with status `captured`.
- Raw memory samples per run: [`memory/`](memory/). Home paths in provenance are replaced by `~`.
