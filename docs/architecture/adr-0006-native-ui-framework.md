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

The gate is YAN-860's numeric table. Every value is measured; links point to the matrix (M0-06) and probe (M0-09).
Times are p95 unless stated; one refresh interval on E1/E3 is 5.55 ms (180.06 Hz); "vs B" is the speed-up over tuned
Tauri on the same environment.

| #   | Criterion and threshold                                                                                        | iced                                                                                                                                                                         | gpui                                                                                                                                                                                          |
| --- | -------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | G1 cold READY: ≥ 2.0× faster than A and ≥ 1.5× faster than B, on E1 and E2                                     | **Unknown.** E3 514 vs B 1166 ms (2.3×). No E1 cold capture (YAN-2444). A, E2: not measured                                                                                  | **Not met on E1.** E1 963 vs B 1240 ms (1.29×); E3 523 vs 1166 ms (2.2×). A, E2: not measured                                                                                                 |
| 2   | G4 scroll (library, console): ≤ 1 interval on E1/E3, ≤ 16.7 ms on E2, dropped frames < 1 %                     | **Not met.** E1 library 5.6 ms (met), console 44.4 ms. E3 not captured (host link fault). Dropped frames: not reported                                                       | **Not met.** E1 library, settings, console all 44.4 ms; E3 44.4 ms                                                                                                                            |
| 3   | G5 keystroke-to-photon: ≥ 2.0× lower than A and ≥ 1.3× lower than B                                            | **Met vs B**: E1 ratios 0.07–0.45 (2.2–14× lower). A: not measured                                                                                                           | **Met vs B**: E1 ratios 0.06–0.40 (2.5–17× lower). A: not measured                                                                                                                            |
| 4   | G6 UI-thread stalls > 16 ms from core work: 0                                                                  | **Unknown** (no G6 producer). Core runs on `spawn_blocking` by design                                                                                                        | **Unknown** (no G6 producer). Core runs only in `core_bridge` on tokio, asserted by a test                                                                                                    |
| 5   | Focus: 100 % of slice widgets by D-pad and keyboard, zone cycling, no fork of toolkit core widgets             | **Met**, with one caveat: A cycles a `pick_list` value instead of opening it. ~600-line wrapper layer, no fork                                                               | **Partial.** 100 % are targets by construction, asserted headless only; `Select` opening and a real-display sweep are open (YAN-2476). No fork                                                |
| 6   | E3-sw fallback: usable, scroll ≤ 2 intervals at 60 Hz (33.3 ms), no crash in 30 min                            | **Met for scroll** (library 5.6, console 16.7 ms, GL on llvmpipe). 30-min soak on E3-sw: not run                                                                             | **Not met.** Library 44.4 ms (GL on llvmpipe, no `zed#50996` crash). 30-min soak on E3-sw: not run                                                                                            |
| 7   | NVIDIA E1: no crash in a 30-min soak on the default renderer, or automatic fallback with a documented override | **Met.** Vulkan soak passed (also NVIDIA-only); tiny-skia soak passed. Mismatched GL extension falls back to tiny-skia automatically                                         | **Met.** Vulkan and lavapipe soaks passed. With a mismatched GL extension **no window opens** and the process keeps running ([zed#65960](https://github.com/zed-industries/zed/issues/65960)) |
| 8   | AccessKit: Orca reads name and role for every slice control, upstream or on a pinned fork with a merge plan    | **Fail.** No AccessKit upstream; the pop-os fork registers no widget nodes and does not build at our pin; PR #1849 does not resolve. ~10 pts (fork repair) or 13 (own layer) | **Fail (partial).** Upstream AccessKit: buttons pass; switch, select, number input and text input partial; modal, cards and log have no node. ~6 pts, mostly app-side                         |
| 9   | IME: ibus and fcitx5 commit on Wayland and in Game Mode (OSK)                                                  | **Desktop met** (12/12 cells: Wayland, XWayland, nested gamescope). Game Mode OSK: unknown                                                                                   | **Desktop met** (12/12 cells). Game Mode OSK: unknown. `zed#60578` (XIM no reconnect) is open, not triggered                                                                                  |
| 10  | Portal file dialog with no gtk3/glib dependency                                                                | **Partial.** `cargo tree -i gtk`/`-i glib-sys` empty (rfd `xdg-portal`); the Flatpak smoke test is open (YAN-2444)                                                           | **Met.** In the Flatpak, one `FileChooser.OpenFile` call opened the KDE portal; no gtk/glib in the tree                                                                                       |

Other measured differences ([matrix](../internal/bench/spike-matrix.md), spike reports):

| Item                             | iced                                                               | gpui                                                                                                                                            |
| -------------------------------- | ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| G2 warm first present (E1)       | 293 ms                                                             | 394 ms                                                                                                                                          |
| G3 idle PSS (E3)                 | 95 MB                                                              | 109 MB                                                                                                                                          |
| G8 console flood p95 / growth    | 16.7 ms / 2.3 MB (E1)                                              | 17.6 ms / 2.5 MB (E1); 76 MB growth on E3                                                                                                       |
| Stripped binary / Flatpak bundle | 23.9 MB / not built                                                | 42.1 MB / 10.3 MB                                                                                                                               |
| Unique crates; clean build       | 436; 63 s                                                          | 618; 94.5 s                                                                                                                                     |
| Stock widgets used by the slice  | none beyond core; hand-written focus wrapper and culled log widget | `VirtualList`/`uniform_list`, `FocusHandle` Tab order, `Dialog` focus trap, `Form`, `Select`, `NumberInput`, `Switch`, Lucide assets, `History` |
| Governance                       | MIT; maintained forks exist (COSMIC, Halloy)                       | `gpui-pre` and `gpui-kit` share one crates.io owner, weekly releases; Zed's own `gpui` crate is stale at 0.2.2                                  |
| `cargo deny` (workspace policy)  | clean                                                              | 5 licence errors + 1 advisory on the spike graph (YAN-2481)                                                                                     |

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
   advisory (GitHub #26, YAN-755) cannot be closed while it ships. Both native spikes beat B by 2–16× on every
   measured startup, memory and input metric.
2. **Accessibility (#8) is the criterion both toolkits fail; gpui fails it with a path.** gpui has an upstream
   AccessKit integration. Its gaps are app code and GPUI Kit pass-throughs that are fixed or tracked upstream, about
   6 points. iced has no upstream path: we would own an AccessKit layer or a downstream fork (10–13 points, plus a
   rebase cost on every bump). rc.1 is gated on Orca parity, so this cost is certain, not optional.
3. **Less custom widget code for the parity port.** The M1 widget backlog (focus layer, virtual list and log, modal
   stack, form primitives, selects) maps onto stock gpui/Kit components. iced needed hand-written focusable wrappers
   and a custom log widget for the slice alone, and its `pick_list` has no keyboard API.
4. **gpui's scroll numbers (#2, #6) equal the bench's input cadence.** G4 sends one wheel notch every 33 ms and G9
   steps the window at 30 Hz. gpui's p50 33.3 ms is one presented frame per input event, not a measured throttle.
   Per-event latency and missed frames were not measured. Condition C2 below makes this a pass/fail check, not an
   assumption.

The owner accepts these risks: the NVIDIA mismatched-GL no-window case (#7 fallback), the larger binary (42 MB stripped;
the 12 MB bundle target is met at 10.3 MB), and single-owner governance of `gpui-pre` and GPUI Kit.

### Conditions

If any condition fails, this ADR is reopened and the iced or NO-GO branch is re-evaluated with the new data.

| ID  | Condition                                                                                                                                                                 | Due                        | Tracked by        |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- | ----------------- |
| C1  | `cargo deny --locked check` passes on the adopted gpui graph (licence and advisory findings resolved, no policy weakened without its own justification)                   | before M1-13 merges        | YAN-2481          |
| C2  | G4 re-measured with per-event latency and missed frames: E1 `library` p95 ≤ 1 interval at the display's own refresh (≤ 8.3 ms at 120 Hz), and E3-sw ≤ 33.3 ms             | before v0.7.0-alpha.1      | YAN-2442, YAN-785 |
| C3  | Broken-GPU fallback: when no adapter configures the surface, the app quits that attempt and relaunches on a CPU adapter (lavapipe, then llvmpipe-GL) with a logged reason | before v0.7.0-alpha.1      | YAN-880 (M1-13)   |
| C4  | Orca reads name and role for every ported control; modal, card and log nodes exist; live regions announce without moving focus                                            | before M2-14               | YAN-884, YAN-867  |
| C5  | Steam Deck E2-D/E2-G matrix, Game Mode XIM and Steam OSK                                                                                                                  | before M5-01 (YAN-818)     | YAN-2492          |
| C6  | G6 producer and spike-style G7 idle capture on the native UI                                                                                                              | before v0.7.0-alpha.1 gate | YAN-785, YAN-788  |

## Pinned versions and upgrade policy

**Benchmarked pins** (the evidence above): `gpui-pre =0.3.8` (zed@279fe07, 2026-10-05) with the `gpui-pre-*` family
at `=0.3.8`; GPUI Kit family `=0.7.1` (`gpui-kit`, `gpui-base`, `gpui-component`, `gpui-component-macros`,
`gpui-kit-assets`); `gpui_tokio` vendored from zed@279fe07 (104 lines, Apache-2.0).

**Adoption pin for M1-13:** `gpui-pre =0.3.14` (zed@f126950, 2026-11-23) and the GPUI Kit family `=0.11.0`, with
`gpui_tokio` re-vendored from zed@f126950. This upgrade was measured: zero compile errors and a 4-line source change
([gpui report](../internal/spikes/gpui.md#measured-upgrade-gpui-pre-0314--gpui-kit-0110)). It also carries the Kit
text-input AT-SPI fixes that #8 needs. The M1-13 PR re-runs the E1 soak and the E3/E3-sw/E1-mismatch smoke matrix
on it, and records any change to these pins here.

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

## Consequences

**Executor and core boundary.** gpui owns the main thread (foreground executor; smol workers). `crosshook-core` and
`crosshook-app` run only on the tokio runtime, through the vendored `gpui_tokio` handle, from `crosshook-ui/src/bridge/`
(the native UI rule in `AGENTS.md`). The process uses one zbus backend, `async-io` (done in #655, YAN-2475).

**Widget kit and custom widgets.**

- From GPUI Kit: virtual lists, dialogs with a focus trap, form widgets (`Form`, `Select`, `NumberInput`, `Switch`),
  tabs, popovers, toasts, `History`.
- Built by us in `crosshook-widgets`:
  - focus zones with memory and the spatial D-pad engine (the spike engine, ported);
  - the gilrs bridge;
  - an accessible-label pass-through for every form primitive;
  - the ring-buffer console view on `uniform_list` with a `Role::Log` node;
  - cover-art textures with an LRU (`drop_image` on evict).

**Accessibility.** One `Announcer`, with `Role::Status`/`Live::Polite` and `Role::Alert`/`Live::Assertive` nodes and
a synthetic child per message, replaces the 46 Classic live regions. Every interactive widget is built through the
focus layer, so its role, label and announcement are set in one place. The checkpoints are M2-14 and rc.1.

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

- Any condition C1–C6 fails.
- A regression in any gate metric on a pin bump.
- A dealbreaker in the Deck matrix (YAN-2492).
- A governance change: `gpui-pre` or GPUI Kit stops publishing or changes owner, or Zed publishes a current official
  `gpui` crate (adopt it).
- iced ships upstream AccessKit, or an iced 1.0 release. Re-run the slice comparison and compare it with gpui's
  delivered state.

## References

- Research and plan: [`docs/research/native-ui-migration/README.md`](../research/native-ui-migration/README.md)
- Benchmark contract: [`docs/internal/bench/README.md`](../internal/bench/README.md)
- Hardware matrix: [`docs/internal/bench/spike-matrix.md`](../internal/bench/spike-matrix.md)
- Spike reports: [iced](../internal/spikes/iced.md), [gpui](../internal/spikes/gpui.md),
  [AccessKit/Orca/IME](../internal/spikes/a11y-ime-probe.md)
- [ADR-0001 — Platform host gateway](./adr-0001-platform-host-gateway.md) (applies to the UI crates)
- [ADR-0002 — Flatpak portal contracts](./adr-0002-flatpak-portal-contracts.md) (portal clients, zbus backend)
