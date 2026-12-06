# Real-hardware perf checkpoint

Every pre-release (alpha, beta, rc) carries a real-hardware perf checkpoint ([YAN-788](https://linear.app/itcn/issue/YAN-788), plan key M1-52). The headless CI gate ([`scripts/bench/README-headless.md`](../../../scripts/bench/README-headless.md)) runs software rendering in a private Cage. It cannot see GPU, compositor or input-device behaviour. The checkpoint measures the gates of [§9.2](../../research/native-ui-migration/README.md#92-gates-g1g10) on real hardware and judges them against the release stage of [§9.4](../../research/native-ui-migration/README.md#94-perf-checkpoints-at-every-pre-release).

## When

Run it on the commit you are about to tag, for every `vX.Y.Z-alpha.N`, `-beta.N` and `-rc.N`. Commit the results to `main` in a `docs(internal): record the <tag> hardware checkpoint` PR before running `scripts/prepare-release.sh`. See [`RELEASING.md`](../../../RELEASING.md).

Each tag's required gates and ratio follow §9.4 per environment. An environment with no entry for a stage still records its checkpoint, but nothing gates there.

| Stage                               | Required gates (native UI, bundle)                    | E1          | E2-D         | E2-G         |
| ----------------------------------- | ----------------------------------------------------- | ----------- | ------------ | ------------ |
| alpha.1                             | G1, G2, G3, G4, G7; installed delta ≤ +30 MB vs 0.6.1 | 2× target   | —            | —            |
| alpha.2, alpha.3 (and later alphas) | G1, G2, G3, G4, G7                                    | 1.5× target | 1.5× target  | —            |
| beta.1                              | G1, G2, G3, G4, G7, G8                                | target      | 1.25× target | —            |
| beta.2 and later                    | adds G5 (input); Deck idle power recorded, not gated¹ | target      | 1.25× target | 1.25× target |
| rc and final                        | G1–G8 and G10                                         | target      | target       | target       |

¹ §9.4 also adds Deck idle power within 1.25× at beta.2. It is measured against a desktop-idle baseline that the script does not capture yet, so the checkpoint records the discharge rate but does not gate it.

Targets are the E1/E3 and Deck columns of §9.2. The installed-size delta is an absolute +30 MB budget, not scaled. G7 also carries `G7-idle-activity`, the number of the runner's two idle signals (periodic presentation, sustained wakeups) that were present; its target is 0, so either signal fails G7 even inside the CPU and wakeup budgets. Classic rows (G2 and G3 through `run.sh`) are context and never gate.

## Enforcement

[`scripts/check-release-checkpoint.sh`](../../../scripts/check-release-checkpoint.sh) runs in [`release.yml`](../../../.github/workflows/release.yml) twice. The first run is in the first build job, next to the version check, so a bad checkpoint fails before anything is built. The second run is in the publish job, which also collects the files to attach.

- An `-alpha.N`, `-beta.N` or `-rc.N` tag without `docs/internal/perf/checkpoints/<tag>/E1.json` fails. `-spike.N` tags are exempt.
- Every `*.json` in that directory must pass `scripts/bench/check_checkpoint.py --tag <tag>`. The file name names the environment (`E1.json` is E1). The check covers:
  - the structure ([`checkpoint.schema.json`](../../../scripts/bench/checkpoint.schema.json));
  - the tag and environment;
  - every gated row the canonical target table and the stage require, with its canonical target and gate;
  - verdicts that follow from the values and the stage ratio;
  - no local paths (`/home/`, `/tmp/`, `/run/` and similar) in any string.
- An rc or final tag fails unless every checkpoint is `passed`: no rc ships without a passing checkpoint. alpha and beta checkpoints may be `incomplete` or `failed`; they are published as-is so the gap is visible.
- Every `*.json` and `*.md` in the directory is attached to the GitHub Release next to the bundle.
- The checkpoint is not bound to the tagged commit or bundle: nothing checks that its `commit` and build hashes match the release being tagged.

## Prerequisites

- A real Wayland session on the target host. The runner attaches to it (`--display host`); Cage is not needed.
- `perf` and `sysstat` (`pidstat`). The wakeup counter needs `perf_event_paranoid` ≤ 1 for the session, or `--perf-sudo` with passwordless `sudo -n perf`.
- `hyperfine`, `strip` and `flatpak`.
- The [presentation shim prerequisites](../bench/README.md#presentation-collector) (`cc`, `wayland-scanner`, libwayland-client ≥ 1.24).
- A user ACL on `/dev/uinput`. The native input collectors (below) inject a wheel, keys and a virtual gamepad through it.
- For the native input collectors: a KWin or Hyprland session (`hyprctl` for Hyprland), `mangohud`, `gpu-screen-recorder` (its KMS capture helper `gsr-kms-server` needs `cap_sys_admin`, which the Arch package sets) and `ffmpeg`. The virtual gamepad must be readable by the seat user: systemd's `70-uaccess.rules` tags joysticks `uaccess`, so no rule is needed on a normal desktop.
- No running CrossHook. Do not touch the keyboard or mouse during the run.
- Release builds of the tagged commit: `./scripts/build-release-binary.sh` (both binaries), `./scripts/build-flatpak.sh --skip-build --strict`, and `cargo build --release -p crosshook-core --example bench_fixtures`.

## Commands

E1, native and Flatpak bundle (from the repository root):

```sh
TAG=v0.7.0-alpha.1
DIST=$(./scripts/build-release-binary.sh --print-paths | sed -n 's/^DIST_DIR=//p')
TARGET=$(./scripts/build-release-binary.sh --print-paths | sed -n 's/^CARGO_TARGET_DIR=//p')
# run.sh refuses inputs inside the CrossHook data store, so stage the artifacts elsewhere first.
STAGE=$(mktemp -d); cp "$DIST"/crosshook-ui "$DIST"/crosshook-native "$DIST"/CrossHook_amd64.flatpak "$STAGE"/
scripts/bench/hardware-checkpoint.sh --env E1 --tag "$TAG" \
  --out "docs/internal/perf/checkpoints/$TAG" --raw "$STAGE/raw" \
  --native-binary "$STAGE/crosshook-ui" --classic-binary "$STAGE/crosshook-native" \
  --bundle "$STAGE/CrossHook_amd64.flatpak" --generator "$TARGET/release/examples/bench_fixtures"
```

The bundle must be installed (`flatpak install --user`) for G10's installed size. Use a separate `FLATPAK_USER_DIR` to keep the host installation untouched. The run takes about 25 minutes:

- the native runner: G1 and G2 ×10, a 60 s idle sample, 10 trials per input scenario, the 50k-line replay;
- the native input collectors: G4 with frame pacing, G6 and gamepad-to-focus (about 8 minutes; see [Native input collectors](#native-input-collectors));
- Classic G2 ×10 and the 600 s G3;
- G10.

E2 (Steam Deck LCD, then OLED when available):

- **Desktop Mode (E2-D):** the same command with `--env E2-D` and `--classic-flatpak` in place of `--classic-binary`. Run it on battery at fixed brightness so the idle window also records the `upower` discharge rate. Run it once at the default TDP and once with the TDP capped at 5 W in the performance overlay, into two `--raw` directories. Commit the default-TDP JSON as `E2-D.json` and attach the 5 W summary as `E2-D-5W.md`.
- **Game Mode (E2-G):** launch the same command from a non-Steam shortcut, with `--env E2-G`.

To assemble a checkpoint from captures already on disk, use `--from-results DIR` in place of the capture flags. `DIR` holds:

- `native/results.json`: the `run-headless.sh --display host` output. Each successful
  attempt records the selected adapter (`name`, `backend`, `driver`) and two idle
  process-tree memory breakdowns alongside the existing G3 PSS samples.
- `classic/G2.csv` and `classic/G3.csv` (optional): `run.sh` CSV-mode outputs.
- `size/G10.csv` (optional): `run.sh --metric G10`.
- `native-input/` (optional): the native input collectors' results, `G4.csv`, `G4-pacing.csv`, `G6.csv` and `G5-gamepad.csv`, or `<name>.error` holding the error code of a capture that failed (`G4`, `G6`, `gamepad`).
- `extra.json` (optional): `{"metrics": [{"key": "G4", "subject": "native", "value": 7.9, "source": "…"}]}` for values measured by another collector. Do not repeat a key that `native-input/` already gives.

## Results

`docs/internal/perf/checkpoints/<tag>/<env>.json` and `<env>.md`. The JSON (`crosshook-hardware-checkpoint/1`) records:

- the host inventory: kernel, compositor, GPUs and drivers, NVIDIA driver, refresh rate;
- the adapter selected by gpui for the native run: device name, graphics backend and driver;
- the build hashes;
- one row per metric: value, target, ratio, required flag, source and status;
- the informational native G3 composition rows: private anonymous, private file-backed and
  shared memory. They describe the same sampling window as PSS; only total PSS is gated;
- the idle samplers: GPU `gpu_busy_percent` and runtime-PM status per card, and battery discharge. `gpu_busy_percent` is whole-device busy (every process and the compositor), not CrossHook's share, and reading it can wake a runtime-suspended device;
- an overall status: `passed`, `failed` or `incomplete` (a required gate was not measured).

## Native input collectors

Live mode runs three `run.sh --collect presentation --variant C-gpui` captures of the native binary after the headless runner ([`checkpoint_collectors.py`](../../../scripts/bench/checkpoint_collectors.py)). They drive the host compositor: KWin over D-Bus, or Hyprland through `hyprctl` when KWin does not own its bus name ([`bench_compositor.py`](../../../scripts/bench/bench_compositor.py)). `--skip-input` leaves them out; their rows are then `not_measured`, as they are when the refresh rate is unknown (pass `--refresh-hz`; each capture records `REFRESH_UNKNOWN`). Frame pacing runs on Hyprland only, because the recording's monitor scale is read through `hyprctl`: on KWin the G4 scroll runs without `--frame-pacing` and both pacing rows say why. A G6 count from a stall log that hit its 10,000-line cap is a lower bound and is reported `not_measured`. So is a gamepad capture whose status is `partial` (over 10 % of the presses ambiguous, early or timed out). A capture that runs past 30 minutes gets SIGTERM, so the runner stops the app and removes its root, and is killed only if it is still alive a minute later (`CAPTURE_TIMEOUT`). A capture that fails records only its error code (for example `DISCARD_RATE`), which the row's reason repeats; its full log stays in `--raw` as `<name>-run.log`.

| Row                       | Capture                                                                                                                                                                               | Value                                                                                   | Verdict                                     |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------- |
| `G4`                      | `--metric G4 --scenario library_grid,console_fast --iterations 3 --frame-pacing` (no `--frame-pacing` on KWin): the production Library grid and the console, a wheel notch every 4 ms | The worse scroll p95 of the two scenarios                                               | Gated (G4)                                  |
| `frame-pacing-mangohud`   | The same launches with MangoHud's Vulkan layer logging every present                                                                                                                  | Share of present intervals over 1.5 refresh periods in the scroll, pooled               | Against 0.5 %, never required               |
| `frame-pacing-duplicates` | The same launches: the compositor's refresh counter (MSC) per presented frame; the window region is also recorded by `gpu-screen-recorder`, whose count the source gives              | Share of refreshes in the scroll that repeat the previous frame                         | Against 1 %, never required                 |
| `G6`                      | `--metric G6 --iterations 2`: `library_grid` scrolled and `library_search` typed, with the bench stall log armed                                                                      | UI-thread updates over 16 ms (the source also gives those over 50 ms and the wall time) | Gated (G6) from rc                          |
| `gamepad-to-focus`        | `--metric G5 --scenario library_gamepad --iterations 2 --trials 20`: a uinput gamepad's D-pad moving focus between Library cards                                                      | p95 from the D-pad press to the presented frame that shows the new focus                | Informational (§9.2 has no real-pad target) |

The two pacing rows are G4's §9.2 criteria (dropped < 1 %, frames over 1.5 intervals < 0.5 %). They carry a pass or fail against those targets, scaled by the stage ratio, but no stage requires them yet: the G4 gate is the scroll p95. [YAN-2801](https://linear.app/itcn/issue/YAN-2801) tracks the pacing misses on E1.

Each collector is described in [`docs/internal/bench/README.md`](../bench/README.md): [Hyprland window control](../bench/README.md#hyprland-window-control), [G6 stall log](../bench/README.md#g6-stall-log), [Frame pacing](../bench/README.md#frame-pacing) and [Gamepad-to-focus](../bench/README.md#gamepad-to-focus).

## Limitations

The native G3 is the start route with the 500-profile fixture, not "after visiting all routes".
The composition rows use a detailed `/proc/<pid>/smaps` read alongside each of the two G3
`smaps_rollup` readings. Private anonymous and private file-backed sum
`Private_Clean + Private_Dirty` by mapping backing. Copy-on-write pages in a file mapping count
toward that mapping. Shared is the proportional PSS remaining after subtracting both private
parts. The separate reads can leave a small difference between the sum and the gated PSS.
If either detailed snapshot is unavailable, all three composition rows are `not_measured`.
The native runner reads the `window opened` record from the isolated app log at READY.
A new native capture needs the selected device name to assemble. The backend and driver can
be `null` if gpui leaves them unknown. Older captures without adapter data still assemble.

The Deck runs, including the gamepad collector on a real Deck, are tracked in [YAN-2493](https://linear.app/itcn/issue/YAN-2493). The virtual gamepad proves the input path from evdev to the presented focus change; a physical controller press adds its own USB or Bluetooth latency, which no checkpoint row measures.

The first E1 dry run (2026-12-02), before these collectors, is in [`checkpoints/dry-runs/2026-12-02-E1/`](checkpoints/dry-runs/2026-12-02-E1/README.md). The first E1 run of the native input collectors is in [`checkpoints/dry-runs/2026-12-02-E1-input/`](checkpoints/dry-runs/2026-12-02-E1-input/README.md).

On the host, `sched:sched_wakeup` needs a readable tracefs and `perf_event_paranoid` ≤ -1 for the session. For example, `sudo mount -o remount,mode=755,gid=$(id -g) /sys/kernel/tracing` and `sudo sysctl kernel.perf_event_paranoid=-1`, then restore both (`mode=700,gid=0`, and the previous value) after the run. Without that, the runner fails its idle step.
