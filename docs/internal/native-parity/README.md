# Testing a ported native screen

Start with the [screen parity checklist](TEMPLATE.md). Use Classic to identify the observable behavior and service contract. Keep reducer and validation boundary cases in `crosshook-view-model` and drive the native UI through the actual controls for the interactions users perform.

## Screen checklists

Each ported screen has a filled-in copy of the checklist, in this folder:

- [Library](library.md), [Hero Detail](hero-detail.md), [Launch](launch.md) and the [profile editor](profile-editor.md): the core loop.
- [Proton Manager](proton-manager.md), [Advanced Settings](settings-advanced.md) and the [onboarding wizard](onboarding.md) (a modal with three entry points: first run, Library Add game, Settings > General).
- [Install, Update and Run executable](install.md) (with the Lutris import), [prefix dependencies](prefix-deps.md) (with Windows-version repair) and [Settings](settings.md) (the general sections, prefix storage health, diagnostic export and Manage Launchers; the Advanced section stays in [Advanced Settings](settings-advanced.md)).
- [Discover](discover.md): trainer catalog search, facets, external sources and the TrainerDiscovery modal (Discover page + Hero Trainer tab entry points).
- [Community Browse](community.md), including taps, indexed results, the import wizard and export.
- [Host Tools](host-tools.md): metrics hero, capability tiles, tool inventory with filters, per-tool guidance and details, readiness nags and platform strip.
- [Collections](collections.md): the sidebar section, the view modal with the launch-defaults editor, the assign popover, and TOML export and import review.
- [Health](health.md): the profile health dashboard (cards, issue table with sort, filter and search, panels, version scan), offline readiness and the offline trainer dialog.
- [Version tracking](version-tracking.md): the Hero Trainer tab's Version section (badge, snapshot, manual trainer version, Mark as verified) and the startup version scan on the Health dashboard.
- [Compatibility](compatibility.md): the hub header and the community trainer reports (Proton versions are in the Proton Manager only).
- Cross-cutting maps and checks: the [Classic test map](classic-test-map.md) (every jest-axe and Playwright test to its gpui test, YAN-797), [dialogs](dialog-map.md), [icons](icon-map.md), the [Orca checklist](a11y-orca.md) and the [alpha 2 screen-reader checkpoint](a11y-checkpoint-alpha2.md).

## Behavior tests

Add tests alongside the [example behavior tests](../../../src/crosshook-native/crates/crosshook-ui/tests/behavior.rs). Each `#[gpui::test]` receives a `TestAppContext`. Call `fixture_app()` for real application services and stores, and keep the returned fixture alive while the screen is using them. Prepare plain view data through the bridge before opening the window. The fixture uses temporary configuration and data roots and starts offline with startup scans and the session bus disabled. Each test gets a fresh copy of the synthetic M0-01 inputs. See their [provenance](../../../src/crosshook-native/crates/crosshook-ui/tests/fixtures/m0-01/README.md).

- Open the screen with `testing::open` to use the Kit Root and CrossHook focus and overlay keymaps; `testing::open_at` picks the viewport for screens whose layout depends on the breakpoint.
- Give controls scoped, stable element IDs. `Focusable` and Kit controls expose their own observations. For a custom element, opt in with `gpui_kit::TestSupportExt` and `.id("screen.widget").test_support()`. Dialog titles, body text and toast cards are not observed: assert on their buttons and fields, or on the service outcome.
- Use `find` and `try_find` to inspect the last rendered frame. Use `click`, `typewrite`, and `tap_key` to drive input. Assert the path returned by `focus_path` when testing focus; for the virtual grid read the focus layer (`Shell::focus().zones().focused()`), whose observed snapshot does not report focus.
- Verify visible results, focus, accessible names and service outcomes. For accessibility, set the `snapshot::Recorder` before the first frame and run the audit (`screens::a11y_names::audit` in lib tests, `testing::a11y_audit` in integration tests) scoped to the screen's key prefix: it fails unnamed controls, generic roles and unnamed or non-modal dialogs. Call `render` after injecting an app event or updating an entity. Advance gpui's test clock for timers.
- Record screen-reader, controller and real hardware checks in the parity checklist when the screen needs them.

```sh
cd src/crosshook-native
env -u DISPLAY -u WAYLAND_DISPLAY cargo test --locked -p crosshook-ui --features test-support --test behavior
```

## Core-loop parity tests

The core loop (Library, Hero Detail, the profile editor and Launch) is checked against the React (Classic) oracle in `crates/crosshook-ui/tests/core_loop/`: the production `Shell` over a fixture app (`testing::fixture_session` builds the real Library and Hero hosts; `testing::fixture_shell_host` fills the rest, with a fake launch runner from `tests/support/fake_launch.rs` because no test may run a host tool). Each flow that saves compares the profile TOML and metadata with a Classic twin fixture: a second `fixture_app()` on which the test calls the same `ProfileWriter` methods the Tauri commands reach. The per-screen checklists in this directory map every Classic control and Playwright scenario to its test or to the issue that owns the gap.

```sh
cd src/crosshook-native
env -u DISPLAY -u WAYLAND_DISPLAY cargo test --locked -p crosshook-ui --features test-support --test core_loop
```

