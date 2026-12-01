# crosshook-ui

CrossHook's native UI binary on gpui (`gpui-pre` and GPUI Kit), per
[ADR-0006](../../../../docs/architecture/adr-0006-native-ui-framework.md).

**Status: preview scaffold (M1-13, YAN-880).** It bootstraps the app, opens a
dark placeholder window and implements the renderer override and the CPU
fallback. It is not shipped: the Flatpak and the launchers still start Classic
until M1-26 adds a NativePreview launcher.

## Layout

| Module      | Role                                                                                                              |
| ----------- | ----------------------------------------------------------------------------------------------------------------- |
| `main.rs`   | Calls `crosshook_ui::run`.                                                                                        |
| `lib.rs`    | Entry point: command line → `bridge::start` → `app::run`; exit statuses.                                          |
| `app.rs`    | gpui event loop: fonts and theme, main window (1280x800, min 960x600), fallback hook, shutdown after the loop.    |
| `bridge/`   | The **only** module that calls `crosshook-app` or `crosshook-core`, and the only place blocking I/O runs (tokio). |
| `platform/` | Toolkit glue with no app calls: CLI, renderer decisions, GPUI Kit theme mapping, `log` → `tracing` bridge.        |
| `screens/`  | Views. Only the placeholder until the navigation shell (M1-19).                                                   |
| `vendor/`   | `gpui_tokio` from zed@f126950 (Apache-2.0, see `vendor/gpui_tokio/NOTICE.md`).                                    |

The `core_calls_stay_in_bridge` test fails if `crosshook_app` or
`crosshook_core` appears outside `src/bridge/`. Once gpui runs, app work goes
to tokio: `shutdown_app` (window close and the fallback relaunch) starts with
`runtime::assert_off_ui_thread()`, which panics on gpui's foreground thread.
By design, `bridge::start` and `Started::finish` run on the main thread before
and after the event loop, and `mark_event_loop_begin` records an in-memory
trace mark (a no-op unless the test-only `bootstrap-trace` feature is on).
New core calls go through tokio and start with the same assertion (M1-20 adds
the general async bridge).

## Startup order

1. `crosshook_app::bootstrap::pre_runtime` (Phase A) with the renderer
   `EnvPolicy`: instance lock, Flatpak gate, migrations, then the renderer
   variables, before any CrossHook thread exists.
2. gpui's platform (`app::platform`), still single-threaded: on Linux its
   constructor removes `XDG_ACTIVATION_TOKEN` and `WAYLAND_SOCKET`.
3. A two-worker tokio runtime, then `App::bootstrap` (Phase B) on it.
4. gpui `Application::run`; the runtime handle goes to `gpui_tokio`. With no
   Wayland or X11 display gpui would start headless; the app exits with
   status 3 instead.

`bridge::Started` only comes from `bridge::start`, and `app::run` consumes it,
so the event loop cannot start before bootstrap. `tests/bootstrap_ordering.rs`
checks the order in a real process: every renderer variable is written in the
env-policy step with one thread, and Phase A and Phase B finish before the
event-loop mark.

When the last window closes, or on `SIGINT`/`SIGTERM`/`SIGHUP`, gpui's loop
quits and `app::run` cancels every job (bounded by
`App::DEFAULT_SHUTDOWN_TIMEOUT`), releases the bus name and stops the runtime.

## Renderer override

gpui renders through wgpu and ignores `WGPU_BACKEND`, so the override steers
the Vulkan and EGL loaders. Precedence: a fallback relaunch, `--renderer`,
`CROSSHOOK_RENDERER`, `[ui].renderer`, then `auto`. A loader variable the user
exported wins over the mapping, except on a fallback relaunch.

