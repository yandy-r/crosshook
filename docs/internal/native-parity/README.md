# Testing a ported native screen

Start with the [screen parity checklist](TEMPLATE.md). Use Classic to identify the observable behavior and service contract. Keep reducer and validation boundary cases in `crosshook-view-model` and drive the native UI through the actual controls for the interactions users perform.

## Behavior tests

Add tests alongside the [example behavior tests](../../../src/crosshook-native/crates/crosshook-ui/tests/behavior.rs). Each `#[gpui::test]` receives a `TestAppContext`. Call `fixture_app()` for real application services and stores, and keep the returned fixture alive while the screen is using them. Prepare plain view data through the bridge before opening the window. The fixture uses temporary configuration and data roots and starts offline with startup scans and the session bus disabled. Each test gets a fresh copy of the synthetic M0-01 inputs. See their [provenance](../../../src/crosshook-native/crates/crosshook-ui/tests/fixtures/m0-01/README.md).

- Open the screen with `testing::open` to use the Kit Root and CrossHook focus and overlay keymaps.
- Give controls scoped, stable element IDs. `Focusable` and Kit controls expose their own observations. For a custom element, opt in with `gpui_kit::TestSupportExt` and `.id("screen.widget").test_support()`.
- Use `find` and `try_find` to inspect the last rendered frame. Use `click`, `typewrite`, and `tap_key` to drive input. Assert the path returned by `focus_path` when testing focus.
- Verify visible results, focus, accessible names and service outcomes. Call `render` after injecting an app event or updating an entity. Advance gpui's test clock for timers.
- Record screen-reader, controller and real hardware checks in the parity checklist when the screen needs them.

```sh
cd src/crosshook-native
env -u DISPLAY -u WAYLAND_DISPLAY cargo test --locked -p crosshook-ui --features test-support --test behavior
```

## Pixel snapshots

Add scenarios to the [snapshot test](../../../src/crosshook-native/crates/crosshook-ui/tests/snapshots.rs). Use the same view and fixture as the behavior tests, a fixed viewport and deterministic input. Freeze any time-dependent values and register the embedded fonts. The test uses gpui's offscreen renderer with Mesa's lavapipe Vulkan driver. Install `mesa-vulkan-drivers` on Ubuntu, or point `CROSSHOOK_LAVAPIPE_ICD` at its ICD manifest. The reference environment is the Ubuntu 24.04 x86-64 runner.

```sh
cd src/crosshook-native
cargo test --locked -p crosshook-ui --features test-support
CROSSHOOK_UPDATE_SNAPSHOTS=1 cargo test --locked -p crosshook-ui --features test-support --test snapshots
```

Review the PNGs before committing. Each approved SHA-256 covers the little-endian width and height followed by the RGBA pixels. Commit both the PNG and its matching hash. The test saves current images and any pixel diffs under `target/ui-snapshots` by default. Set `CROSSHOOK_SNAPSHOT_ARTIFACTS` to use a different directory. Three fresh CI runners verify the approved hashes. The PR workflow also compares against images from the base commit and uploads the results. Magenta marks changed pixels in the diff.

## Storage

The fixture uses the usual TOML settings and profiles plus SQLite metadata, all under a temporary directory. Simulated focus, transient screen state and appended sample log lines live in memory. The suite adds no application data or migrations. Contributors can inspect the synthetic inputs, approved PNGs, hashes and CI artifacts in the repository or run outputs.
