# E1 native input collectors, 2026-12-02

The first E1 run of the checkpoint's native input collectors ([YAN-2797](https://linear.app/itcn/issue/YAN-2797)): G4 scroll with frame pacing, G6 stalls and gamepad-to-focus, through `checkpoint_collectors.run_input` (the live step `hardware_checkpoint.py` runs unless `--skip-input`). It is not the v0.7.0-alpha.1 checkpoint and sits outside `checkpoints/v0.7.0-alpha.1/`, so no release reads it.

- **Build:** release `crosshook-ui` from this branch at `fcaa7f6e`; the bench scripts also carried the follow-up MangoHud anchoring fix of the same PR (Python only, the binary is unchanged).
- **Host:** E1, Omarchy/Hyprland 0.56.2, NVIDIA 615.78.08, DP-3 at 180.06 Hz and scale 1. The drivers ran through the Hyprland backend (`uinput+hyprland/1`).
- **Result:** [`E1.md`](E1.md) and [`E1.json`](E1.json), assembled with `--from-results` from [`raw/native-input/`](raw/native-input/) alone, which pass `check_checkpoint.py --tag v0.7.0-alpha.1`. Status is **incomplete** only because this run captured the input collectors and nothing else: every other row says it was not captured. The full E1 dry run is [`../2026-12-02-E1/`](../2026-12-02-E1/README.md).

| Row                     | Value                      | Detail                                                                                                                          |
| ----------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| G4 native scroll        | 5.56 ms p95                | Worst of `library_grid` and `console_fast`, 3 iterations each; required, passes (target 8.3 ms)                                 |
| frame-pacing-mangohud   | 0.80 % over 1.5 refreshes  | 3,497 MangoHud frames in the six timed scrolls; not required, target 0.5 % ([YAN-2801](https://linear.app/itcn/issue/YAN-2801)) |
| frame-pacing-duplicates | 1.60 % repeated refreshes  | 57 of 3,555 refreshes by the compositor's refresh counter; MangoHud's frame times hide 57 as well                               |
| G6 native stalls        | 0 over 16 ms               | 24 s of `library_grid` and `library_search`, 2 iterations each                                                                  |
| gamepad-to-focus        | 12.43 ms p95 (8.93 ms p50) | 40 of 40 virtual D-pad presses on `library_gamepad`; informational                                                              |

The gpu-screen-recorder duplicate counts in [`G4-pacing.csv`](raw/native-input/G4-pacing.csv) are higher than the refresh counter's (up to 13.8 % on `console_fast`), because they also hold the recorder's own capture misses; the checkpoint reports the refresh counter and keeps the recording as corroboration. The G6 producer's positive control (`--inject-stall-ms 40`) counted its one 40.1 ms stall on E1 the same day; see the [bench runbook](../../../../bench/README.md#g6-stall-log).

Not covered here: a physical controller's own USB or Bluetooth latency, and the Steam Deck runs ([YAN-2493](https://linear.app/itcn/issue/YAN-2493)).
