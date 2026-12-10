# M1 native desktop verification on E1

The target release is **crosshook v0.7.0-alpha.1**. The desktop checks ran on 2026-12-01 on Omarchy (Arch Linux), Hyprland 0.56.2 / Wayland, kernel `7.2.15-4-omarchy`, with an AMD Radeon RX 9070 XT and NVIDIA RTX 5070 Laptop GPU. The attached USB controller was a ZhiXu Gamepad (`0079:181c`).

The M2 (v0.7.0-alpha.2) checks are in [m2-verifications.md](m2-verifications.md); the launch matrix and launch-panel measurements are in [m2-launch-matrix.md](m2-launch-matrix.md). The M3 (v0.7.0-alpha.3) Hero Launch options and launch config panel checks are in [m3-launch-options.md](m3-launch-options.md). The M3 Storage Health, Diagnostic Export and readiness-nag checks are in [m3-storage-and-nags.md](m3-storage-and-nags.md). The M4 Health bench, Health display pass and Collections checks are in [m4-health-and-collections.md](m4-health-and-collections.md). The M4 (v0.7.0-beta.1) Mods panel, configuration history and Hero History checks are in [m4-mods-and-history.md](m4-mods-and-history.md). The M4 launcher export, Manage Launchers and version tracking checks are in [m4-launchers-and-version.md](m4-launchers-and-version.md).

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

On 2026-12-10 the hardware checks ran on E1 (Hyprland, kernel `7.3.6-17-omarchy`) from a debug build:

- **Physical Menu key.** A Dell KB216 keyboard (`413c`) was used. With `card.top-left` focused in the overlay gallery, the Menu key logged `open menu card.top-left` and `focus overlay.1.open`, the first enabled item. Escape logged `close menu 1 Escape` and returned focus to the card. `card.top-right` gave the same result with `overlay.2.open`.
- **Xbox pad B.** An Xbox 360-compatible pad (`045e:028e`) drove `crosshook-ui`. The run used a disposable XDG home with copies of nine profiles. In the Library, Y opened a card's context menu and B closed only that menu; focus stayed on the card and the route stayed on Library. In Hero, B closed only the open overlay and the game page stayed open. A second B returned to the Library grid. Two stacked overlays were not opened on hardware. Unit tests cover that case.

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

## GNOME 51 session (2026-12-01)

Arch's repositories ship GNOME 51, not 50, so these checks ran on GNOME Shell 51.1, Mutter 51.1, `xdg-desktop-portal` 1.22.1 and `xdg-desktop-portal-gnome` 51.0, whose FileChooser is provided by Nautilus 51.1. The Flatpak runtime stays `org.gnome.Platform//50` (glibc 2.42). GNOME ran headless (`gnome-shell --wayland --headless --virtual-monitor 1360x900`) in a private D-Bus session with its own runtime directory and PipeWire, beside the Hyprland desktop, which it did not touch. Input went through Mutter's RemoteDesktop API and screenshots through `org.gnome.Shell.Screenshot`; the chooser's Select and Save buttons were pressed over AT-SPI.

The bundle was built from `258ebc91` with `./scripts/build-flatpak.sh --native-preview --rebuild --strict --install`, installed into a separate `FLATPAK_USER_DIR` with a separate launcher `HOME`. The bundle SHA-256 was `dfb8b57a6ef6c00d98215529d54d40af5df613255e3c633c48a8e88a82ee7f26` and the deployed commit `2649afa7f888fe8485fb58d954627d5869dd449c54e81c4a047f45f9902ecdce`. A probe built in `org.gnome.Sdk//50` drove `crosshook_ui::platform::dialogs::choose` and `platform::links::open_link` inside the sandbox, with fixtures in a fresh `/var/tmp` directory outside the static filesystem grants.

### Native Preview on newer host glibc ([YAN-2664](https://linear.app/itcn/issue/YAN-2664))

| Item                  | Value                                                                                    |
| --------------------- | ---------------------------------------------------------------------------------------- |
| Distro                | Arch Linux (Omarchy), kernel `7.2.15-4-omarchy`                                          |
| Host glibc            | 2.44                                                                                     |
| Flatpak runtime glibc | 2.42 (`org.gnome.Platform//50`)                                                          |
| Display backends      | Hyprland 0.56.2 Wayland on the real display; GNOME Shell 51.1 Wayland (headless session) |

- On the real display, `flatpak run --command=crosshook-ui dev.crosshook.CrossHook` opened a native Wayland window (`xwayland: false`, app ID `dev.crosshook.CrossHook`) at 2688×1620 on the Library. The log recorded `renderer=auto`, the RX 9070 XT RADV adapter, `backend=Vulkan` and `software=false`. SIGTERM closed it cleanly.
- Under GNOME 51 the same command opened the Library window, on the RTX 5070 Laptop GPU with Vulkan and client-side decorations (Mutter does not offer server-side ones).

### Portals ([YAN-2682](https://linear.app/itcn/issue/YAN-2682))

