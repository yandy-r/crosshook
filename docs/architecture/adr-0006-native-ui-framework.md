# ADR-0006: Native UI framework: gpui, by owner override of the M0 gate

**Status**: Accepted — 2026-11-29 (gate override, owner sign-off: Yandy Ramirez)

Tracking: Linear YAN-860 (M0-07) / GitHub yandy-r/crosshook#670. The migration plan calls this record "ADR-0002", its
planning label. ADR-0002 and ADR-0005 were already taken, so it is filed as ADR-0006.

---

## Context

CrossHook's Classic UI is Tauri v2 + React on WebKitGTK. M0 set out to find out whether a native Rust UI is worth a
16-month strangler migration (Linear project P-YAN-43), and if so, which toolkit.

- **Perf diagnosis and baseline A** (M0-02, M0-03): shipping `v0.6.1`. It has synchronous IPC hot spots
  ([ranking](../internal/bench/A/sync-command-ranking.md)) and a DMA-BUF workaround for NVIDIA
  ([A summary](../internal/bench/A/summary.md)). No A G1–G10 run exists, so **no ratio against A can be computed**.
- **Tuned Tauri B** (M0-03, M0-08): async commands, a console ring buffer, render-cost removals. B is still far from the
  desktop gates. On E1 it measures G1 cold READY p95 1240 ms, G3 idle PSS 390 MB, G4 library p95 217 ms, G5 search
  p95 224 ms and G8 p95 205 ms ([matrix](../internal/bench/spike-matrix.md#e1-nvidia-b-native-and-flatpak)).
- **Two spikes on the same slice:** a 500-card library, the console replay, the gamescope form, a modal with a focus
  trap, and gilrs focus zones.
  - iced, M0-04: [report](../internal/spikes/iced.md), [E1 data](../internal/bench/C-iced/E1/).
  - gpui, M0-05: [report](../internal/spikes/gpui.md), [E1 data](../internal/bench/C-gpui/E1/).
- **Hardware matrix** (M0-06): [`spike-matrix.md`](../internal/bench/spike-matrix.md) covers E1 (NVIDIA RTX 5070),
  E1-mismatch, E3 (RX 9070 XT, RADV) and E3-sw (llvmpipe), with 30-minute soaks.
- **Accessibility and IME probe** (M0-09): [`a11y-ime-probe.md`](../internal/spikes/a11y-ime-probe.md).

Every Steam Deck measurement (E2-D, E2-G, Game Mode window system, Steam OSK, Deck idle power) is **unknown**: no Deck
was available. These rows are re-evaluated by YAN-2492, which must run before M5-01 (YAN-818). A Deck result that is a
dealbreaker for gpui reopens this ADR.

## Options

1. **Tuned Tauri** (NO-GO). Stay on the 0.6.x line, keep the toolkit-agnostic `crosshook-app`/`crosshook-view-model`
   work, re-spike later.
2. **iced**, pinned to git `a8231fd9ddf3570f95affba2d45a9be092007f71` (`0.15.0-dev`, 2026-10-07), tokio executor,
   wgpu + tiny-skia.
3. **gpui**: `gpui-pre` (an unofficial crates.io snapshot of Zed's in-tree `gpui`) plus GPUI Kit (Longbridge), with a
   vendored `gpui_tokio`.

## Gate evaluation

The gate is YAN-860's numeric table. Every value is measured, and each row links its source: M0-06
([matrix](../internal/bench/spike-matrix.md)), M0-09 ([probe](../internal/spikes/a11y-ime-probe.md)) or the spike reports. Times are p95 unless stated. One refresh interval on E1/E3
is 5.55 ms (180.06 Hz). "vs B" is the speed-up over tuned Tauri on the same environment. Every Steam Deck (E2) part is
**unknown** until YAN-2492.

| #   | Criterion and threshold                                                                                        | iced                                                                                                                                                                                                       | gpui                                                                                                                                                                                                                                                                                                                          | Source                                                                                                                                           |
| --- | -------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | G1 cold READY: ≥ 2.0× faster than A and ≥ 1.5× faster than B, on E1 and E2                                     | **Unknown.** E3 514 vs B 1166 ms (2.3×). E1 822 ms (YAN-2444), but on Hyprland and the AMD adapter, not B's KWin/NVIDIA run, so no ratio. A: not measured. E2: unknown (YAN-2492)                          | **Not met on E1.** E1 963 vs B 1240 ms (1.29×); E3 523 vs 1166 ms (2.2×). A: not measured. E2: unknown (YAN-2492)                                                                                                                                                                                                             | [E1](../internal/bench/spike-matrix.md#e1-nvidia-b-native-and-flatpak), [E3](../internal/bench/spike-matrix.md#e3-rx-9070-xt-all-three-variants) |
| 2   | G4 scroll (library, console): ≤ 1 interval on E1/E3, ≤ 16.7 ms on E2, dropped frames < 1 %                     | **Not met.** E1 library 5.6 ms (met), console 44.4 ms. E3: not captured (host link fault). Dropped frames: not reported. E2: unknown                                                                       | **Not met.** E1 library, settings and console all 44.4 ms; E3 44.4 ms. Dropped frames: not reported. E2: unknown                                                                                                                                                                                                              | [E1](../internal/bench/spike-matrix.md#e1-nvidia-b-native-and-flatpak), [E3](../internal/bench/spike-matrix.md#e3-rx-9070-xt-all-three-variants) |
| 3   | G5 keystroke-to-photon: ≥ 2.0× lower than A and ≥ 1.3× lower than B                                            | **Met vs B**: E1 p50 ratios 0.07–0.45 (2.2–14× lower). A: not measured                                                                                                                                     | **Met vs B**: E1 p50 ratios 0.06–0.40 (2.5–17× lower). A: not measured                                                                                                                                                                                                                                                        | [E1](../internal/bench/spike-matrix.md#e1-nvidia-b-native-and-flatpak)                                                                           |
| 4   | G6 UI-thread stalls > 16 ms from core work: 0                                                                  | **Unknown** (no G6 producer). Core runs on `spawn_blocking` by design                                                                                                                                      | **Unknown** (no G6 producer). Core runs only in `core_bridge` on tokio, asserted by a test                                                                                                                                                                                                                                    | [iced](../internal/spikes/iced.md#acceptance-criteria), [gpui](../internal/spikes/gpui.md#core-boundary)                                         |
| 5   | Focus: 100 % of slice widgets by D-pad and keyboard, zone cycling, no fork of toolkit core widgets             | **Met**, with one caveat: A cycles a `pick_list` value instead of opening it. A ~600-line wrapper layer, no fork                                                                                           | **Partial.** Every widget is a focus target by construction, and most are asserted headless. Not asserted: `Nav(2)`, Back/Forward, Search, Favorite, the inspector actions. `activate` is a no-op for the number inputs, `Select` and Search. `Select` keyboard opening and a real-display sweep are open (YAN-2476). No fork | [iced](../internal/spikes/iced.md#acceptance-criteria), [gpui](../internal/spikes/gpui.md#acceptance-criteria)                                   |
| 6   | E3-sw fallback: usable, scroll ≤ 2 intervals at 60 Hz (33.3 ms), no crash in 30 min                            | **Met for scroll** (library 5.6, console 16.7 ms, GL on llvmpipe). 30-min soak on E3-sw: not run                                                                                                           | **Not met.** Library 44.4 ms (GL on llvmpipe, no `zed#50996` crash). 30-min soak on E3-sw: not run                                                                                                                                                                                                                            | [E3-sw](../internal/bench/spike-matrix.md#e3-sw-llvmpipe)                                                                                        |
| 7   | NVIDIA E1: no crash in a 30-min soak on the default renderer, or automatic fallback with a documented override | **Met.** Vulkan soak passed (also NVIDIA-only); tiny-skia soak passed. A mismatched GL extension falls back to tiny-skia automatically                                                                     | **Met.** Vulkan and lavapipe soaks passed. With a mismatched GL extension **no window opens**, and the process keeps running ([zed#65960](https://github.com/zed-industries/zed/issues/65960))                                                                                                                                | [matrix](../internal/bench/spike-matrix.md#passfail-matrix)                                                                                      |
| 8   | AccessKit: Orca reads name and role for every slice control, upstream or on a pinned fork with a merge plan    | **Fail.** No AccessKit upstream. The pop-os fork registers no widget nodes and does not build at our pin, and PR #1849 does not resolve. ~10 pts (fork repair) or 13 (own layer), plus ongoing rebase cost | **Fail (partial).** Upstream AccessKit. Buttons pass; switch, select, number input and text input are partial; the modal, cards and log have no node. Live regions announce but move focus. ~6 pts, mostly app-side, excluding the Kit upgrade and later bumps                                                                | [probe](../internal/spikes/a11y-ime-probe.md#accessibility-names-and-roles-orca)                                                                 |
| 9   | IME: ibus and fcitx5 commit on Wayland and in Game Mode (OSK)                                                  | **Desktop met** (6/6 cells: Wayland, XWayland and nested gamescope, ×2 engines; commit only, no preedit or candidate placement). Game Mode OSK: unknown (YAN-2492)                                         | **Desktop met** (6/6 cells, commit only). Game Mode OSK: unknown (YAN-2492). `zed#60578` (XIM, no reconnect) is open and was not triggered                                                                                                                                                                                    | [probe](../internal/spikes/a11y-ime-probe.md#ime)                                                                                                |
| 10  | Portal file dialog with no gtk3/glib dependency                                                                | **Met.** In the Flatpak, one `FileChooser.OpenFile` call opened the GTK portal (Hyprland) and a picked file came back as its host path (YAN-2444); no gtk/glib in the tree                                 | **Met.** In the Flatpak, one `FileChooser.OpenFile` call opened the KDE portal; no gtk/glib in the tree                                                                                                                                                                                                                       | [iced](../internal/spikes/iced.md#evidence-items), [gpui](../internal/spikes/gpui.md#evidence-items)                                             |

Other measured differences ([matrix](../internal/bench/spike-matrix.md), spike reports):

| Item                             | iced                                                               | gpui                                                                                                                                            |
| -------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| G2 warm first present (E1)       | 293 ms                                                             | 394 ms                                                                                                                                          |
| G3 idle PSS (E3)                 | 95 MB                                                              | 109 MB                                                                                                                                          |
| G8 console flood p95 / growth    | 16.7 ms / 2.3 MB (E1)                                              | 17.6 ms / 2.5 MB (E1); 76 MB growth on E3                                                                                                       |
| Stripped binary / Flatpak bundle | 23.9 MB / 6.3 MB (YAN-2444)                                        | 42.1 MB / 10.3 MB                                                                                                                               |
| Unique crates; clean build       | 436; 63 s                                                          | 618; 94.5 s                                                                                                                                     |
| Stock widgets used by the slice  | none beyond core; hand-written focus wrapper and culled log widget | `VirtualList`/`uniform_list`, `FocusHandle` Tab order, `Dialog` focus trap, `Form`, `Select`, `NumberInput`, `Switch`, Lucide assets, `History` |
| Governance                       | MIT; maintained forks exist (COSMIC, Halloy)                       | `gpui-pre` and `gpui-kit` share one crates.io owner, weekly releases; Zed's own `gpui` crate is stale at 0.2.2                                  |
| `cargo deny` (workspace policy)  | not run on the iced spike graph                                    | 5 licence errors + 1 advisory on the spike graph (YAN-2481)                                                                                     |

**Strict outcome.** Both toolkits fail #8, so YAN-860's rule gives **NO-GO**. The research plan's own decision rule
([§6](../research/native-ui-migration/README.md#6-m0-gono-go-gate-adr-0002-thresholds)) also gives NO-GO: both
toolkits fail hard threshold H4 (console flood p95 ≤ 1 interval), and gpui also fails H3.

## Decision

**GO-gpui, as an owner-approved override of the gate.** CrossHook's native UI (`crosshook-ui`, `crosshook-widgets`) is
built on gpui (`gpui-pre`) and GPUI Kit. Classic Tauri stays the shipped default until the plan's beta.2 milestone,
as planned.

### Override rationale

The gate is overridden, not met. These are the reasons:

1. **NO-GO is the worse outcome on the measured data.** Tuned Tauri B fails every desktop perf gate (G1–G5, G8, G10)
   by wide margins: G4 library p95 217 ms and G8 p95 205 ms, against 44.4 ms and 17.6 ms for gpui. Its glib 0.18
   advisory (GitHub #26, YAN-755) cannot be closed while it ships. Both spikes beat B by about 2–16× on warm READY,
   idle PSS, and the G4, G5 and G8 frame and input metrics. They do not win everywhere: gpui's E1 cold READY gain is
   1.29×, both are slower than B on E3 cold first present (1.16× and 1.31× B's time), and gpui is slower on E1 warm
   first present (1.10×).
2. **Accessibility (#8) is the criterion both toolkits fail; gpui fails it with a path.** gpui has an upstream
   AccessKit integration. Its gaps are app code and GPUI Kit pass-throughs that are fixed or tracked upstream, about
   6 points. That excludes the Kit upgrade and later bumps, which are budgeted at 2 points per bump below. The
   dialog name and modal flag, and focus-preserving live regions, are still open. iced has no upstream path: we
   would own an AccessKit layer or a downstream fork (10–13 points, plus an ongoing rebase cost). rc.1 is gated on Orca parity, so this cost is certain, not optional.
3. **Stock components replace hand-written ones.** The slice's line counts are comparable (3,729 vs 3,807; focus
   layer 611 vs 607), but they buy different things. In gpui, the virtual list, dialog focus trap, Tab order and
   form widgets are stock, and the M1 widget backlog maps onto them. iced needed hand-written focusable wrappers
   and a custom log widget, and its `pick_list` has no keyboard API. Keyboard opening of Kit `Select` is not yet
   verified (YAN-2476).
4. **gpui's scroll numbers (#2, #6) equal the bench's input cadence.** G4 sends one wheel notch every 33 ms and G9
   steps the window at 30 Hz. gpui's p50 33.3 ms is one presented frame per input event, not a measured throttle.
   The same cadence did not stop iced from presenting every interval (5.6 ms on E1 and E3-sw), though. So the cadence
   explains gpui's p50, but it is not a bench limit, and gpui may only redraw on input. Per-event latency and missed
   frames were not measured. Condition C2 below makes this a pass/fail check, not an assumption.

The owner accepts these risks:

- the NVIDIA mismatched-GL no-window case (#7 fallback);
- size: the stripped binary (42.1 MB) fails G10 ≤ 25 MB and S6 ≤ 30 MB, and the installed size (42.2 MB) fails
  ≤ 40 MB. Only the bundle (10.3 MB, ≤ 12 MB) meets its target;
- the failed research-plan hard thresholds H3 (scroll) and H4 (G8 p95 17.6 ms; 76 MB growth on E3);
- single-owner governance of `gpui-pre` and GPUI Kit.

### Conditions

If any condition fails, this ADR is reopened and the iced or NO-GO branch is re-evaluated with the new data.

| ID  | Condition                                                                                                                                                                       | Due                        | Tracked by                                                                                                         |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| C1  | `cargo deny --locked check` passes on the adopted gpui graph (licence and advisory findings resolved, no policy weakened without its own justification)                         | before M1-13 merges        | YAN-2481 (cleared on the spike graph; [audit](../internal-docs/dependency-policy.md#gpui-adoption-audit-yan-2481)) |
| C2  | G4 re-measured with per-event latency and missed frames: E1/E3 `library` and `console` p95 ≤ 1 interval at the display's own refresh, dropped frames < 1 %, and E3-sw ≤ 33.3 ms | before v0.7.0-alpha.1      | YAN-2442, YAN-785                                                                                                  |
| C7  | G1 cold READY re-measured on E1 with a shared READY definition: ≥ 1.5× faster than B                                                                                            | before v0.7.0-alpha.1      | YAN-785                                                                                                            |
| C8  | Focus sweep on a real display: every target reached, `Select` opens from the keyboard, typing a space inserts text                                                              | before M1-15 merges        | YAN-2476, YAN-775                                                                                                  |
| C9  | G8 console flood on E1 and E3: p95 ≤ 1 interval and ≤ 15 MB growth                                                                                                              | before v0.7.0-alpha.1      | YAN-792, YAN-785                                                                                                   |
| C3  | Broken-GPU fallback: when no adapter configures the surface, the app quits that attempt and relaunches on a CPU adapter (lavapipe, then llvmpipe-GL) with a logged reason       | before v0.7.0-alpha.1      | YAN-880 (M1-13)                                                                                                    |
| C4  | Orca reads name and role for every ported control; modal, card and log nodes exist; live regions announce without moving focus                                                  | before M2-14               | YAN-884, YAN-867                                                                                                   |
| C5  | Steam Deck E2-D/E2-G matrix, Game Mode XIM and Steam OSK                                                                                                                        | before M5-01 (YAN-818)     | YAN-2492                                                                                                           |
| C6  | G6 producer and spike-style G7 idle capture on the native UI                                                                                                                    | before v0.7.0-alpha.1 gate | YAN-785, YAN-788                                                                                                   |

## Pinned versions and upgrade policy

**Benchmarked pins** (the evidence above): `gpui-pre =0.3.8` (zed@279fe07, 2026-10-05) with the `gpui-pre-*` family
at `=0.3.8` (except the separately versioned `gpui-pre-reqwest`, `=0.12.15`); GPUI Kit family `=0.7.1` (`gpui-kit`, `gpui-base`, `gpui-component`, `gpui-component-macros`,
`gpui-kit-assets`); `gpui_tokio` vendored from zed@279fe07 (104 lines, Apache-2.0).

**Adoption pin for M1-13:** `gpui-pre =0.3.14` (zed@f126950, 2026-11-23; `gpui-pre-reqwest` stays `=0.12.15`) and the GPUI Kit family `=0.11.0`, with
`gpui_tokio` re-vendored from zed@f126950. This upgrade was measured: zero compile errors and a 4-line source change
([gpui report](../internal/spikes/gpui.md#measured-upgrade-gpui-pre-0314--gpui-kit-0110)). The Kit text-input AT-SPI fixes
(Kit #3818, #3894) are expected in 0.11.0 but were not re-probed. The M1-13 PR re-runs the E1 soak and the E3/E3-sw/E1-mismatch smoke matrix
on it, and records any change to these pins here.

**M1-13 adoption run (YAN-880, 2026-11-29).** The pins above are unchanged. On the `crosshook-ui` scaffold release
build (41.6 MB stripped), the E1 laptop now runs Omarchy (Hyprland, NVIDIA 615.78, Mesa 26.2.5) rather than the Fedora/KWin
stack in the evidence:

- E1 default (`auto`, NVIDIA Vulkan): 30-minute soak passed; 52 threads throughout; clean exit on window close, SIGTERM and SIGINT.
- E3 (RX 9070 XT, RADV, selected with `[ui].gpu_device`): window opens.
- E3-sw (`llvmpipe-gl`): window opens on llvmpipe (GL).
- C3: `--renderer gl` on NVIDIA reproduces the no-surface failure; the app skips the missing lavapipe ICD, re-execs on llvmpipe-GL and opens a window. With no Mesa manifests it exits with status 3.
- Not run here: E1-mismatch (`FLATPAK_GL_DRIVERS`; Flatpak is not installed on this host), GNOME and KDE sessions, and the
  Flatpak bundle size. They are owner checks for M1-26 (YAN-859).

**Upgrade policy:**

- Exact `=` pins on **every** family member: GPUI Kit does not pin its own sub-crates.
- Change the lockfile only with `cargo update -p <crate> --precise <version>`. A blanket `cargo update` must not move
  the family.
- Bump at most once per milestone, in a dedicated `build(deps): …` PR. That PR re-runs the M0-06 smoke matrix and
  `cargo deny`, re-syncs the vendored `gpui_tokio`, and is budgeted as a 2-point migration task.
- gpui types stay behind `crosshook-widgets` and the `crosshook-ui` view layer. `crosshook-view-model` stays
  toolkit-free.
- Fork a crate only with an upstream PR or issue link, and drop the fork once upstream ships the fix.
- **Exit plan:** if `gpui-pre` or GPUI Kit stops publishing for 8 weeks, or ownership changes, move to a git pin of
  `zed-industries/zed` (crate `gpui`) at the matching commit, and to a fork of GPUI Kit under the project. Move to
  Zed's official crates.io `gpui` when it is current.

### M3-14 pin update (YAN-906)

The host uses Rust **1.100.0**, `gpui-pre =0.3.15` (zed@a36d485) and GPUI Kit **0.12.0**.
Yandy approved these releases on December 7, 2026. The GNOME 50 SDK uses Flathub's
`rust-stable//25.08` extension (Rust **1.98.1**), so its [separate lockfile and exact pins](../../packaging/flatpak/README.md#rust-workspace)
retain gpui-pre **0.3.14** and Kit **0.11.0**. Both workspaces compile the same Rust source.
The re-vendored `gpui_tokio` source and licence match both Zed revisions byte for byte.
The accesskit consumer matches each toolkit's tree API. `gpui-pre-reqwest` stays at **0.12.15**.

- [Zed #65960](https://github.com/zed-industries/zed/issues/65960) is open. On g7, both Flatpak builds exited with a renderer error when they exhausted the available adapters. [YAN-3364](https://linear.app/itcn/issue/YAN-3364) tracks the first-launch EGL panic with only a mismatched NVIDIA extension.
- [Zed #50996](https://github.com/zed-industries/zed/issues/50996) is open. gpui-pre 0.3.15 uses texture-backed instance data for GL adapters without usable vertex-stage storage buffers. g7 never selected that path. Radeonsi and llvmpipe exposed the buffers, and NVIDIA EGL failed during display initialization. [YAN-3365](https://linear.app/itcn/issue/YAN-3365) tracks the recheck on an adapter with the limit.
- [Zed #60578](https://github.com/zed-industries/zed/issues/60578) is open. The g7 pass did not exercise X11 IME reconnection.
- [Kit #3595](https://github.com/longbridge/gpui-kit/issues/3595) closed on November 27, 2026. The g7 pass did not exercise dialog names or modality with Orca. [YAN-2672](https://linear.app/itcn/issue/YAN-2672) tracks that check.

The loader variables and `ZED_DEVICE_ID` retain their meanings. Old TOML renderer
spellings still load. Review the pins on January 4, 2027. [YAN-3354](https://linear.app/itcn/issue/YAN-3354)
tracks reuniting the workspaces when the GNOME SDK ships Rust 1.100 or later.
The [g7 report](https://github.com/yandy-r/crosshook/pull/1357#issuecomment-7507603916)
records a passing 30.9-minute NVIDIA soak, desktop smoke and before/after benchmarks.
The pooled warm-start p95 rose 5.5%, with a 0.1% improvement in the pooled median and a
2.0% improvement in the per-round gate value. The orchestrator accepted the tail result
as run-to-run noise. [YAN-3363](https://linear.app/itcn/issue/YAN-3363) tracks the
shutdown panic observed in both Flatpak builds.

## Consequences

**Executor and core boundary.** gpui owns the main thread (foreground executor; smol workers). `crosshook-core` and
`crosshook-app` run only on the tokio runtime, through the vendored `gpui_tokio` handle, from `crosshook-ui/src/bridge/`
(the native UI rule in `AGENTS.md`). The process uses no Tokio-backed zbus: `async-io` for zbus 5 (done in #655, YAN-2475) and `default-rt` for the zbus 6 that `crosshook-core`/`crosshook-app` use (YAN-2049).

**Widget kit and custom widgets.**

- From GPUI Kit: virtual lists, form widgets (`Form`, `Select`, `NumberInput`, `Switch`), tabs, `History`. (Dialogs,
  popovers and toasts were planned from Kit; see the update below.)
- Built by us in `crosshook-widgets`:
  - focus zones with memory and the spatial D-pad engine (the spike engine, ported);
  - the gilrs bridge;
  - an accessible-label pass-through for every form primitive;
  - the ring-buffer console view on `uniform_list` with a `Role::Log` node;
  - cover-art textures with an LRU (`drop_image` on evict).

> **Update (2026-11-30, YAN-779):** dialogs, popovers, context menus, toasts and tooltips are built by us in
> `crosshook-widgets` (`overlay/`) instead of taken from GPUI Kit. Kit's dialogs trap and restore focus on their own,
> which would fight the single `FocusZones` model the D-pad, F6 and focus rings rely on; Kit's toast list ticks every
> 50 ms while a toast is shown, which breaks the no-polling-while-idle rule; and `crosshook-widgets` may depend on
> gpui only. Kit stays the source for the other widgets listed above.

**Accessibility.** One `Announcer`, with `Role::Status`/`Live::Polite` and `Role::Alert`/`Live::Assertive` nodes and
a synthetic child per message, replaces the 46 Classic live regions. Every interactive widget is built through the
focus layer, so its role, label and announcement are set in one place. The checkpoints are M2-14 and rc.1.

> **Update (2026-12-01, YAN-884):** the widget layer meets C4 on E1; no go/no-go note is needed. In
> `crosshook-widgets::a11y`, every `Focusable` reports its name, role, state and actions. Modal dialogs are
> `modal` nodes, a log view is a `Role::Log` node with a row per visible line, and the `Announcer` speaks
> without moving focus. Orca 51.1 on E1 (Hyprland) read each control and both live regions
> ([checklist and results](../internal/native-parity/a11y-orca.md)). Two gaps come from the AccessKit AT-SPI
> adapter at the current gpui pin: disabled buttons read as enabled, and a plain combo box's value is not
> spoken. Re-check both at the next gpui bump. The Flatpak needs `--talk-name=org.a11y.Bus` before the
> native UI ships in it. GNOME and in-Flatpak Orca runs remain for M2-14.
>
> **Update (2026-12-02, YAN-2786):** visible log rows now receive their measured bounds from the
> virtual list's prepaint, in both `LogView` and the accessibility gallery; AccessKit-tree tests
> cover those bounds headlessly. The window-root bounds gap is upstream at the current pin:
> `gpui-pre-linux` 0.3.14 implements Wayland `a11y_update_window_bounds` as a no-op because
> Wayland does not expose the window position, so the adapter never receives root window bounds.
> The app cannot set gpui's synthetic root node directly. Re-check this C4 gap at the gpui pin
> bump (YAN-906); the GNOME Orca flat-review re-check remains outstanding and is not claimed by
> the headless tests.

**Renderer override.** gpui does not read `WGPU_BACKEND`, so the override steers the loaders instead.
`[ui] renderer = "auto" | "vulkan" | "gl" | "lavapipe" | "llvmpipe-gl"` and the `CROSSHOOK_RENDERER` env var set
`VK_ICD_FILENAMES`, `__EGL_VENDOR_LIBRARY_FILENAMES` and `LIBGL_ALWAYS_SOFTWARE`; an optional `[ui] gpu_device`
sets `ZED_DEVICE_ID`. An explicit environment value wins over the setting. The selected adapter goes to the log and
to diagnostics export. `auto` applies the C3 fallback.

**Crate layout and coexistence.** The layout is `crosshook-core` → `crosshook-app` → `crosshook-view-model` (optional
`app` feature) → `crosshook-widgets` → `crosshook-ui`. The PR that adds the UI crates adds them to the crate map,
`check-app-deps.sh`, `deny.toml` and `check-host-gateway.sh`. Neither crate may depend on gtk3/glib or `rfd`: file
dialogs go through gpui's ashpd `prompt_for_paths`. Both UIs ship in one Flatpak app-id, behind the cross-binary
instance lock. Releases stay trunk-only per [`RELEASING.md`](../../RELEASING.md), and the native UI stays unreachable
by default until its switch flips. The `release/0.6` question is M0-11's (YAN-889).

**Icons and navigation history.** Lucide via `gpui-kit-assets` (ISC); this settles M1-47. In-app back/forward
history (M1-49) is in scope, on `gpui_base::History`.

**Controller navigation.** Multi-zone navigation is a first-class design: sidebar, content, inspector,
overlays/palette. LB/RB cycle zones and each zone remembers its last target. Overlays trap focus and restore it to the
opener on close. When nothing is focused, the shell root takes focus, so the D-pad works from a cold start (gpui pain
point 5).

**Testing.** UI tests use `#[gpui::test]` (`TestAppContext`, real keymap, Kit `Root`). The iced-named items
(`iced_test` harness, iced pin rebase) are re-planned against gpui; see the Linear sync on YAN-860.

## Persistence classification

| Datum                                                                                                                   | Class             | Notes                                                                                                                  |
| ----------------------------------------------------------------------------------------------------------------------- | ----------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `[ui]` keys: window state, UI scale, density, `renderer`, `gpu_device`, controller mode, layout widths, palette recency | TOML settings     | Added by the PRs that use them. Unknown keys round-trip unchanged (M1-11), so Classic and native share `settings.toml` |
| Metadata DB                                                                                                             | SQLite: no change | Schema stays at the current version; the forward guard and pre-migration backup (M1-10) protect downgrades             |
| Cover textures, virtual-list caches, console ring buffers, navigation history, session dismissals, focus-zone memory    | Runtime-only      | Rebuilt each run; never persisted                                                                                      |

This ADR changes no data. Offline: the toolkit needs no network, and every view works offline. If persistence is
unavailable, the native UI shows the same read-only banner as Classic and makes no silent writes. Users edit `[ui]`
through Settings (M3-06) or `settings.toml`.

## Revisit triggers

- Any condition C1–C9 fails.
- A regression in any gate metric on a pin bump.
- A dealbreaker in the Deck matrix (YAN-2492).
- A governance change: `gpui-pre` or GPUI Kit stops publishing or changes owner, or Zed publishes a current official
  `gpui` crate (adopt it).
- iced ships upstream AccessKit, or an iced 1.0 release. Re-run the slice comparison and compare it with gpui's
  delivered state.

## Addendum: virtualized widgets (M1-18)

**Question.** The plan asked whether to vendor iced's unmerged list widget (`feature/list-widget-reloaded`, iced
`#439`) or to build a custom culled widget. With gpui chosen, the iced branch no longer applies; the real choice was
between GPUI Kit's `List`/`Table`, a fully custom element, and gpui's own culled `uniform_list` and `list`.

**Decision.** `crosshook-widgets/src/virtual/` wraps gpui's own elements:

- `uniform_list` for fixed-height rows and for the library card grid (one uniform row of cards per item);
- `list` (`ListState`) for rows that measure their own height.

Both already build only the items in view and scroll natively. CrossHook adds what they lack:

- a keyboard cursor that moves over items that were never built and joins the M1-15 focus layer (one focus stop,
  with edge hand-off);
- grid columns derived from the width;
- a visible-range report for the M1-21 image pipeline;
- the `LogView` ring buffer and follow-tail;
- the `VirtualTable` sort model and sticky header.

The models (`cursor`, `ring`, `sort`) are toolkit-free and unit-tested; the gpui layer is covered by `#[gpui::test]`.

**Why not the alternatives.**

- GPUI Kit's `List` and `Table` own their data through delegate traits, draw their own selection, and do not register
  with the CrossHook focus zones. Wrapping them would mean fighting their keys and state.
- A fully custom element would re-implement scrolling, momentum and hit-testing that `uniform_list` already does well,
  for no measured gain.

**Costs accepted.**

- `uniform_list` builds item 0 once per frame to measure the row height: one extra item, whatever the count.
- Measured rows reveal a far item by placing it at the top, because only built rows have heights.
- Log lines are one fixed-height row each. A line longer than 16 KiB is cut in the view (the log file keeps it whole).

**Bounds.** The ring keeps at most 10,000 lines and 8 MiB of text. Pending appends are flushed early once they exceed
the ring's line cap, so a producer cannot grow memory between frames. Everything is runtime-only.

**Measurements.** `cargo run --release -p crosshook-widgets --example virtual_bench -- log|grid` replays 50,000 lines
at 5,000 lines/s and scrolls a 500-card grid; M1-28 folds both scenarios into the bench harness. Results on E1 are in
the M1-18 pull request.

## References

- Research and plan: [`docs/research/native-ui-migration/README.md`](../research/native-ui-migration/README.md)
- Benchmark contract: [`docs/internal/bench/README.md`](../internal/bench/README.md)
- Hardware matrix: [`docs/internal/bench/spike-matrix.md`](../internal/bench/spike-matrix.md)
- Spike reports: [iced](../internal/spikes/iced.md), [gpui](../internal/spikes/gpui.md),
  [AccessKit/Orca/IME](../internal/spikes/a11y-ime-probe.md)
- [ADR-0001 — Platform host gateway](./adr-0001-platform-host-gateway.md) (applies to the UI crates)
- [ADR-0002 — Flatpak portal contracts](./adr-0002-flatpak-portal-contracts.md) (portal clients, zbus backend)
