# M1 native desktop verification on E1

The target release is **crosshook v0.7.0-alpha.1**. The desktop checks ran on 2026-12-01 on Omarchy (Arch Linux), Hyprland 0.56.2 / Wayland, kernel `7.2.15-4-omarchy`, with an AMD Radeon RX 9070 XT and NVIDIA RTX 5070 Laptop GPU. The attached USB controller was a ZhiXu Gamepad (`0079:181c`).

The dual-UI bundle was built with `./scripts/build-flatpak.sh --rebuild --strict` from `7206721733b22d5c70d81ea444b40cb76e637816`. Flatpak 1.18.4 ran it on `org.gnome.Platform//50`. The deployed commit was `388b708037532296f1865be88fae49cc49d448e6b2a19c225043cbac5dff7365` and the bundle SHA-256 was `87ee831214d2f0a68d48b5615d15ee3e6c32638f30f0cded6c882886447ae133`. The test used a separate `FLATPAK_USER_DIR` and launcher `HOME`, following [YAN-1569](../bench/E1-hyprland-flatpak-bootstrap/README.md). Host tests also used a temporary home and XDG stores.

## Dev launchers ([YAN-2694](https://linear.app/itcn/issue/YAN-2694))

| Command                                          | Result                                                                                                                                                                                                                                                                                 |
| ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `./scripts/dev-native.sh --native`               | CrossHook opened on Wayland. The log recorded `renderer=auto`, RX 9070 XT RADV, `backend=Vulkan`, and `software=false`.                                                                                                                                                                |
| `./scripts/dev-native.sh --native --renderer gl` | CrossHook opened on Wayland. The log recorded `renderer=gl`, RX 9070 XT radeonsi, `backend=Gl`, and `software=false`.                                                                                                                                                                  |
| `./scripts/dev-native.sh`                        | npm 12.2.3 consumed `--config` and stopped with `EUNKNOWNCONFIG` on both attempts. After adding the argument separator, Vite served the configured loopback URL and the Classic WebView rendered the Library on Wayland. Classic logged `disabled_for_nvidia` with the override unset. |

Both Classic launch attempts use the same argument forwarding function. The X11 retry keeps the shell's exit trap so it removes the temporary Tauri config. The X11 retry and cleanup were exercised with stubs.

## Dual-UI Flatpak and gamepad ([YAN-2697](https://linear.app/itcn/issue/YAN-2697))

- Launching each exported desktop entry with `gio launch` opened `/app/bin/crosshook-native` and `/app/bin/crosshook-ui`, respectively. Both Wayland windows reported `dev.crosshook.CrossHook` as their application ID.
- With Classic running and a disposable terminal focused, launching Native Preview restored focus to Classic and left one CrossHook window. With Native Preview running first, the lock also left one window, but the second launch did not raise Preview. Native Preview lacks the activation handler tracked in [YAN-1939](https://linear.app/itcn/issue/YAN-1939).
- The ZhiXu evdev node was visible inside the normal sandbox. A launch with `--nodevice=input` had no `/dev/input`. This checks device visibility.

## Crash notice ([YAN-2669](https://linear.app/itcn/issue/YAN-2669))

- The host debug `--crash-test` exited 101. The log and `unacknowledged` marker were mode `0600`. The report recorded `flatpak: no` and `adapter: not selected yet`. The flag panics before the window opens.
- The next start opened the crash notice over the Library. Escape hid it and the notice returned on the following start.
- **Open folder** sent the descriptor-based OpenURI `OpenDirectory` request. Nautilus opened the `crashes` directory. The captured request used an empty parent and carried an activation token.
- **Dismiss** removed the marker and the next start opened the Library without the notice.
- The packaged release returned exit 2 for the debug-only flag. As a headless preflight, a test driver built in the GNOME SDK invoked the production panic hook inside the isolated Flatpak. It exited 101 and wrote a mode-`0600` report with `flatpak: yes`, plus the private marker. The adapter was still unset because the preflight panicked before creating a window.

## Theme ([YAN-2711](https://linear.app/itcn/issue/YAN-2711))

- A temporary GPUI test window used the production theme mapping and rendered an actual Kit primary button and success, warning, danger and info tags. It showed dark text on the yellow, cyan, pink and light-blue fills. [Kit screenshot](high-contrast-kit.png).
- With `high_contrast = "on"` and `[ui].controller_mode = "on"`, Tab moved focus in the theme gallery. The selected control displayed the 3 px orange accent-strong ring with rounded corners. The configured radius was 6 px. [Focus screenshot](host-gallery-focus.png).
- Resizing the normal app to 1440×900, 1360×900, 960×900, 1000×820 and back to 1440×900 updated the layout. Its 960 px minimum width blocked 900 px. A two-window GPUI probe let the standard theme cross all three boundaries and recorded the values below. After closing its first window, the gallery stayed open and rendered at 880×710. [Gallery screenshot](gallery-after-owner-close.png).

| Probe viewport | Page padding | Minimum touch target |
| -------------- | -----------: | -------------------: |
| 1440×900       |           32 |                   48 |
| 1360×900       |           20 |                   48 |
| 900×900        |           16 |                   48 |
| 900×820        |           14 |                   44 |
| 1440×900       |           32 |                   48 |

## Portal coverage ([YAN-2682](https://linear.app/itcn/issue/YAN-2682))

The host session used the GTK FileChooser backend. A nested KWin 6.8.1 session with a private D-Bus session started on the same desktop. Its portal frontend loaded the KDE configuration, and D-Bus exposed FileChooser and OpenURI. Picking a file through KDE's dialog still needs verification.

## Outstanding checks

| Issue                                              | Remaining                                                                                                                                                                                                                                                                                                                                                       |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [YAN-2697](https://linear.app/itcn/issue/YAN-2697) | Library view round-trip, Steam's non-Steam game picker, ZhiXu navigation in the sandbox, the Steam Input layout with input access denied, and a numeric 60-second idle sample. Repeat reverse activation after YAN-1939. Xbox, DualSense, gamescope, and the mismatched NVIDIA GL extension scenarios still need their respective setups.                       |
| [YAN-2669](https://linear.app/itcn/issue/YAN-2669) | Copy report on an isolated Wayland clipboard. On the desktop Flatpak, observe a post-window panic with a recorded adapter and verify the restart notice, Copy report, Open folder, and Dismiss.                                                                                                                                                                 |
| [YAN-2663](https://linear.app/itcn/issue/YAN-2663) | Press a physical Menu key on a context-menu target and check first-item focus. Verify top-overlay dismissal with B on an Xbox pad or Steam Deck.                                                                                                                                                                                                                |
| [YAN-2711](https://linear.app/itcn/issue/YAN-2711) | Verify the controller focus ring on Steam Deck. The two-window E1 probe recorded the first window's breakpoints and a live gallery after it closed. A second-window token reading would confirm takeover directly.                                                                                                                                              |
| [YAN-2682](https://linear.app/itcn/issue/YAN-2682) | Exercise file, directory and save selections outside static sandbox permissions on E1. Check allowed and refused links and typed fallback with FileChooser disabled. Keep the GNOME 50 and full Plasma 6 checks open, including modality, focus and parent-handle reuse. Steam Deck Game Mode is tracked in [YAN-2493](https://linear.app/itcn/issue/YAN-2493). |

The Arch repository packages installed for this run were `perf` 7.2.11, `ydotool` 1.0.4, and `xdg-desktop-portal-kde` 6.8.1 with their dependencies.
