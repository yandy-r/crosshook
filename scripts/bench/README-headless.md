# Native headless performance gate

The [benchmark contract](../../docs/internal/bench/README.md) defines the fixtures and hardware metrics.
This runner exercises the native release binary under headless Cage with the pixman compositor and Mesa lavapipe.
It uses the canonical seed-42 fixtures, a private session bus and temporary XDG stores.

```sh
export CARGO_BUILD_JOBS=5
cargo build --locked --release --manifest-path src/crosshook-native/Cargo.toml -p crosshook-ui
cargo build --locked --release --manifest-path src/crosshook-native/Cargo.toml -p crosshook-core --example bench_fixtures
scripts/bench/run-headless.sh --out results/native-headless
```

`--display host` attaches to the current Wayland session instead of starting Cage, and the app picks
its renderer (`--renderer auto`, the default there). The real-hardware checkpoint
([`docs/internal/perf/hardware-checkpoint.md`](../../docs/internal/perf/hardware-checkpoint.md)) runs it
that way; the idle sample then also records GPU `gpu_busy_percent`, runtime-PM status and battery
discharge as `idle_host`. The software budgets below still apply as written in `results.json`; the
checkpoint judges the hardware targets.

Install Cage, Mesa Vulkan drivers, Hyperfine, sysstat, the matching kernel's perf tools, and the
[presentation shim prerequisites](../../docs/internal/bench/README.md#presentation-collector).
Ubuntu 26.04 is the GitHub runner class. CI uses `--perf-sudo` to scope privilege to the
read-only tracepoint count. A local run with `--skip-wakeups` records partial evidence.

- G1/G2 use ten fresh processes per series. G1 materializes each fixture before measurement and uses
  a separate app cache per run. G2 runs first, with an untimed launch to initialize the shared
  compositor and session services before reusing its fixture root. Shared OS page caches are left
  in place. The JSON uses compositor READY for the startup gate and retains Hyperfine's wall times
  for diagnosis.
- G3/G7 observe the production shell after settling. `smaps_rollup` covers the app process tree.
  `pidstat` records CPU usage and `perf stat` samples wakeups for each app process's main thread over 60 seconds.
  Sustained idle wakeups and periodic idle presentations fail the gate even within the CPU budget.
- G5 drives fixture search, favorite and optimization switches, cursor movement, and route switches
  over a pipe. The runner matches each command to its tagged Wayland presentation. Hardware input
  and the Linux device stack are part of the real-display measurements.
- G8 replays the canonical 50,000 lines into the native virtual log view and scrolls during replay.
  The runner waits for the compositor frame tagged after the console consumes the last lines
  before closing the frame window and sampling process-tree PSS.
  The software-rendered CI limit is 50 ms at p95. The calibration run measured 43.0 and 44.5 ms
  at p95, so the cap leaves about 12% headroom above the higher observation. The hardware G8
  goal remains one display interval at p95.
- The console throughput step replays the same 50,000 lines at 5,000 lines/s (10 s) into the
  production console through a launch session's `SessionFeed`, not the stand-in log view
  ([details](../../docs/internal/bench/README.md#native-console-throughput-headless-gate)). It
  reports `console_frame_ms` (p95, 50 ms software cap) from the replay's first line to the frame
  that drew its last, and what the session's ring kept: `console_retained_mb` (at most 15 MB) and
  `console_retained_lines` (at most 10,000; more fails the capture, and so does any of the 50,000
  lines the console never took).
- The runner checks absolute budgets and compares medians against the runner-class JSON when provided.
  A zero reference uses the absolute budget because a relative percentage is undefined.
  Latencies (`*_ms`) are held to their budget at p95, which for ten samples is the slowest one.
  `cold_ready_ms` is the exception and is held to its 1000 ms budget at the median: hosted runners
  sometimes land in a slow mode with cold medians of 910-990 ms, where one slow sample crossed the
  budget on unchanged code ([YAN-3583](https://linear.app/itcn/issue/YAN-3583)). Its p95 is still
  recorded, its median must stay within 10% of the baseline, and a median over 1500 ms also fails
  (the tail guard). The JSON records the runner's kernel and CPU model to tell runner classes apart.
  A failed attempt is retried once, and the job log prints each failing metric with its median, p95,
  budget and baseline limit. `--verify-regressions` exercises a 50 ms startup delay and a
  100 ms idle redraw. JSON results, the compositor log, markers and raw frame timestamps remain in
  the output directory.

The committed runner-class baseline takes the larger measured median per metric across the two
complete [Ubuntu 26.04 calibration attempts](https://github.com/yandy-r/crosshook/actions/runs/46685902489).
Startup medians also include the attempts from the
[second](https://github.com/yandy-r/crosshook/actions/runs/46692664857) and
[third](https://github.com/yandy-r/crosshook/actions/runs/46697466334) hosted runs
to account for observed runner variance.
CI requires that baseline and checks for median regressions over 10%. Results from a different
runner class are smoke evidence. Use the hardware recipes for the Classic comparison and release
checkpoints.
