# YAN-2697 hardware run on E1 (2026-12-10)

This run closes the physical-input rows of [YAN-2697](https://linear.app/itcn/issue/YAN-2697) that the [2026-12-01 run](README.md#dual-ui-flatpak-and-gamepad-yan-2697) left open. It also repeats the coexistence checks on the current bundle, now that [YAN-1939](https://linear.app/itcn/issue/YAN-1939), [YAN-839](https://linear.app/itcn/issue/YAN-839) and [YAN-845](https://linear.app/itcn/issue/YAN-845) are done.

## Setup

| Item        | Value                                                                                                                                                          |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Bundle      | `./scripts/build-flatpak.sh --rebuild --strict` from `53a43c3128a4bf9ea8e2a7b4bb8c10908eb0b9b3` (version 0.6.1)                                                |
| Bundle hash | SHA-256 `fae3657f6c2f89432cd96f7c7e8809ba15b8a691e64c1008f87a04acc8ea8a19`; deployed commit `a9226ff40ea1bdfc8d246bd2abea49ce4eb63f1e384e5b25ac43a63483cc4f29` |
| Flatpak     | 1.18.6, `org.gnome.Platform//50`, separate `FLATPAK_USER_DIR` and launcher `HOME` as in [YAN-1569](../bench/E1-hyprland-flatpak-bootstrap/README.md)           |
| Session     | Omarchy, Hyprland 0.57.2 (Wayland), kernel `7.3.6-17-omarchy`, two 3840×2160 monitors                                                                          |
| GPUs        | AMD RX 9070 XT (RADV) and NVIDIA RTX 5070 Laptop, host NVIDIA driver 620.85.02                                                                                 |
| Controller  | ZhiXu controller in Xbox 360 (XInput) mode, USB `045e:028e`, "Microsoft X-Box 360 pad". No DualSense was available.                                            |
| Library     | 500 bench profiles (the `m1` fixture), so held directions had room to repeat                                                                                   |

Timing came from two recorders running side by side. One read the pad's raw evdev node and the other logged every AT-SPI focus change of `crosshook-ui`, both with wall-clock timestamps. Stick values below are the raw evdev value divided by 32767. gilrs applies its own dead zone on top, so they approximate the values the hysteresis code sees.

## Results

| Check                                             | Result                                    | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------- | ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Desktop entries                                   | PASS                                      | The main entry runs the `crosshook-native` shim, which starts `/app/bin/crosshook-ui` (the M5-06 default). The Native Preview entry starts `/app/bin/crosshook-ui`. With `CROSSHOOK_SHIM_TARGET=classic` the main entry starts `/app/bin/crosshook-classic`. Every window reported the Wayland app ID `dev.crosshook.CrossHook`. The `.Classic.desktop` entry is not installed yet, so Classic was started through the shim override and through `--command=crosshook-classic`. |
| Steam non-Steam game picker                       | PASS                                      | **Add a Non-Steam Game** listed both "CrossHook" and "CrossHook (Native Preview)".                                                                                                                                                                                                                                                                                                                                                                                              |
| Instance lock, Classic then Preview               | PARTIAL                                   | The second launch exited 0 in 46–52 ms with "CrossHook is already running; activated the existing window." Classic logged `activated by a second CrossHook launch`. Hyprland 0.57.2 did not raise Classic: a focused decoy terminal kept focus.                                                                                                                                                                                                                                 |
| Instance lock, Preview then Classic               | PARTIAL                                   | The same result through `crosshook-classic` (exit 0, 81 ms) and through the main entry with the Classic override. Preview logged the activation, and the window was not raised.                                                                                                                                                                                                                                                                                                 |
| Library view, Preview to Classic                  | PASS                                      | Preview's list toggle wrote `library_view_mode = "list"`, and Classic opened in list view.                                                                                                                                                                                                                                                                                                                                                                                      |
| Library view, Classic to Preview                  | PASS                                      | Classic's grid toggle wrote `"grid"`, and Preview opened in grid view.                                                                                                                                                                                                                                                                                                                                                                                                          |
| Idle `perf stat`, 60 s                            | PASS                                      | See below: 44 context switches and 2.78 ms of CPU.                                                                                                                                                                                                                                                                                                                                                                                                                              |
| D-pad directions and repeat                       | PASS                                      | See below.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Stick hysteresis                                  | PASS                                      | See below.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| LB/RB zones, LT/RT routes                         | PASS                                      | RB from the Library toolbar went to the content card's Launch, then the sidebar, then back to the toolbar; LB cycled the same three zones in reverse. RT went Library, Install & Run, Health, Host Tools; LT went back through Health and Install & Run to Library.                                                                                                                                                                                                             |
| A / B                                             | PASS                                      | A on a card opened the game page (Overview tab). B returned to the Library with focus restored on the same card. B with no overlay open went back through the route history.                                                                                                                                                                                                                                                                                                    |
| Release and blur cancellation                     | PASS                                      | See below.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Gamescope window activation                       | PASS                                      | See below.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Device access denied, Steam Input keyboard layout | CrossHook PASS, Steam not verifiable here | See below.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Mismatched NVIDIA GL extension                    | PASS                                      | See below.                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| Xbox and DualSense                                | Xbox only                                 | No DualSense was available on E1.                                                                                                                                                                                                                                                                                                                                                                                                                                               |

### Instance activation on Hyprland 0.57.2

On Hyprland 0.56.2 (2026-12-01), the second launch raised Classic. On 0.57.2, with `misc:focus_on_activate = true`, neither UI was raised in any of the three cases, although both received the activation call. GNOME behaved the same way in the YAN-1939 run, where the cause was a raise without the launcher's activation token. Hyprland 0.57 now seems to need that token as well. Forwarding the token is [YAN-2792](https://linear.app/itcn/issue/YAN-2792).

### Idle wakeups

Native Preview ran focused on the Library with nothing held. It had the pad (`/dev/input/event10`) and the keyboard's joystick node open.

| Counter                                           | Value over 60.008 s  |
| ------------------------------------------------- | -------------------- |
| `context-switches` (all threads, kernel included) | 44 (0.73 per second) |
| `cpu-clock`                                       | 2.78 ms              |
| `cpu-migrations`                                  | 36                   |
| Threads                                           | 57 before and after  |

The command was `sudo perf stat -e context-switches,cpu-clock,cpu-migrations,sched:sched_wakeup,sched:sched_switch -p <pid> -- sleep 60`. As a normal user with `perf_event_paranoid = 2` only user-space events count, so `context-switches:u` read 0, which is not a useful result. The 2026-12-01 run recorded 288 context switches.

### D-pad

| Measure                           | Value                                                           |
| --------------------------------- | --------------------------------------------------------------- |
| Press to first focus move         | 12 ms                                                           |
| First repeat after the first move | 412.7 ms                                                        |
| Later repeats                     | 112–133 ms, mean about 119 ms (13 intervals)                    |
| After release                     | The last move came 96 ms before the release, and none followed. |

Single taps moved one step each: Down ×3 through the sidebar, Right ×3 across the Library toolbar.

### Stick hysteresis

- **Start:** focus moved when the raw stick crossed 0.500–0.527 (three separate starts).
- **Band:** with the stick held between 0.40 and 0.50, moves kept repeating every 120 ms (for example X −0.29 to −0.45 with Y 0.43–0.48).
- **Dither:** a slow release that dithered between 0.398 and 0.402 for 100 ms produced no move and no restart.
- **Stop:** repeats stopped once the stick fell below 0.40. In two of three releases one more move came 8–12 ms after the raw value crossed 0.40, at the time the next repeat was due. That is within the 12 ms press-to-move latency measured above, so the release event and that repeat timer arrived together.
- **Diagonal:** a down-right diagonal started as Right (X 0.508, Y 0.512). It switched to Down only when Y led by more than 0.1 (X 0.516, Y 0.625). The switch fired at once and the new direction waited 413 ms before repeating, as a new hold does.

### Release and blur

A script moved Hyprland focus to a decoy terminal 1.0 s into a held D-pad Down:

- The blur was dispatched at +1.002 s and the decoy was active at +1.012 s.
- The last CrossHook focus move came 5 ms _before_ the dispatch. While Down was held for another 2.56 s, CrossHook made no moves.
- After the window was clicked again, a new hold repeated normally (406 ms, then about 120 ms) and stopped on release.

### Gamescope

`gamescope -W 1920 -H 1080 -- flatpak run … --socket=x11 --command=crosshook-ui` (gamescope 3.17.0, nested in Hyprland) opened Native Preview through gpui's X11 backend on gamescope's Xwayland. The session resolved a 1920×1080 display, and the renderer was RADV Vulkan. With the gamescope window focused:

- D-pad taps moved focus 12–20 ms after each press.
- A held Down repeated at 399 ms, then about every 117 ms.
- RB and LB changed zones.
- A opened the game page and B returned to the card.

Window activation therefore reaches the Gamepad entity under gamescope.

### Device access denied, Steam Input keyboard layout

A non-Steam shortcut started Native Preview from the test install with `--nodevice=input`. CrossHook logged `gamepad input unavailable; keyboard navigation is available category="device backend unavailable"` and opened normally, which is the intended degraded path.

The Steam Input part did not work on this desktop, so it is not verified:

- **Wayland window.** With the shortcut set to `controller_xbox360_wasd.vdf`, Steam's controller log activated config 413080 (the Desktop Configuration) instead of the shortcut's layout. No Steam virtual device appeared, and no input reached CrossHook.
- **X11 window.** Started with `--nosocket=wayland --socket=x11`, so the window was on Xwayland. Steam now adopted the shortcut's binding (app `4154893909`), but still no key reached CrossHook and no virtual device appeared.

Steam on a Wayland desktop finds a game's window, and sends layout keys, through X11. On Hyprland that did not deliver here, so this check moves to the Steam Deck Game Mode run in [YAN-2493](https://linear.app/itcn/issue/YAN-2493). Keyboard navigation with the device denied had already been shown on 2026-12-01.

### Mismatched NVIDIA GL extension

`org.freedesktop.Platform.GL.nvidia-615-78-08` was installed in the separate Flatpak directory. The host driver is 620.85.02. Every run used `FLATPAK_GL_DRIVERS=nvidia-615-78-08:default` and `[ui] gpu_device = "0x2d18"` (the NVIDIA GPU).

- **Mismatch detected.** CrossHook logged `the Flatpak NVIDIA GL extension (nvidia-615-78-08) does not match driver 620.85.02` and did not select the NVIDIA GPU. With the AMD GPU available it used RADV Vulkan. With the AMD Vulkan driver hidden (`VK_LOADER_DRIVERS_DISABLE=radeon_icd.x86_64.json`) it used AMD radeonsi over GL. Neither start crashed. On 2026-12-08, with only the NVIDIA extension mounted, the first start panicked in `khronos-egl` ([YAN-906](https://linear.app/itcn/issue/YAN-906) hardware run); with the default extension mounted as well, that panic does not happen.
- **CPU fallback.** With the mismatched extension and `--nodevice=dri`, gpui listed only llvmpipe and selected lavapipe: `window opened … adapter="llvmpipe (LLVM 21.1.8, 256 bits)" backend=Vulkan software=true`. The Library drew correctly ([screenshot](yan-2697-cpu-fallback.png)).
- **Manifests in the sandbox.** `/usr/lib/x86_64-linux-gnu/GL/default/vulkan/icd.d/lvp_icd.x86_64.json` points to `/usr/lib/x86_64-linux-gnu/GL/default/lib/libvulkan_lvp.so`. `/usr/lib/x86_64-linux-gnu/GL/default/glvnd/egl_vendor.d/50_mesa.json` names `libEGL_mesa.so.0`. The NVIDIA extension's `nvidia_icd.json` and `10_nvidia.json` are under `GL/nvidia-615-78-08/`.

A machine whose only GPU is a mismatched NVIDIA card was not available, so CPU fallback was forced by removing the DRI device. It was not reached through a failed NVIDIA adapter.

## Problems found

- **Held directions ping-pong at a zone edge.** A held Down at the last grid row flipped between the last card and **Show console** on every repeat, 20 times in 2.4 s. Up from the Library toolbar moved focus down to the first card. Filed as [YAN-3388](https://linear.app/itcn/issue/YAN-3388) ([#1369](https://github.com/yandy-r/crosshook/issues/1369)).
- **Shutdown panic.** Closing Native Preview about 2.5 s after start, while the Library's cover-art requests were still running, wrote three `A Tokio 1.x context was found, but it is being shutdown` crash reports, and the next start showed the crash notice. Three later closes after the requests had finished were clean. This is [YAN-3363](https://linear.app/itcn/issue/YAN-3363) ([#1363](https://github.com/yandy-r/crosshook/issues/1363)).
- **No raise on Hyprland 0.57.2.** See [Instance activation](#instance-activation-on-hyprland-0572) ([YAN-2792](https://linear.app/itcn/issue/YAN-2792)).

## Still open

- DualSense: no pad was available.
- Steam Input keyboard layout with device access denied: moved to [YAN-2493](https://linear.app/itcn/issue/YAN-2493).
- Raising the existing window on Hyprland 0.57 and GNOME: [YAN-2792](https://linear.app/itcn/issue/YAN-2792).
- GNOME and KDE launcher grouping: [YAN-2665](https://linear.app/itcn/issue/YAN-2665).

## Cleanup

The run removed the `renderer-notice` marker it had created in the real `$XDG_RUNTIME_DIR/app/dev.crosshook.CrossHook/crosshook/`, plus the empty directories it created there. It turned AT-SPI back off and stopped its private `ydotoold`. The non-Steam shortcut `steam-nodevice.sh` is still in Steam until it is removed by hand.
