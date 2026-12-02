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
- Classic changed the Library to list, and the next Native Preview launch opened in list view. Native Preview changed it to grid, and the next Classic launch opened in grid view. Each change updated `library_view_mode` in the same sandbox settings file.
- Native Preview had the ZhiXu evdev node open. A launch with `--nodevice=input` had no `/dev/input`. Synthetic Tab input still moved focus to Install & Run in that launch.
- With Native Preview focused and no input sent, `perf stat -e context-switches,cpu-clock -p <pid> -- sleep 60` recorded 288 context switches and 10.81 ms of CPU time over 60.007 s.

## Overlay Menu key ([YAN-2663](https://linear.app/itcn/issue/YAN-2663))

The Wayland overlay gallery logged focus on `card.top-left`. A synthetic Menu keysym opened its context menu and focused `overlay.1.open`, the first enabled item. Escape closed the menu and returned focus to the card.

## Crash notice ([YAN-2669](https://linear.app/itcn/issue/YAN-2669))

- The host debug `--crash-test` exited 101. The log and `unacknowledged` marker were mode `0600`. The report recorded `flatpak: no` and `adapter: not selected yet`. The flag panics before the window opens.
- The next start opened the crash notice over the Library. Escape hid it and the notice returned on the following start.
- **Open folder** sent the descriptor-based OpenURI `OpenDirectory` request. Nautilus opened the `crashes` directory. The captured request used an empty parent and carried an activation token.
- **Dismiss** removed the marker and the next start opened the Library without the notice.
- **Copy report** worked both natively and in Flatpak on a private Wayland clipboard in nested KWin. The copied panic reports included the corresponding `flatpak: no` and `flatpak: yes` lines.
- The packaged release returned exit 2 for the debug-only flag. A test driver built in the GNOME SDK invoked the production panic hook inside the isolated Flatpak. It exited 101 before opening the window and wrote a mode-`0600` report with `flatpak: yes`, plus the private marker.
- The same driver created a real Wayland window, then invoked the panic hook from a UI callback and exited 139. The report recorded the RX 9070 XT RADV Vulkan adapter and `flatpak: yes`. The packaged Native Preview showed that report on restart. Escape kept the marker, **Open folder** sent `OpenDirectory` and opened Nautilus at the crash directory, and **Dismiss** removed the marker. The next launch opened the Library without a notice.

## Theme ([YAN-2711](https://linear.app/itcn/issue/YAN-2711))

- A temporary GPUI test window used the production theme mapping and rendered an actual Kit primary button and success, warning, danger and info tags. It showed dark text on the yellow, cyan, pink and light-blue fills. [Kit screenshot](high-contrast-kit.png).
- With `high_contrast = "on"` and `[ui].controller_mode = "on"`, Tab moved focus in the theme gallery. The selected control displayed the 3 px orange accent-strong ring with rounded corners. The configured radius was 6 px. [Focus screenshot](host-gallery-focus.png).
- Resizing the normal app to 1440×900, 1360×900, 960×900, 1000×820 and back to 1440×900 updated the layout. Its 960 px minimum width blocked 900 px. A two-window GPUI probe let the standard theme cross all three boundaries and recorded the values below. While the first window was open, the gallery held at 1000×900 followed its tokens. When the first window closed, the gallery took over and reported padding 20 and minimum touch target 48 at 1000×900, then 14 and 44 at 880×710. [Gallery screenshot](gallery-after-owner-close.png).

| Probe viewport | Page padding | Minimum touch target |
| -------------- | -----------: | -------------------: |
| 1440×900       |           32 |                   48 |
| 1360×900       |           20 |                   48 |
| 900×900        |           16 |                   48 |
| 900×820        |           14 |                   44 |
| 1440×900       |           32 |                   48 |

## Portal coverage ([YAN-2682](https://linear.app/itcn/issue/YAN-2682))

- On Hyprland, the GTK FileChooser opened from the sandbox for a file, a directory, and a save target. The fixture lived outside static filesystem grants. Portal replies carried three `/run/user/1000/doc/…` URLs. The CrossHook bridge resolved them to the original host paths. Each request carried a nonempty Wayland parent handle.
- On nested KWin 6.8.1 with a private session bus, KDE FileChooser opened and returned a document URL for the selected executable. The driver received that document path under the nested session's custom runtime directory. This leaves host-path normalization to verify on a full Plasma login with the standard runtime path. With FileChooser disabled in the private configuration, the Flatpak showed the typed-path dialog and picker-unavailable toast, then returned the host path typed into the dialog.
- The Flatpak sent `OpenURI` for the allowed ProtonDB URL in nested KWin, and the portal launched Chromium. The refused URL showed the application toast and produced no `OpenURI` request in the same trace.

## Outstanding checks

| Issue                                              | Remaining                                                                                                                                                                                                                                                                                |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [YAN-2697](https://linear.app/itcn/issue/YAN-2697) | Steam's non-Steam game picker, physical ZhiXu navigation in the sandbox, and the Steam Input layout with input access denied. Repeat reverse activation after YAN-1939. Xbox, DualSense, gamescope, and the mismatched NVIDIA GL extension scenarios still need their respective setups. |
| [YAN-2663](https://linear.app/itcn/issue/YAN-2663) | Press a physical Menu key on a context-menu target and check first-item focus. Verify top-overlay dismissal with B on an Xbox pad or Steam Deck.                                                                                                                                         |
| [YAN-2711](https://linear.app/itcn/issue/YAN-2711) | Verify the controller focus ring on Steam Deck.                                                                                                                                                                                                                                          |
| [YAN-2682](https://linear.app/itcn/issue/YAN-2682) | Repeat all three chooser types and verify host-path resolution in full GNOME 50 and Plasma 6 sessions, with modality, focus and parent-handle reuse. Steam Deck Game Mode is tracked in [YAN-2493](https://linear.app/itcn/issue/YAN-2493).                                              |

The Arch repository packages installed for this run were `perf` 7.2.11, `ydotool` 1.0.4, and `xdg-desktop-portal-kde` 6.8.1 with their dependencies.
