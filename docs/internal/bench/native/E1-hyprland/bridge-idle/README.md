# Native UI async-bridge idle wakeups on E1

[YAN-2679](https://linear.app/itcn/issue/YAN-2679) ([#840](https://github.com/yandy-r/crosshook/issues/840)), captured 2026-12-02. It replaces the `/proc` estimate in YAN-814 with `perf stat` and `pidstat`.

## Result

**The bridge's subscriptions add no idle wakeups.** The idle production shell with the app-event bus subscriptions (`base`) and a control build that never subscribes (`nobridge`) are the same within noise:

| Run         | `perf stat` context switches (60 s) | `cpu-clock` (ms) | `pidstat` %CPU | PSS / USS / RSS (MB)  |
| ----------- | ----------------------------------- | ---------------- | -------------- | --------------------- |
| r1 base     | 6,703                               | 127.1            | 0.25           | 241.3 / 233.5 / 380.0 |
| r1 nobridge | 6,578                               | 129.0            | 0.25           | 239.9 / 232.0 / 378.8 |
| r2 base     | 6,581                               | 105.5            | 0.20           | 240.5 / 232.6 / 379.2 |
| r2 nobridge | 6,695                               | 133.2            | 0.27           | 239.9 / 232.0 / 379.0 |

`pidstat -w -t` attributes almost all of those switches to one thread: about **100 voluntary switches per second** while everything else is idle (the tokio `blocking-*` threads wake twice a second each, the main thread less than once). That thread blocks in `pthread_cond_timedwait` inside `libnvidia-eglcore.so.615.78.08`, a 10 ms timed wait in the NVIDIA driver ([`probe-nvidia.txt`](probe-nvidia.txt)). The same binary on the RX 9070 XT (RADV, `VK_LOADER_DRIVERS_SELECT='radeon*'`) has no such thread: its busiest threads are the three `blocking-*` threads at 2/s ([`probe-radv.txt`](probe-radv.txt)).

So the async bridge meets YAN-814's criterion. Counted process-wide, the NVIDIA thread alone would exceed G7's 2 wakeups/s. The runner's G7 counts the UI main thread (0.80/s in the [E1 checkpoint dry run](../../../../perf/checkpoints/dry-runs/2026-12-02-E1/README.md)), so the gate passes. The thread is a driver property, not CrossHook code.

## Method

- **Host:** E1, NVIDIA 615.78.08, Omarchy/Hyprland 0.56.2, window on HDMI-A-1 (60 Hz). Renderer `auto` with only the NVIDIA ICD visible.
- **Builds:** `main` at `a0cf25d1`, release; the control applies only [`control.diff`](control.diff) (`app_events` returns a finished task, so no view subscribes to the bus). Never committed. sha256 prefixes: base `712ca65eb49f8c10`, nobridge `ea58e31a7c9ac160`.
- **Run:** [`../tools/ab_driver.py`](../tools/ab_driver.py) with the seed-42 fixtures (500 profiles, so the Library loads through the bridge), the production shell (`CROSSHOOK_BENCH_NATIVE_IDLE=1`), a 20 s settle, then for 60 s in parallel: `perf stat -x, -e context-switches,cpu-clock,task-clock -p <pids> -- sleep 60` and `pidstat -u -w -t -p <pids> 60 1`. `kernel.perf_event_paranoid` was lowered to -1 for the run and restored to 2. The `sched:sched_wakeup` tracepoint column failed in this run (tracefs not readable); the context-switch counters above do not depend on it.

```sh
VK_LOADER_DRIVERS_SELECT='nvidia*' dbus-run-session -- python3 docs/internal/bench/native/E1-hyprland/tools/ab_driver.py \
  --repo . --out <out> --generator <bench_fixtures> \
  --variant base=<crosshook-ui-base> --variant nobridge=<crosshook-ui-nobridge> --fixture seed42 --idle --rounds 2
```

Raw output per run: `idle/perf-stat.txt`, `idle/pidstat.txt`; [`results.json`](results.json) and [`summary.jsonl`](summary.jsonl). The thread probe launched the base build idle for 25 s, diffed `/proc/<pid>/task/*/status` voluntary switches over 10 s, and ran `perf record -g -t <busiest tid> -- sleep 5`.
