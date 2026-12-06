# Native install review frame budget on E1

[YAN-3237](https://linear.app/itcn/issue/YAN-3237) ([#1237](https://github.com/yandy-r/crosshook/issues/1237)), captured 2026-12-06 on a real display. The [YAN-3039 record](../m3-frame-timings/README.md) found that opening the native install review drew frames over the 16 ms budget in 3 of 5 runs. This record finds the cause, and measures `main` and the fix the same way, 5 runs each.

## Results

Every frame from the Install confirm until 30 s after the installer finished. A frame is gpui's whole per-frame CPU work: `Window::draw` plus the `WaylandWindow::draw` that follows it, as in the YAN-3039 record.

| Build   | Runs | Frames | Frame p50 | Frame p95 | Slowest frame | Frames over 16 ms | Updates over 16 ms |
| ------- | ---: | -----: | --------: | --------: | ------------: | ----------------: | -----------------: |
| `main`  |    5 |    704 |   4.96 ms |   8.39 ms |       21.0 ms |     5 (in 2 runs) |                  0 |
| The fix |    5 |    727 |   4.93 ms |   7.43 ms |        9.0 ms |                 0 |                  0 |

Around the review's opening (1.5 s before to 8 s after the installer finished), `main` peaked at 12.9–21.0 ms per run and the fix at 7.5–9.0 ms. Per-run figures are in [`runs/summary.csv`](runs/summary.csv).

## The cause

Two things added up when the review opened.

**The Wine prefix winding down.** When the installer exits, its prefix's wineserver, services, device drivers and thread pools keep running for about half a second. A system-wide `sched_switch` trace showed the UI thread sharing one core with them: it was preempted every 2 ms by `wine_threadpool`, `svchost.exe` or `libusb`, while most other cores were idle. CPU-clock samples confirmed it. A slow frame held as many samples as a normal 6 ms frame, so most of its time was spent waiting for the core, not drawing. With the prefix's processes reniced to 10 by hand, three runs opened the review at 7.8–9.0 ms.

**The review's first frames.** The review drew every discovered executable (24 on a fresh Proton Experimental prefix here, 34 in the YAN-3039 runs) as a card with a long wrapped path, and the whole embedded profile editor in its first frame after the profile loaded. gpui lays out, paints and rasterizes all of it, including what is scrolled out of view. Reopening the review with runtime toggles measured each part. The candidate cards and the editor sections each added about 3 ms to a frame; without both, the frame took 3.7 ms instead of 7.5 ms.

## The fix

- **Installer priority** (`crosshook-app`): the install-game child starts at niceness 10, and Proton, wineserver and the prefix's services inherit it. They yield to the UI on a shared core and run at full speed otherwise. Under Flatpak only the `flatpak-spawn` proxy is lowered.
- **Candidate list** (`crosshook-ui`): the discovered executables are one culled `VirtualList` of fixed-height rows, five in view, each path on one line shortened in the middle. The full path stays in the row's accessible name and in the Final executable field once selected. The list is one focus stop: the arrows reach every candidate.
- **Editor sections** (`crosshook-ui`): once the profile loads, the embedded editor draws two sections, then one more per frame, then the environment table.

Regression checks: `the_review_builds_only_the_candidate_rows_in_view` (34 and 400 candidates; at most 12 rows built per frame; the last candidate still selects from the keyboard), `a_reopened_review_starts_the_candidate_list_on_the_selection`, `the_editor_sections_arrive_one_per_frame` (also after reopening an edited review), and `a_background_child_runs_at_the_background_niceness`. The YAN-905 update gate never saw this cost: no update in any run went over 16 ms.

## Method

As in the [YAN-3039 record](../m3-frame-timings/README.md#method), with these differences:

- **Host:** E1 = g7, Omarchy on Hyprland 0.57.2, kernel 7.3.6-11-omarchy, i9-14900HX with the `powersave` governor. The window was 2688×1620, floating, on DP-3 at 3840×2160, 180.06 Hz. The renderer was `auto`, which picked the RX 9070 XT (RADV).
- **Builds:** `main` at `c5560a4b` and the fix, both `cargo build --release -p crosshook-ui` with `CARGO_PROFILE_RELEASE_STRIP=false`.
- **Flow:** the YAN-3039 install flow, driven by [`tools/run.sh`](tools/run.sh): Install & Run with Proton Experimental (`experimental-11.0-20261203b`) on a fresh prefix, the installer [`noisy-setup.exe`](../m3-frame-timings/tools/noisy-setup.c) (25,000 log lines), then the review. The window ran from the Install confirm until 30 s after the installer's last line.
- **Scope:** [`tools/launch.sh`](tools/launch.sh) starts the app in its own `app.slice` scope (`systemd-run --user --scope`), as a desktop launch would, instead of the agent's low-weight slice.
- **Probes and logs:** the YAN-3039 [`probes.sh`](../m3-frame-timings/tools/probes.sh), [`perfrec.sh`](../m3-frame-timings/tools/perfrec.sh) and [`draws.py`](../m3-frame-timings/tools/draws.py), the presentation shim, MangoHud and the G6 stall log. The diagnosis runs added a `sched_switch` trace (`SCHED=1`) or CPU-clock samples with LBR call stacks (`SAMPLE=1`); the measured runs had neither.
- **Isolation:** one isolated root for every run, with the real Steam install linked read-only; prefixes under the isolated data directory. The capture held the exclusive bench lock with no build running.

## Files

Each `runs/<before|after>-rN/` holds `draws.csv`, `draws-summary.json`, `run-summary.json` (the figures above), `marks.txt` (`flow_start`, `installer_done` and `flow_end`, in `CLOCK_MONOTONIC` ns) and `stalls.log` (header only in every run). [`tools/`](tools/) has the scripts that drove and reduced the runs: [`offcpu.py`](tools/offcpu.py) and [`frameprof.py`](tools/frameprof.py) read the diagnosis traces, and [`renice-loop.sh`](tools/renice-loop.sh) is the renice experiment.

## Not covered

- **Flatpak:** the host-side installer under Flatpak keeps the normal priority. Follow-up: [YAN-3281](https://linear.app/itcn/issue/YAN-3281).
- **Steam Deck:** stays with [YAN-2493](https://linear.app/itcn/issue/YAN-2493).
- **Submit spikes:** two diagnosis runs each drew one frame with a 17–31 ms `WaylandWindow::draw` (present) while the installer was still running, seconds before the review opened. That is the submit side, not the review; none of the 10 measured runs had one.
