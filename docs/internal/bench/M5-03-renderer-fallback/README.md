# Renderer fallback matrix (M5-03)

[YAN-866](https://linear.app/itcn/issue/YAN-866) ([#1067](https://github.com/yandy-r/crosshook/issues/1067)) re-runs the parts of the M0-06 GPU matrix ([`../spike-matrix.md`](../spike-matrix.md)) that this machine can reach, against the native UI's automatic renderer choice, crash-loop breaker and fallback toast. The captures ran on 2026-12-04. They check behaviour, not performance, so they are not a new baseline.

## Environment

E1 hardware: AMD Radeon RX 9070 XT (radv, Mesa 26.2.5) driving the displays, plus an RTX 5070 Laptop GPU on the NVIDIA open kernel module 615.78.08. Kernel `7.2.15-4-omarchy`, Omarchy on Hyprland (Wayland), not the Fedora 45/KDE setup of M0-06. The session exports `MESA_VK_DEVICE_SELECT=1002:7550` and `__GLX_VENDOR_LIBRARY_NAME=mesa`.

- **Native** runs used the debug `crosshook-ui` of the branch, with isolated `XDG_CONFIG/DATA/STATE/CACHE_HOME` and a private stand-in `XDG_RUNTIME_DIR`, so markers and data never touched the real session.
- **Flatpak** runs used the branch's `crosshook-ui` built in the GNOME 50 SDK (`scripts/build-native-preview-binary.sh`), started inside the installed `dev.crosshook.CrossHook` sandbox with `flatpak run --command=…` and an isolated launcher `HOME`. `FLATPAK_GL_DRIVERS` was set for one run only, so the installed app and its extensions were not changed.
- Mesa lavapipe (`vulkan-swrast`) was installed from the Arch `extra` repository for the lavapipe rows and removed afterwards.

## Results

| Case                                                                                              | Result                                                                                                                                                                                                                                          |
| ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| AMD/Mesa desktop, `auto` (native)                                                                 | Pass. `reason=it is the preferred GPU path`; radv Vulkan, FIFO (gpui default); marker cleared after 10 s; no toast.                                                                                                                             |
| NVIDIA on Wayland, `auto` with `ZED_DEVICE_ID=0x2d18` (native)                                    | Pass. RTX 5070 Vulkan window with no `WEBKIT_*` or `GDK_BACKEND`; the adapter picker did not stop `auto`; marker cleared.                                                                                                                       |
| NVIDIA EGL on Wayland, explicit `gl` (native, [YAN-2445](https://linear.app/itcn/issue/YAN-2445)) | Pass. The baseline panicked in EGL before a window opened. The fix logged the failed GL attempt and opened a Wayland window on lavapipe (Vulkan), or llvmpipe-GL when the lavapipe manifest was absent. Both adapters reported `software=true`. |
| Flatpak, extension present                                                                        | Pass. Probe: `flatpak gl extensions: default, nvidia-615-78-08`, `issues: none`; radv Vulkan; no toast.                                                                                                                                         |
| Flatpak, NVIDIA extension removed (`FLATPAK_GL_DRIVERS=default`)                                  | Pass. Probe: `issues: the Flatpak NVIDIA GL extension for driver 615.78.08 is not installed`; hybrid system, so `auto` stays on the AMD GPU; toast with the fix (below).                                                                        |
| Simulated crash loop (`CROSSHOOK_TEST_RENDERER_CRASH=auto`, debug)                                | Pass. Run 1 aborted 3 s after its window (`renderer-starting=auto` left). Run 2 stepped down to `gl` (radeonsi) and was healthy. Run 3 stayed on `gl` (session floor); the toast showed once (`renderer-notice=gl:fallback`). No loop.          |
| Crash on the stepped-down level (`CROSSHOOK_TEST_RENDERER_CRASH=gl`)                              | Pass. The `gl` run aborted; the next start ran lavapipe (`llvmpipe (LLVM 23.1.3)`, Vulkan, `software=true`) with the software toast.                                                                                                            |
| Forced renderer (`--renderer software`, `CROSSHOOK_RENDERER=vulkan`)                              | Pass. `reason=you chose it`; both markers cleared; no toast. `software` reads as `lavapipe`.                                                                                                                                                    |
| Toast action                                                                                      | Pass. "Renderer settings" opened Settings → Appearance; "Active renderer" read `Software — lavapipe (CPU Vulkan) (from default), because an earlier start in this session needed the fallback`; no restart banner for the `auto` draft.         |
| Diagnostics                                                                                       | `app/renderer.txt` holds the reason, `crash marker triggered the fallback`, gpui's adapter list and the probe; core `system-info.txt` holds the probe from the user's environment. Covered by unit tests; the export UI was not re-run.         |

![NVIDIA extension missing toast](toast-nvidia-extension-missing.png)

![Software rendering toast](toast-software.png)

![Settings active renderer](settings-active-renderer.png)

## Finding

`lavapipe` hid only the Vulkan drivers. gpui also enumerates GL adapters and ranks a hardware GL adapter (`type=Other`) above any CPU one, so `--renderer lavapipe` ran on radeonsi GL. The mapping now also selects Mesa's EGL vendor and sets `LIBGL_ALWAYS_SOFTWARE=1`; the rerun selected lavapipe.

For YAN-2445, the E1 retest used Hyprland 0.56.2, NVIDIA 615.78.08,
`ZED_DEVICE_ID=0x2d18`, and `__EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/10_nvidia.json`.
The vendor manifest is needed for this test because the compositor runs on
AMD and GPUI's adapter preference alone selected radeonsi GL. The baseline
panicked at `khronos-egl-6.0.0/src/lib.rs:1779` with exit 101. It failed earlier
than the original [KWin surface-format failure](../../spikes/gpui.md#renderer-override).
The fixed build logged the NVIDIA EGL initialization failure and performed
the existing CPU re-exec. Hyprland reported a mapped native Wayland window
for both CPU attempts, and the renderer notice was recorded for each. With
both software driver manifests hidden from the app, it logged each skipped
renderer and exited with status 3.

The retest used a temporary extraction of Arch's signed `vulkan-swrast`
26.2.5-1 package for lavapipe with no system installation. The upstream
report covers the original surface error and the Hyprland reproduction.
[GPUI upstream issue #67846](https://github.com/zed-industries/zed/issues/67846).

## Not covered here

- **llvmpipe-only VM** and **Steam Deck**: no VM image or Deck on this machine. Needs Yandy (follow-up issue).
- **NVIDIA-only Flatpak with the extension removed**: this host always has the AMD GPU, so the lavapipe branch of that rule is covered by unit tests only.
- **`DRI_PRIME=1` on a hybrid laptop**: gpui picks adapters itself (compositor GPU first, then discrete); `ZED_DEVICE_ID` / `[ui].gpu_device` is the supported picker and worked above. `DRI_PRIME` and `WGPU_ADAPTER_NAME` are reported in diagnostics; `WGPU_*` is ignored by gpui. Hybrid-laptop check needs Yandy.
- **Low-power adapter**: gpui ranks the compositor's GPU first and has no power preference knob; FIFO is gpui's default present mode.