- The FileChooser opened from the sandbox for a file (with the "Windows executables" filter), a directory and a save target with its suggested name. Each dialog was modal to the CrossHook window, so the parent handle reached the portal. [Chooser screenshot](gnome-file-chooser.png).
- All three replies were document-portal paths for the picked items. They pointed at the private session's runtime directory (`…/run/doc/<id>/selected.exe`, `…/dir-pick`, `…/crosshook-e1.json`) instead of `/run/user/1000/doc`, so CrossHook did not classify them as document-portal paths and returned them unchanged. Host-path resolution therefore still needs a full GNOME login with the standard runtime directory. Moving the private runtime directory to `/run/user/1000` inside a user and mount namespace did not work, because the document portal cannot mount its FUSE file system there without root.
- The allowed ProtonDB link went through `OpenURI`; the portal logged `Launching chromium https://www.protondb.com/` and Chromium opened in the session. The refused link showed the "This link cannot be opened" toast and produced no `OpenURI` request. [Toast screenshot](gnome-refused-link.png).
- With `org.freedesktop.impl.portal.FileChooser=none` in the session's `gnome-portals.conf`, the portal exported no FileChooser. The probe showed the "File picker unavailable" toast and the typed-path dialog, and returned the typed host path `/var/tmp/crosshook-e1-gnome.…/selected.exe`. [Fallback screenshot](gnome-typed-path-fallback.png).
- The Background portal granted the request on GNOME (`grant confirmed; watchdog protection active`), the path that Hyprland could not exercise.

The Arch repository packages installed for this run were `gnome-shell` 51.1 and `xdg-desktop-portal-gnome` 51.0 with their dependencies (`gnome-session`, `gnome-settings-daemon`, `mutter`, `libgdm`, `webkitgtk-6.0`, `colord`, `ibus` and others). GDM was not enabled and the default session did not change.

## Single-instance activation ([YAN-1939](https://linear.app/itcn/issue/YAN-1939))

The steps from [#856](https://github.com/yandy-r/crosshook/pull/856) ran on 2026-12-01 with a dual-UI bundle built from `cff6bafe` (`./scripts/build-flatpak.sh --native-preview --rebuild --strict --install`, separate `FLATPAK_USER_DIR`; bundle SHA-256 `047ca1cd34edc58c6215c35ef505f4df50168e387c100fbf10f91fbdc712eee2`). Steps 2, 3 and 5 ran in the headless GNOME Shell 51.1 session described above, with a Zenity dialog as the focused "other" window; the active window was read from AT-SPI before and after each second launch.

| Step                    | First launch   | Second launch  | Result                                                                                      |
| ----------------------- | -------------- | -------------- | ------------------------------------------------------------------------------------------- |
| 2 (GNOME)               | Native Preview | Classic        | One window. Exit 0 in 94 ms: "CrossHook is already running; activated the existing window." |
| 3 (GNOME)               | Classic        | Native Preview | One window. Exit 0 in 65 ms, same message.                                                  |
| 5 (GNOME)               | Native Preview | Native Preview | One window. Exit 0 in 63 ms, same message.                                                  |
| 5 (GNOME)               | Classic        | Classic        | One window. Exit 0 in 84 ms, same message.                                                  |
| 4 (KDE Plasma 6 / KWin) | —              | —              | Not run. Needs a Plasma login.                                                              |

In all four GNOME cases the existing window was not raised: the Zenity dialog stayed active, and GNOME showed a "“CrossHook” is ready" notification instead ([screenshot](gnome-activation-notification.png)). Classic and the Native Preview behave the same, so this is GNOME's focus-stealing prevention for a raise without the launcher's activation token, not a native-only regression. It stays with [YAN-2792](https://linear.app/itcn/issue/YAN-2792) (blocked on gpui exposing a token API).

Step 6 needs both the instance lock and the session bus to be unavailable. `XDG_RUNTIME_DIR=/nonexistent` alone is not enough inside the Flatpak (the sandbox can create that absolute path, so the lock is held), and unsetting `DBUS_SESSION_BUS_ADDRESS` alone is not enough (the bus is still found at `/run/user/<uid>/bus`). With `env -u XDG_RUNTIME_DIR DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus WAYLAND_DISPLAY=/run/user/<uid>/<display> crosshook-ui` the log said "instance lock unavailable" and "session bus unavailable", and the warning appeared at the top of the Library. It appeared again after a restart. Dismiss failed:

- At 1360 px (GNOME) the warning text does not wrap and pushes Dismiss off-screen ([screenshot](gnome-unguarded-warning-1360.png)).
- At 2688 px (Hyprland, real display) Dismiss is visible, but Tab never reaches it, and Shift+Tab then Enter from the search field left the warning in place. A pointer click was not tested.

Both are tracked in [YAN-2793](https://linear.app/itcn/issue/YAN-2793) ([#861](https://github.com/yandy-r/crosshook/issues/861)).

## Outstanding checks

| Issue                                              | Remaining                                                                                                                                                                                                                                                                                                                                     |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [YAN-2697](https://linear.app/itcn/issue/YAN-2697) | Steam's non-Steam game picker, physical ZhiXu navigation in the sandbox, and the Steam Input layout with input access denied. Reverse activation is recorded under Single-instance activation; physical-input checks remain. Xbox, DualSense, gamescope, and the mismatched NVIDIA GL extension scenarios still need their respective setups. |
| [YAN-2711](https://linear.app/itcn/issue/YAN-2711) | Verify the controller focus ring on Steam Deck.                                                                                                                                                                                                                                                                                               |
| [YAN-2682](https://linear.app/itcn/issue/YAN-2682) | Verify document-portal host-path resolution for a file, a directory and a save target in full GNOME 50/51 and Plasma 6 logins with the standard runtime directory, with focus and parent-handle reuse. Steam Deck Game Mode is tracked in [YAN-2493](https://linear.app/itcn/issue/YAN-2493).                                                 |

The Arch repository packages installed for this run were `perf` 7.2.11, `ydotool` 1.0.4, and `xdg-desktop-portal-kde` 6.8.1 with their dependencies.
