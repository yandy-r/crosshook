# Flatpak bootstrap check and READY delta on E1 (Hyprland)

[YAN-1569](https://linear.app/itcn/issue/YAN-1569) ([#732](https://github.com/yandy-r/crosshook/issues/732)) runs the Flatpak paths that [YAN-781](https://linear.app/itcn/issue/YAN-781) ([#531](https://github.com/yandy-r/crosshook/pull/531)) moved into `crosshook_app::bootstrap` but only tested natively. The captures ran on 2026-12-01. They are not a new baseline. The M0-06 baseline stays in [`../B/E1-flatpak/`](../B/E1-flatpak/README.md).

## Environment

E1 hardware with the RTX 5070 Laptop GPU, NVIDIA 615.78.08, kernel `7.2.15-4-omarchy`, governor `powersave`. The desktop is Omarchy on Hyprland 0.56.2, not the Fedora 45/KDE setup of M0-06, so these rows compare only with each other. The window was on DP-3 at 3840×2160 and 180.06 Hz. Flatpak 1.18.4 ran the apps on `org.gnome.Platform//50`.

Both bundles were built with `./scripts/build-flatpak.sh --rebuild --strict`:

| Label | Source                                                                                       | Bundle sha256 (prefix) |
| ----- | -------------------------------------------------------------------------------------------- | ---------------------- |
| A     | `v0.6.1` (`948a415d`), before the bootstrap move                                             | `ab2c1e49`             |
| main  | `0ba6659c` plus the fatal-dialog fix ([#739](https://github.com/yandy-r/crosshook/pull/739)) | `e2f9e058`             |

Both ran from a separate Flatpak user installation (`FLATPAK_USER_DIR`) and an isolated launcher `HOME`, so neither the host's installed CrossHook nor its data was touched.

## READY delta (G2)

G2 is the warm start to `READY` with an empty fixture tree, 10 iterations per run in CSV mode (`--flatpak --branch master`). Two runs per build alternated main, A, main, A. G1 was not run: it needs a system-wide page-cache drop as root, which is unsafe on this shared machine.

| Build | Runs                                                           | n   | p50 ms | p95 ms | Max ms |
| ----- | -------------------------------------------------------------- | --- | ------ | ------ | ------ |
| A     | [`A-G2-r1`](A-G2-r1.csv), [`A-G2-r2`](A-G2-r2.csv)             | 20  | 594.8  | 690.1  | 712.6  |
| main  | [`main-G2-r1`](main-G2-r1.csv), [`main-G2-r2`](main-G2-r2.csv) | 20  | 581.1  | 663.9  | 1369.5 |

The pooled p50 is 13.7 ms (2.3 %) lower on main. That is within the spread between runs (A p50 was 594.8 ms in one run and 628.4 ms in the other), so it shows no regression, not a measured gain. The one slow main sample (1369.5 ms) is the first iteration of the first main run and did not recur; its cause was not isolated. The `meta.json` `commit` names the runner's tree, not the app, for both builds.

## Bootstrap checks

Each case ran on a fresh, isolated per-app tree.

| Check                                            | Result                                                                                                                                                                                                                                                         |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| First run with a host config to import           | Pass. `CrossHook: imported host config into sandbox`; the config tree and the `launchers` subtree were copied. The toast read "Imported your existing CrossHook data (2 items)".                                                                               |
| Second run of the same tree                      | Pass. No import and no toast.                                                                                                                                                                                                                                  |
| First run with no host config                    | Pass. No import and no toast; onboarding opened.                                                                                                                                                                                                               |
| Host-XDG opt-in (`CROSSHOOK_FLATPAK_HOST_XDG=1`) | Pass. `flatpak host-XDG shared mode (opt-in)`; the stores used the host `~/.config/crosshook` and `~/.local/share/crosshook`, and the per-app `config` and `data` stayed empty.                                                                                |
| Background portal                                | Expected state for this desktop: `unavailable`. Hyprland's portal has no Background backend, so `RequestBackground` failed with `UnknownMethod: No such interface "org.freedesktop.portal.Background"` and startup went on. The grant path is not tested here. |
| Fatal dialog (per-app `config` set to `0555`)    | The dialog "CrossHook could not start" showed in the sandbox with the settings-store error. Closing it exited **0** before this change and exits **1** after it. Left open, the watchdog exited 1 after 300.7 s.                                               |

## Finding

Dismissing the fatal dialog exited 0. Tauri 2.11.2 turns `AppHandle::exit(1)` into a plain `ControlFlow::Exit`, and `App::run` then ends the process with status 0, so only the five-minute watchdog produced the documented status 1. `src-tauri/src/fatal.rs` now runs the dialog app with `run_return` and always exits 1. A `MockRuntime` unit test covers it.

## Not covered here

- The Background portal grant (`available`) needs a desktop whose portal has a Background backend, such as KDE or GNOME. It moves to the Steam Deck Desktop Mode run in [YAN-2493](https://linear.app/itcn/issue/YAN-2493).
- The fatal dialog in Steam Game Mode on the Deck also moves to YAN-2493.
- The dialog's OK button was not pressed: synthetic key input did not reach the GTK dialog, so it was closed through the compositor. Both go through the same dialog callback.
