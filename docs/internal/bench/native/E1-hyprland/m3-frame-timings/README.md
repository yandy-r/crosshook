# Native UI frame timings on E1 for the four M3 long-running flows

[YAN-3039](https://linear.app/itcn/issue/YAN-3039) ([#1235](https://github.com/yandy-r/crosshook/issues/1235)), captured 2026-12-05 on a real display. [YAN-905](https://linear.app/itcn/issue/YAN-905) (#1021) added headless frame-budget gates for four flows. Those gates fail a test when one view-model update takes more than 16 ms. This record measures the same flows on real hardware: per-frame CPU work, presented frames and update stalls, against the 16 ms budget.

E1 now runs Omarchy/Hyprland, so these numbers are not comparable with the Fedora/KWin baselines in [`environments.md`](../../../environments.md).

## Results

| Flow                    | Runs | Frames |  Frame p95 |  Frame p99 | Slowest frame | Frames over 16 ms | Updates over 16 ms | Verdict                    |
| ----------------------- | ---: | -----: | ---------: | ---------: | ------------: | ----------------: | -----------------: | -------------------------- |
| Install log replay      |    5 |    781 | 8.0–8.4 ms |    9–22 ms |       26.3 ms |     7 (in 3 runs) |                  0 | **Over budget** (YAN-3237) |
| Proton install progress |    2 |  3,319 | 3.2–3.3 ms | 3.7–3.8 ms |        9.4 ms |                 0 |                  0 | Within budget              |
| Prefix storage scan     |    3 |     60 | 3.7–4.0 ms | 8.4–9.2 ms |       10.6 ms |                 0 |                  0 | Within budget              |
| Readiness job           |    2 |    229 | 4.4–4.7 ms | 5.0–5.9 ms |        6.9 ms |                 0 |                  0 | Within budget              |

A frame is gpui's whole per-frame CPU work: `Window::draw` (layout, prepaint, paint) plus the `WaylandWindow::draw` that follows it (wgpu encode, submit, surface commit). Per-run figures are in [`runs/summary.csv`](runs/summary.csv).

### The over-budget frames: opening the install review

Six of the seven slow frames came at one moment: when an install finished and the Profile review opened with its 34 discovered executables. Runs r1, r4 and r5 drew one to three frames of 17.3–26.3 ms there, and r2 and r3 peaked at 13.0 and 10.7 ms. The seventh, 18.6 ms in r4, came 17 s later, while the review was open.

| Run | Installer                                         | Log lines | Slowest frame | Its scene build |
| --- | ------------------------------------------------- | --------: | ------------: | --------------: |
| r1  | Proton's `systeminfo.exe`                         |         6 |       17.3 ms |         13.1 ms |
| r2  | `noisy-setup.exe` v1 (stdout, which Proton drops) |         6 |       13.0 ms |          9.9 ms |
| r3  | `noisy-setup.exe`                                 |    25,007 |       10.7 ms |          7.4 ms |
| r4  | `noisy-setup.exe`                                 |    25,007 |       18.6 ms |         15.3 ms |
| r5  | `noisy-setup.exe`                                 |    25,007 |       26.3 ms |         23.0 ms |

The time is spent in the scene build, not in updates: the G6 stall log, which times every view-model update in these release builds, recorded nothing over 16 ms in any run. That is why the YAN-905 gates, which time updates only, pass. The streamed log itself stays within budget. During the 25,007-line streams (r3–r5, before the review opened) no frame went over 8.8 ms. Filed as [YAN-3237](https://linear.app/itcn/issue/YAN-3237) ([#1237](https://github.com/yandy-r/crosshook/issues/1237)).

### Presented frames

The presentation shim's intervals do not measure frame cost here. gpui presents only when something changes, so an interval mostly reflects how often the flow sends events. Proton install progress presents at the refresh rate (p50 5.56 ms at 180 Hz). The install log batches at about 30 Hz (p50 33 ms). Readiness and the storage scan sit idle between clicks. The intervals over 16 ms in [`frames.csv`](runs/install-r5/frames.csv) were gaps in demand: no frame in the Proton runs took more than 9.4 ms of CPU.

Commit-to-present latency reached 26 ms in the Proton runs while the system was busy extracting archives. That time is on the compositor's side; the app had already committed the frame.

## Method

- **Host:** E1 = g7, Omarchy on Hyprland 0.56.2, kernel 7.2.15-4-omarchy, i9-14900HX with the `powersave` governor. The window was 2688×1620, floating, on DP-3 at 3840×2160, 180.06 Hz, scale 1. The renderer was `auto`, which picked the RX 9070 XT (RADV, Mesa 26.2.5); the status bar showed `adapter="AMD Radeon RX 9070 XT (RADV GFX1201)" backend=Vulkan`.
- **Build:** `main` at `b7106493`, `cargo build --release -p crosshook-ui` with `CARGO_PROFILE_RELEASE_STRIP=false`, so the uprobes can find gpui's symbols. Optimization, LTO and codegen units are the release profile's; only the symbol table is kept. rustc 1.95.0.
- **Bench mode:** `CROSSHOOK_BENCH=1` with `CROSSHOOK_BENCH_NATIVE_IDLE=1`, so the app opens the production shell, not the stand-in bench view. Every launch also had:
  - the presentation shim (`scripts/bench/presentation`, built by `bench_shim.py`), logging every commit and presented frame;
  - the G6 stall log (`CROSSHOOK_BENCH_STALL_LOG`), with every view-model update over 16 ms;
  - MangoHud 0.8.4 (`log_interval=0`, transparent HUD), which logs every present. Its CSV is kept as `mangohud.csv`.
- **Per-frame CPU time:** [`tools/probes.sh`](tools/probes.sh) adds four uprobes: entry and return of `gpui::window::Window::draw` and of `<WaylandWindow as PlatformWindow>::draw`. `perf record -k mono` traced them for each flow, and [`tools/draws.py`](tools/draws.py) pairs them into `draws.csv`. Each probe hit costs a few microseconds.
- **Isolation:** every flow ran in its own isolated root (`HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` and `XDG_STATE_HOME`). The Proton root had an empty fake Steam directory, so downloads never touched the real one. The readiness and install roots linked the real Steam install read-only. Install prefixes were created under the isolated data directory.
- **Input:** a private `ydotoold` socket for clicks, cursor moves through Hyprland's `hl.dsp.cursor.move` dispatch, `grim` screenshots of the window. See [`tools/`](tools/).
- **Locks:** each capture held the shared exclusive bench lock and the screen lock, with no build running.

### Flows

| Flow                    | What ran                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Window measured                                                 |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------- |
| Install log replay      | Install & Run → Install with Proton Experimental (`experimental-11.0-20261203b`) on a fresh prefix, then the Profile review. The installer was [`noisy-setup.exe`](tools/noisy-setup.c), built with `x86_64-w64-mingw32-gcc`. It writes 25,000 Wine-style `fixme:` lines through ntdll's `__wine_dbg_output`, the same path Wine's own debug lines take to the stderr CrossHook streams: 50 batches of 200, a 5,000-line burst, then 100 batches of 100, which mirrors the YAN-905 gate. r1 used Proton's `systeminfo.exe`; r2 used a first build that wrote to stdout, which Proton does not pass on. | From the Install click until about 30 s after the review opened |
| Proton install progress | Proton Manager → GE-Proton: r1 installed 11-16 and then 11-15, r2 installed 11-14 (571 MiB each), into the fake Steam root                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | From the first Install click until the install showed Completed |
| Prefix storage scan     | Settings → Storage Health with 2,001 prefixes from [`tools/make-storage-fixture.py`](tools/make-storage-fixture.py): three scans, then four presses of the size-order toggle                                                                                                                                                                                                                                                                                                                                                                                                                           | From the first scan click until the last toggle                 |
| Readiness job           | Settings → Run setup wizard (cached snapshot, then the live job), then the Review step with Run Checks pressed 10 times, 3 s apart                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | From opening the wizard until the last check returned           |

Two earlier runs (one storage, one readiness) used a stripped binary without uprobes and are not included. They also had no update over 16 ms.

## Files

Each `runs/<flow>-rN/` holds:

- `draws.csv`: one row per frame, with `scene_ms`, `submit_ms`, `frame_ms` and `in_flow`.
- `frames.csv`: presented toplevel frames from the shim, with the interval, refresh gap, commit-to-present time and commit lag.
- `stalls.log` and `stalls.csv`: the G6 stall log, header only in every run.
- `mangohud.csv`, `marks.txt` (the flow window, in `CLOCK_MONOTONIC` ns), `summary.json` and `draws-summary.json`.

[`tools/`](tools/) has the scripts that produced them. [`launch.sh`](tools/launch.sh) starts the app in a flow's root. [`perfrec.sh`](tools/perfrec.sh) records the probes. [`reduce.py`](tools/reduce.py) and [`draws.py`](tools/draws.py) write the CSVs.

## Not covered

- **Steam Deck:** the same flows on the Deck stay with [YAN-2493](https://linear.app/itcn/issue/YAN-2493).
- **Fedora/KWin baseline:** E1 no longer runs it, so these numbers have no KWin counterpart.
- **NVIDIA:** the RTX 5070 Laptop GPU was not measured. `auto` picked the RX 9070 XT, which drives the display.
- **Harness support:** the bench runner has no collector for per-frame CPU time. G6 times updates, and the presentation metrics time presents. This record used manual uprobes. A per-draw collector is a follow-up.