The same target also holds `onboarding/`, the onboarding entry points: the production shell over a fixture app (first run on a store with no profiles, Add game and Settings through a real `ProfileWriter` save). The fixture's services run on their own runtime thread, so these tests wait with a bounded loop (`settle`) instead of one `run_until_parked`.

The create, edit and autosave flows of the profile workspace, and export, import and known-good, run on the same fixture stores in the `profile_editor`, `profile_workspace`, `profile_exchange` and `hero_trainer` targets. CI runs the five fixture-store targets together in `.github/workflows/native-ui-snapshots.yml` under a 3-minute budget.

## Screen tests

The M3 screens keep their tests next to the screen, as lib tests behind `test-support` (`src/screens/<screen>/tests*.rs`): traversal, dismissal, error-path and accessible-name tests, and the 16 ms frame-budget gates (`tests_frame_budget.rs`). The workspace test job does not enable `test-support`, so CI's `Headless UI run 1` job in `.github/workflows/native-ui-snapshots.yml` runs them without a display server under a 5-minute budget:

```sh
cd src/crosshook-native
env -u DISPLAY -u WAYLAND_DISPLAY cargo test --locked -p crosshook-ui --features test-support --lib
```

## Pixel snapshots

Add scenarios to the [snapshot test](../../../src/crosshook-native/crates/crosshook-ui/tests/snapshots.rs). Use the same view and fixture as the behavior tests, a fixed viewport and deterministic input. Freeze any time-dependent values and register the embedded fonts. The test uses gpui's offscreen renderer with Mesa's lavapipe Vulkan driver. Install `mesa-vulkan-drivers` on Ubuntu, or point `CROSSHOOK_LAVAPIPE_ICD` at its ICD manifest. The reference environment is the Ubuntu 24.04 x86-64 runner.

The core-loop screens have baselines at the Steam Deck (1280x800) and desk (1920x1080) widths, and at the ultrawide width of the context rail (3440x1440): the Library (`tests/support/library_rails.rs`), Hero Detail (`tests/support/hero_shell.rs`) and the profile editor over `testing::fixture_editor`. Nothing in them comes from a store or the host, so their pixels are stable. Text that the embedded fonts lack falls back to a system font and differs between machines, so keep such characters out of a snapshotted screen: draw status marks and check boxes from the embedded icon set (`crosshook_widgets::form::check_mark` for a hand-built check box row) instead of characters such as ✓, ✗, ℹ, ☑ or ☐ (YAN-2794, YAN-3038).

The M3 configure-and-operate surfaces (YAN-3038) have baselines at 1280x800 and 2560x1440, in standard and high contrast (the `-high-contrast` suffix):

- Install & Run on each tab: `install`, `install-update`, `install-run-executable`.
- The prefix dependency repair prompt on Hero Detail's Profiles tab: `prefix-deps-repair`.
- Proton Manager: `proton-manager`.
- Settings' Storage Health, Diagnostic Export and Advanced sections: `settings-storage-health`, `settings-diagnostic-export`, `settings-advanced-umu`.
- The onboarding wizard's trainer and review stages: `onboarding-trainer`, `onboarding-review`.
- Host Tools with the platform strip and nags: `nags-platform-banners`.
- The high-contrast Launch options tab: `hero-launch-options-{1280x800,2560x1440}-high-contrast`.

Each case opens the real shell over fake ports in `tests/support/m3_*.rs`; `m3_shell` holds the shared host. Settings > Advanced reads its umu and background data only from a live session, so its baseline shows the cards' Pending state; the Denied background state appears in the platform strip instead. The high-contrast worker applies the theme through `app::apply_theme`, the same path as the Accessibility setting. The workers pin `TZ=UTC` and `LC_ALL=C.UTF-8`, because Proton Manager and Settings format dates through them.

```sh
cd src/crosshook-native
cargo test --locked -p crosshook-ui --features test-support
CROSSHOOK_UPDATE_SNAPSHOTS=1 cargo test --locked -p crosshook-ui --features test-support --test snapshots
```

A case without an approved image is reported as unapproved, and the worker still renders every other case, so one CI run uploads every image. Bless only on the reference environment. When the local Mesa differs from the runner's, download the `native-ui-snapshots-*` artifacts of the PR's CI run and review each `<name>.actual.png`. Check that the three runs produced identical images. Copy each approved image to `tests/snapshots/<name>.png` and write its pixel hash to `tests/snapshots/<name>.sha256`. The artifacts hold no hash files: the worker prints `<name> <hash>` for every case in the CI log, and the hash can also be recomputed from the PNG with the formula below. Review the PNGs before committing. Each approved SHA-256 covers the little-endian width and height followed by the RGBA pixels. Commit both the PNG and its matching hash. The test saves current images and any pixel diffs under `target/ui-snapshots` by default. Set `CROSSHOOK_SNAPSHOT_ARTIFACTS` to use a different directory. Three fresh CI runners verify the approved hashes. The PR workflow also compares against images from the base commit and uploads the results. Magenta marks changed pixels in the diff.

## Storage

The fixture uses the usual TOML settings and profiles plus SQLite metadata, all under a temporary directory. Simulated focus, transient screen state and appended sample log lines live in memory. The suite adds no application data or migrations. Contributors can inspect the synthetic inputs, approved PNGs, hashes and CI artifacts in the repository or run outputs.
