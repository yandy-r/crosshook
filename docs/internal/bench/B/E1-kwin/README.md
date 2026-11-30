# B on E1, KWin DRM session (Classic re-check after YAN-2442)

These are Classic captures from 2026-11-30, for [YAN-2532](https://linear.app/itcn/issue/YAN-2532). They check that the wayland-rs shim and runner changes in [YAN-2442](https://linear.app/itcn/issue/YAN-2442) ([#679](https://github.com/yandy-r/crosshook/pull/679)) still drive Classic G4, G5 and G8. They are not a new baseline. The M0-06 baseline stays in [`../E1/`](../E1/README.md).

## Environment

E1 hardware with the RTX 5070 Laptop GPU, NVIDIA 615.78.08, kernel `7.2.15-4-omarchy`, governor `powersave`. The host desktop is now Omarchy/Hyprland, not Fedora 45 with KDE. KWin 6.8.1 ran as a bare DRM session on tty8, started through a transient `systemd-run` unit with `PAMName=login`. It had no Plasma shell and composited with OpenGL ES on NVIDIA. The window was on DP-3 at 3840×2160 and 180.06 Hz. This differs from the M0-06 Fedora/KDE setup (NVIDIA 620.70.06, full Plasma session), so the rows are only compared loosely.

The build was a native release binary of `main` at `bc78b9c5`, with fixtures seed 42 (500 profiles). G4 and G8 ran 2 iterations each. G5 ran 20 trials over 2 iterations.

## Results

| Metric | Scenario              | p50 ms | p95 ms | Status   | M0-06 E1 p50 / p95 |
| ------ | --------------------- | ------ | ------ | -------- | ------------------ |
| G4     | `library`             | 204.1  | 214.8  | captured | 199.9 / 216.6      |
| G4     | `console`             | 48.7   | 137.5  | captured | not captured       |
| G4     | `settings`            | 109.7  | 232.2  | captured | 111.1 / 244.4      |
| G5     | `search`              | 195.8  | 211.4  | captured | 204.2 / 223.5      |
| G5     | `toggle_favorite`     | 30.1   | 42.4   | captured | 33.5 / 55.6        |
| G5     | `dpad`                | 49.3   | 59.0   | captured | 55.0 / 73.9        |
| G5     | `route_switch`        | 138.6  | 168.2  | captured | 158.9 / 186.7      |
| G5     | `toggle_optimization` | n/a    | n/a    | failed   | 123.8 / 138.0      |
| G8     | `replay_scroll`       | 164.4  | 259.7  | captured | 194.4 / 205.5      |

G8 memory growth was 113.9 MB, with a peak PSS of 892.7 MB. In M0-06 they were 55.2 MB and 824.3 MB. This harness's G8 was not run on the pre-PR commit, so the gap is not attributed to anything. It is flagged in [YAN-2536](https://linear.app/itcn/issue/YAN-2536).

## Findings

1. **The YAN-2442 harness leaves Classic unchanged.** G4 ran twice in the same session with the pre-PR harness (`4409bb6a`) and twice with `bc78b9c5`. Every row was `captured` both times, and the library p50 was 200.0 and 204.2 ms before versus 204.0 and 201.8 ms after. Classic sends no `BENCH_CLOCK_FLOOR` or `BENCH_CONSOLE` markers, so G4 `console` and G8 placed the cursor at (800, 860) as before.
2. **G5 `toggle_optimization` fails before and after the PR.** It reported `MARK_TIMEOUT: toggle_optimization seq 0 render not seen within 10 s` on both `4409bb6a` and `bc78b9c5`. The fault is in the app or this environment, not in YAN-2442. It captured on 2026-11-26/27 at app source `ff035d9d`, so this is tracked in [YAN-2536](https://linear.app/itcn/issue/YAN-2536).
3. **KWin must start in an active session.** When KWin started on a VT that was not yet in the foreground, it disabled both outputs. Every commit then came back `discarded`, and READY never arrived (`READY_TIMEOUT`). The fix is to switch to the VT first and then start the session. Use a VT above logind's `NAutoVTs` (tty8): switching to tty5 first had logind spawn `getty@tty5`, which then held the terminal.

`provenance/` holds each run's `provenance.json`, with home paths replaced by `~`.
