# Headless embedded-font registration cost

YAN-2627 follow-up to
[F011 in the YAN-883 review](https://linear.app/itcn/document/yan-883-pr-689-review-26b6a98449fa),
measured on 2026-12-01. This is a targeted measurement of
`crosshook_widgets::theme::fonts::register`, not an end-to-end native UI startup result.

## Result

Registering the six committed faces (915,112 bytes, 893.66 KiB) on a fresh real Linux text system
had a median incremental cost of **0.032440 ms (32.440 µs)** and **848 KiB RSS** over 10 fresh
release-mode processes. The ranges were **0.023546–0.043586 ms** and **840–948 KiB**. `/proc`'s
`VmRSS` and `smaps_rollup` RSS deltas were identical in every sample.

| Run | Registration (ms) | `VmRSS` delta (KiB) | `smaps_rollup` RSS delta (KiB) |
| --- | ----------------- | ------------------- | ------------------------------ |
| 1   | 0.028027          | 844                 | 844                            |
| 2   | 0.023546          | 848                 | 848                            |
| 3   | 0.041347          | 888                 | 888                            |
| 4   | 0.026898          | 916                 | 916                            |
| 5   | 0.032090          | 844                 | 844                            |
| 6   | 0.040203          | 840                 | 840                            |
| 7   | 0.027800          | 948                 | 948                            |
| 8   | 0.032789          | 848                 | 848                            |
| 9   | 0.037992          | 924                 | 924                            |
| 10  | 0.043586          | 848                 | 848                            |

The separate gpui/Criterion repeated-registration bench reported **3.4337 µs median** (95% interval
3.4219–3.4463 µs), **60 allocations** and **1.984 KiB allocated** per iteration (medians). It used
100 samples and about 1.5 million iterations after warm-up. The text system is thread-local and
persists across Criterion iterations, so these are repeated-registration numbers, not the first
registration cost above.

## Environment

| Item        | Value                                                                                 |
| ----------- | ------------------------------------------------------------------------------------- |
| Host        | `g7srv`, headless shared server; no `DISPLAY`, `WAYLAND_DISPLAY` or graphical session |
| OS / kernel | Ubuntu 26.04.1 LTS, Linux 7.0.0-44-generic, x86_64                                    |
| CPU         | Intel Core i9-14900HX, 32 logical CPUs; `intel_pstate`, `powersave` governor          |
| Toolchain   | Rust/Cargo 1.95.0; release profile; `CARGO_BUILD_JOBS=16`                             |
| Toolkit     | `gpui-pre` 0.3.14, headless Linux platform with the real Cosmic text system           |
| Source      | Base `d089ced61504c9b3e8c737e46733e187320cc3a1` plus the YAN-2627 change              |

The measured release probe binary's SHA-256 was
`d5cf2788c1ee92b12eb4cf53fba3b6e9c4779e3c558aa1b29760f66c946cb7a6`.

## Harness and commands

`benches/fonts_register.rs` uses `#[gpui::bench]`, `BenchAppContext` and
`gpui_platform::bench_text_system()`. This is important: an ordinary `TestAppContext` defaults to a
no-op text system and would not parse or register the fonts. The bench path selects gpui's real
Linux text system without connecting to a display.

Run the Criterion bench from the repository root:

```sh
cargo bench --manifest-path src/crosshook-native/Cargo.toml \
  -p crosshook-widgets --bench fonts_register
```

`BENCH_MEASUREMENT=wall-time` disables hardware counters. The default run used here completed
successfully and reported allocation/software counters, but printed that Linux hardware
instruction counters were unavailable (`Permission denied`, `perf_event_paranoid`). No instruction
count is claimed.

`tests/font_register_cost.rs` is a manual one-shot probe. It constructs the same real text system,
takes its baseline after platform construction (including the system-font scan), reads `VmRSS` and
`smaps_rollup` RSS, then times exactly one `fonts::register` call before reading RSS again. It has
no timing assertions and is ignored by the default test run. Reproduce one observation with:

```sh
cargo test --release --manifest-path src/crosshook-native/Cargo.toml \
  -p crosshook-widgets --test font_register_cost -- \
  --ignored --exact font_register_cost --nocapture --test-threads=1
```

For the recorded summary, the same release test binary was executed directly 10 times in fresh
processes with those test arguments. Each row above is one complete fresh process; there was no
reuse of its text system or allocator.

## Limits

- The one-shot interval covers only `fonts::register`. It excludes process launch, gpui platform
  construction, fontconfig's system-font scan, theme setup and window creation.
- RSS is page-granular and includes allocator retention and font-database allocations. It need not
  equal the 893.66 KiB of embedded source bytes. Criterion's allocation count/bytes describe
  repeated registrations, not the first registration's total allocation.
- The shared host was not idle and no CPU frequency or cache isolation was attempted. Treat these
  as local observations, not a performance gate or a cross-machine guarantee.
- No window, compositor, GPU, screen reader or controller was exercised. Full `crosshook-ui` G2
  warm-start and G3 process-tree memory A/B measurements require the existing real-display bench
  environment and are not inferred from this targeted result.
  The real-display A/B for [YAN-2673](https://linear.app/itcn/issue/YAN-2673) is in
  [`native/E1-hyprland/fonts-ab/`](native/E1-hyprland/fonts-ab/README.md): about +10 ms warm
  `READY` and +1 MB idle PSS on E1.

## Storage boundary

Build-time benchmarks and documentation only. No TOML settings, SQLite metadata or user runtime
state is read or changed; the probe reads only its own `/proc` entries.