| Value         | Variables set                                                                                          |
| ------------- | ------------------------------------------------------------------------------------------------------ |
| `auto`        | none                                                                                                   |
| `vulkan`      | none                                                                                                   |
| `gl`          | `VK_DRIVER_FILES`, `VK_ICD_FILENAMES` = `/dev/null`                                                    |
| `lavapipe`    | `VK_DRIVER_FILES`, `VK_ICD_FILENAMES` = the `lvp_icd` manifest                                         |
| `llvmpipe-gl` | Vulkan hidden, `__EGL_VENDOR_LIBRARY_FILENAMES` = Mesa's `50_mesa.json`, `LIBGL_ALWAYS_SOFTWARE` = `1` |

`[ui].gpu_device` (`0x` + four hex digits) sets `ZED_DEVICE_ID` for GPU
renderers. Mesa manifests are looked up under `$XDG_DATA_DIRS`, `/etc` and the
Flatpak GL extension root. An invalid or unavailable value logs a warning and
means `auto`. The chosen renderer, its source, the variables set and the
adapter are logged (`renderer selected`, `window opened`).

**CPU fallback (ADR-0006 C3).** If `open_window` fails, the app shuts down on
tokio and re-execs itself (same PID) on the next renderer: lavapipe, then
llvmpipe-GL, skipping one whose Mesa driver is missing. The instance lock fd is
close-on-exec and the new image takes it through
`CROSSHOOK_INSTANCE_HANDOFF`. If nothing is left it prints why and exits with
status 3; it never keeps running without a window.

The variables stay on the UI process, so natively spawned children inherit
them. The scaffold launches nothing; YAN-2521 scrubs them before M2-07.

## Exit statuses

A second launch asks the running instance (Classic or native) to raise its
window over D-Bus and prints the same messages as Classic. The native UI does
not raise its own window on such a request yet (YAN-1939), so launching
CrossHook again while the native UI runs reports that it is starting up.

| Status | Meaning                                                             |
| ------ | ------------------------------------------------------------------- |
| 0      | Normal exit, or another CrossHook was running and raised its window |
| 1      | Bootstrap failed, or the running instance could not be activated    |
| 2      | Invalid command line                                                |
| 3      | No window could be opened (no renderer, or no display)              |

## Release profile

The workspace `[profile.release]` (`lto = "fat"`, `codegen-units = 1`,
`strip = true`) applies to every shipped binary. Measured on E1 (i9-14900HX,
32 threads), cold target directory, `cargo build --locked --release -p
crosshook-native` with sources pre-fetched:

| Profile                                   | Tauri build time | `crosshook-native` size |
| ----------------------------------------- | ---------------- | ----------------------- |
| Cargo default (thin-local LTO, 16 CGU)    | 117 s            | 55.3 MB                 |
| Workspace profile (fat LTO, 1 CGU, strip) | 223 s            | 31.6 MB                 |

`crosshook-ui` with the workspace profile: 41.6 MB stripped (target ≤ 45 MB),
11.9 MB with `xz -9` as a bundle-size estimate. The Flatpak bundle (target
≤ 12 MB) is measured once M1-26 packages the binary.

## Theme

At startup `app.rs` registers the embedded fonts, builds the `crosshook_widgets::theme::Theme`
from the options Phase A read with the renderer preference (`bridge/theme_prefs.rs`:
`high_contrast`, `reduced_motion`, `[ui].controller_mode`, `density` and `ui_scale`; `auto`
means off until OS and Steam Deck detection land in M1-46 and M1-41), sets it as a gpui global,
and points GPUI Kit's theme at the same tokens and fonts (`platform/kit_theme.rs`). The root
view calls `Theme::sync_viewport` so Classic's window-size breakpoints apply. Settings changes
take effect at the next start until the Settings page (M3-06) applies them live.

## Commands

```bash
cargo run -p crosshook-ui -- --renderer llvmpipe-gl
cargo run -p crosshook-ui --features gallery -- --gallery   # theme gallery (debug feature)
cargo test -p crosshook-ui
cargo build --release -p crosshook-ui
```
