# B on E1, Hyprland session (YAN-2464 re-check)

These are Classic checks from 2026-12-01/02, for [YAN-2464](https://linear.app/itcn/issue/YAN-2464) ([#823](https://github.com/yandy-r/crosshook/issues/823)). They cover the interactive M0-08 checks (native WebKitGTK scrolling and the NVIDIA DMA-BUF policy) on current `main`, plus the metrics this desktop can capture without KWin. They are not a new baseline. The M0-06 baseline stays in [`../E1/`](../E1/README.md) and [`../E1-flatpak/`](../E1-flatpak/README.md).

## Environment

E1 hardware with the RTX 5070 Laptop GPU, NVIDIA 615.78.08, kernel `7.2.15-4-omarchy`, governor `powersave`. The desktop is Omarchy on Hyprland 0.56.2 (`input:natural_scroll` on), not the Fedora 45/KDE setup of M0-06. Host WebKitGTK is 2.54.1. Every window opened on HDMI-A-1, which NVIDIA scans out, at 3840×2160 and 60 Hz (the focused output at the time); the 180 Hz DP-3 output was not used.

| Build   | Source                                                     | sha256 (prefix)    |
| ------- | ---------------------------------------------------------- | ------------------ |
| Native  | `main` at `72067217`, release binary                       | `dd97d1b510b4eda4` |
| Flatpak | Same tree, `./scripts/build-flatpak.sh --rebuild --strict` | `c55331257af8575d` |

The bundle ran from a separate Flatpak user installation (`FLATPAK_USER_DIR`, a reflink copy of the user installation with GNOME Platform 50) and an isolated launcher `HOME`. The host's installed CrossHook and its data were not touched. Every launch used a fresh isolated tree with the seed-42 fixtures (500 profiles).

## DMA-BUF policy (Flatpak and native)

| Build   | Launch                                               | stderr and `crosshook.log`                                                            | Render                                                |
| ------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------- | ----------------------------------------------------- |
| Flatpak | default                                              | `WebKit DMA-BUF renderer policy applied decision=disabled_for_nvidia nvidia_gpu=true` | Library rendered (render check mean grey 24.5, not 0) |
| Flatpak | `flatpak run --env=WEBKIT_DISABLE_DMABUF_RENDERER=0` | `WebKit DMA-BUF renderer policy applied decision=user_override nvidia_gpu=true`       | Library rendered (mean grey 39.5)                     |
| Native  | default                                              | `decision=disabled_for_nvidia nvidia_gpu=true`                                        | Library rendered                                      |
| Native  | `WEBKIT_DISABLE_DMABUF_RENDERER=0`                   | `decision=user_override nvidia_gpu=true`                                              | Library rendered                                      |

No blank window in any case. With DMA-BUF on, NVIDIA 615.78.08 also rendered, so this driver does not show the blank-screen failure the policy guards against; the policy is unchanged.

## Native scroll

A small uinput pointer ([`scroll-check/uin.py`](scroll-check/uin.py)) sent real wheel notches through Hyprland's libinput, and [`scroll-check/scrollcheck.py`](scroll-check/scrollcheck.py) (frames go to `$SCROLLCHECK_OUT`, default `~/.cache/crosshook-scrollcheck`) compared `grim` frames of the window. For each view it records: whether each of 3 single notches moved the content, how long frames kept changing after a 10-notch burst (an upper bound: frames are grabbed about every 50 ms, and the grab loop starts after the last notch), whether 30 more notches at the scroll end changed anything (scroll chaining) and whether the page header changed between the top and the end. Overlay scrollbar strips are masked out. Raw results: [`scroll-check/results.json`](scroll-check/results.json).

| View                                     | Native: notches move / settle / chaining    | Flatpak: notches move / settle / chaining |
| ---------------------------------------- | ------------------------------------------- | ----------------------------------------- |
| Library grid                             | 3 of 3 / ≤ 147 ms / none                    | 3 of 3 / ≤ 249 ms / none                  |
| Console drawer (50,000-line replay)      | 3 of 3 / ≤ 512 ms / none                    | 3 of 3 / ≤ 439 ms / none                  |
| Hero Detail, pointer over the tab panel  | **0 of 3**                                  | **0 of 3** (two separate launches)        |
| Same, `WEBKIT_DISABLE_DMABUF_RENDERER=0` | 2 of 3 (third at the end) / ≤ 110 ms / none | 3 of 3 / ≤ 132 ms / none                  |

Library and the Console drawer pass: every notch scrolls, scrolling stops within a few frames of WebKit's own smooth-scroll animation (no JS momentum), and wheeling past the end moves nothing behind them. The console header read 50,000 lines after the replay.

**Hero Detail fails with the default NVIDIA policy.** With DMA-BUF off, the wheel over the Overview panel does not scroll the page in either build. It does scroll when the pointer is over the header, the portrait or the page's scrollbar strip, and once scrolled down the panel cannot scroll it back up. With DMA-BUF on, the same steps scroll normally. The likely cause is the nested scroll containers (`.crosshook-hero-detail__body` and the tab panel's `crosshook-subtab-content__inner--scroll`, both `overscroll-behavior: contain`). Tracked in [YAN-2776](https://linear.app/itcn/issue/YAN-2776).

## Metrics (CSV mode)

G4, G5, G8 and G9 drive input through KWin and do not run under Hyprland; their latest E1 values are the KWin DRM re-check in [`../E1-kwin/`](../E1-kwin/README.md). G1 was not re-run: it needs a system-wide page-cache drop as root on a shared machine. G2 and G3 ran in CSV mode (no presentation shim), under the exclusive build lock, with no other build or capture running.

| Metric                                        | Native (this run)  | Flatpak (this run) | M0-06 native      | M0-06 Flatpak |
| --------------------------------------------- | ------------------ | ------------------ | ----------------- | ------------- |
| G2 warm READY p50 / p95 (ms, n=10)            | 743.7 / 751.8      | 1036.5 / 1103.0    | 970 / 996         | 1029 / 1066   |
| G3 idle PSS / USS (MB, 600 s, median)         | 535.2 / 437.4      | 629.3 / 486.5      | 390 / 296         | 482 / 368     |
| G10 stripped binary / bundle / installed (MB) | 30.5 / 18.7 / 62.6 | (same bundle)      | 36.8 / 9.1 / 37.0 | —             |

Files: [`G2.csv`](G2.csv), [`G3.csv`](G3.csv), [`G10.csv`](G10.csv); Flatpak in [`../E1-hyprland-flatpak/`](../E1-hyprland-flatpak/).

- **G2** native READY is 23 % lower than M0-06; it is a different compositor and collector mode (M0-06 used `--collect presentation`), so this is not attributed to code.
- **G3** idle PSS is 145 MB (native) and 147 MB (Flatpak) higher than M0-06. Here the window was 2688×1620 on a 60 Hz output at scale 1 under Hyprland; M0-06 ran under KWin on a 180 Hz output at scale 1.05, with WebKitGTK 2.54.3 instead of 2.54.1. The difference is not isolated; the M0 gate (≤ 120 MB) is not met either way.
- **G10**: the stripped Classic binary is 6.3 MB smaller than at M0-06. The bundle and installed size roughly doubled because every bundle now also ships Native Preview (`crosshook-ui`). The runtime delta is 0 because GNOME 50 was already installed.
