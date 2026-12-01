# C-iced on E1

Runner output from the iced decision spike (M0-04, [YAN-773](https://linear.app/itcn/issue/YAN-773)), copied from `<output>/C-iced/E1/<Gx>.csv`. The code that produced them is on the `spike/iced` branch only. The method, the comparison with Tauri B and the harness changes these runs needed are in [`../../../spikes/iced.md`](../../../spikes/iced.md).

| File      | Metric                                                                                                                                              | Run finished (`meta.json` `captured_at`)                                           | Spike commit |
| --------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------ |
| `G2.csv`  | Warm start, 10 iterations, `--collect presentation`                                                                                                 | 2026-11-25 (`meta.json` overwritten by a later run; commit from `provenance.json`) | `f8df9ccb`   |
| `G3.csv`  | Idle PSS/USS/GPU, 600 s                                                                                                                             | 2026-11-25 01:18 UTC                                                               | `ddc84705`   |
| `G4.csv`  | `library`, `console`, `settings`, 2 iterations                                                                                                      | 2026-11-25 01:09 UTC                                                               | `689e4935`   |
| `G5.csv`  | 5 scenarios × 20 trials × 2 iterations, `CROSSHOOK_BENCH_CLOCK_FLOOR_NS=1000`                                                                       | 2026-11-25 01:16 UTC                                                               | `ddc84705`   |
| `G8.csv`  | `replay_scroll`, 2 iterations                                                                                                                       | 2026-11-25 01:17 UTC                                                               | `ddc84705`   |
| `G9.csv`  | Resize, 2 iterations                                                                                                                                | 2026-11-25 01:04 UTC                                                               | `4997480a`   |
| `G1.csv`  | Cold start: 5 runs of `--iterations 1 --cold-cache-ack`, page cache dropped before each, merged (see below)                                         | 2026-12-01 17:41:42–17:42:11 UTC                                                   | `3cd03955`   |
| `G10.csv` | `--branch spike-iced`, SDK-built `--binary`, `--bundle` of the recreated spike Flatpak, `--runtime-delta-mb 0`; total excludes the GNOME 50 runtime | 2026-12-01 17:42:59 UTC                                                            | `2824737a`   |

G2–G9: E1, 180.06 Hz, native release binary, fixtures seed 42, clean tree, status `captured`. The raw run directories (shim logs, `provenance.json`, `SHA256SUMS`) are not committed. They stay in the local output directory, like every other capture's raw directory.

G2 ran on `f8df9ccb`, before the shim and geometry fixes. Those changes touch only input drivers and the console height, not startup.

## G1 and G10 (YAN-2444)

Captured 2026-12-01 for [YAN-2444](https://linear.app/itcn/issue/YAN-2444) / [#657](https://github.com/yandy-r/crosshook/issues/657), a week after the rows above. Both runs ended `captured` with a clean tree (`dirty: false`).

**Not the same conditions as G2–G9.** E1 now runs Omarchy on Hyprland 0.56.2, not the KDE/KWin 6.8 session of the November captures. NVIDIA driver 615.78.08 (was 620.70.06), kernel `7.2.15-4-omarchy` (was 7.3.4), governor `powersave`. The window was placed on DP-3 (3840×2160 @ 180.06 Hz, scanned out by the AMD RX 9070 XT), and the runner's refresh check passed at 180.06 Hz. A separate launch of the same binary right after the captures, with `SPIKE_LOG_RENDERER=1`, logged `backend=Vulkan adapter=AMD Radeon RX 9070 XT (RADV GFX1201)`; the November captures rendered on the NVIDIA RTX 5070 Laptop. The runner does not record the adapter, so that is the default adapter at the time, not a per-run record. Compare these G1 figures only with captures on the same desktop and GPU, not with the KWin rows above or Tauri B's E1 G1.

**G1.** Native host release build of `3cd03955` (`cargo build --release --locked -p crosshook-ui-spike-iced`, binary sha256 `295d682e…`), fixtures seed 42 (500 profiles). Five separate runs, each preceded by `sync && echo 3 | sudo -n tee /proc/sys/vm/drop_caches` (operator: agent session on E1, every drop exited 0, 17:41:41–17:42:11 UTC). Each run:

```sh
env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME \
  scripts/bench/run.sh --variant C-iced --env E1 --refresh-hz 180.06 --output <out-g1-N> \
  --metric G1 --collect presentation --cold-cache-ack --iterations 1 --binary <binary> --fixtures <fixtures>
```

`G1.csv` lists the five iteration rows (renumbered 1–5 in run order) and a summary row recomputed with the runner's own `bench_capture.stats`, as for [C-gpui](../../C-gpui/E1/README.md). The 1-minute load average was 0.81 before the first run and 2.4–3.2 before the others (recorded before each drop). A check just before the series found no `cargo`, `rustc` or `flatpak-builder` process; a few minutes earlier the busiest processes were desktop apps (browser, editor), none above 10 % of a core. READY p50/p95 754.5/822.5 ms, first present 723.3/782.4 ms, first content 756.7/831.3 ms.

**G10.** The SDK build of `3cd03955` (built inside `org.gnome.Sdk//50`, `GLIBC_2.39`) and the bundle of the recreated spike Flatpak (see [`iced.md`](../../../spikes/iced.md#flatpak-build)), installed as branch `spike-iced` in a throwaway Flatpak user installation (`FLATPAK_USER_DIR`), so `flatpak info --show-size` read that installation:

```sh
FLATPAK_USER_DIR=<throwaway installation> env -u XDG_CONFIG_HOME -u XDG_DATA_HOME -u XDG_CACHE_HOME -u XDG_STATE_HOME \
  scripts/bench/run.sh --variant C-iced --env E1 --refresh-hz 180.06 --output <out-g10> \
  --metric G10 --branch spike-iced --binary <SDK binary> --bundle <bundle> --runtime-delta-mb 0
```

Stripped binary 23.9 MB, bundle 6.3 MB, installed 24.0 MB. `--runtime-delta-mb 0`: the GNOME 50 runtime is shared with Classic, so the installed total excludes it and is not a first-install figure (same method as C-gpui). The runner at `3cd03955` failed with `INSTRUMENT_FAILED: strip`, so the two G10 runner fixes from `spike/gpui` (`strip -o`, `flatpak info APP//BRANCH`) were cherry-picked to `spike/iced` (`b25366db`, `2824737a`; `python3 -m unittest test_bench`: 41 tests OK). They change only the runner, not the app.
