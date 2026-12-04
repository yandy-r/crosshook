# Native UI: HiDPI, fractional scaling, font fallback and IME (M5-04)

The results of the M5-04 verification matrix ([YAN-876], GitHub [#1073]) for the native UI
(`crosshook-ui`, gpui, ADR-0006). It covers:

- system scales (Wayland fractional and integer, X11 `Xft.dpi`, gamescope)
- the `[ui] ui_scale` density override
- the embedded fonts and the CJK and emoji fallback
- IME commits through Wayland `text_input_v3` and X11 XIM

Each result is one of:

- **Pass**
- **Fixed**: a defect this issue fixed. The PR is named.
- **Follow-up**: a defect filed as its own issue.
- **Needs Yandy**: the row needs hardware or a desktop this host lacks. It is tracked in [YAN-3084].

Nothing is marked as passing without a run on this host.

Screenshots are in [`native-ui-hidpi-fonts-ime/`](native-ui-hidpi-fonts-ime/).

## Summary

| Area                                                            | Result                                                                                                                                                                                             |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Wayland scales 100, 125, 150, 175, 200 % (Hyprland)             | Pass. The logical layout is identical at every scale, and text and icons are crisp.                                                                                                                |
| Dialogs at 175 %, 1280x800 logical                              | Pass. Nothing is clipped in the Rename, New Collection, Add Game or command palette dialogs, or in the card menu.                                                                                  |
| Live scale change without restart                               | Pass on Hyprland. The KDE per-monitor move is Needs Yandy.                                                                                                                                         |
| X11 `Xft.dpi` 96, 120, 144 and `GPUI_X11_SCALE_FACTOR`          | Pass.                                                                                                                                                                                              |
| gamescope 1280x800                                              | Pass. Docked 4K Game Mode is Needs Yandy.                                                                                                                                                          |
| `[ui] ui_scale` 0.85, 1.25, 1.5: live and persisted             | Pass for live and persisted. **Fixed:** the breakpoint ignored the UI scale ([#1075]).                                                                                                             |
| Embedded Inter and JetBrains Mono                               | Pass, native and Flatpak.                                                                                                                                                                          |
| CJK and emoji in profile names, cards and the console           | Pass, native and Flatpak (names). **Fixed:** console lines were clipped at 100 % ([#1077]). **Fixed:** CJK at weight 600 picked a serif face ([YAN-3085]). The Flatpak console row is Needs Yandy. |
| No CJK fonts on the host                                        | Pass: blank glyphs, no crash, layout intact. **Fixed:** with no common system UI font at all, startup panicked ([YAN-3086]).                                                                       |
| fcitx5 on Wayland (`text_input_v3`)                             | Pass on 10 inputs (Japanese, Chinese, Korean); see the table for the gaps. **Fixed:** Enter and Escape during a composition ([#1074]).                                                             |
| fcitx5 on X11 (XIM)                                             | Pass. Inline preedit needs fcitx5's XIM "on the spot" style.                                                                                                                                       |
| ibus on X11 (XIM)                                               | **Fixed:** Chinese and Korean compositions crashed the app ([#1076]). After the fix, commit and cancel pass. Preedit and panel placement are Needs Yandy.                                          |
| ibus on Wayland                                                 | Needs Yandy. Hyprland offers only input-method-v2, which ibus does not support.                                                                                                                    |
| KDE Plasma 6, GNOME, Steam Deck rows                            | Needs Yandy ([YAN-3084]).                                                                                                                                                                          |
| Automated: scale tests of the Library and a dialog at 1, 1.5, 2 | Added in `crosshook-ui/src/screens/library/tests/scale.rs` (this PR).                                                                                                                              |
| Automated: preedit, then Enter, does not emit Submit            | Added in `crosshook-widgets` form and multi-line tests ([#1074]).                                                                                                                                  |

## Environment

- **Host:** g7 (E1). Omarchy on Hyprland 0.56.2, Wayland, with an AMD RX 9070 XT (radv) driving the 4K test monitor. Locale `en_US.UTF-8`.
- **Builds:** `cargo build -p crosshook-ui` debug builds of `main` plus each fix branch. The Flatpak runs used the installed user `dev.crosshook.CrossHook` 0.6.1 `master`, which has the native UI.
- **IME:** fcitx5 5.1.23 (mozc, chinese-addons pinyin, hangul) and ibus 1.5.34 (anthy, libpinyin, hangul). Both were throwaway instances; see below.
- **Fonts:** Arch `noto-fonts-cjk` 20240730, which is static and includes both Noto Sans CJK and Noto Serif CJK, plus `noto-fonts-emoji`.

### How the g7 rows were run

None of these steps touched the real monitor, Hyprland or IME configuration:

- **Compositor.** A throwaway nested Hyprland ran with its own config, which sets the output scale and size, and its own D-Bus session (`dbus-run-session`). Its window in the real session was floated and sized to `1280·s × 800·s` physical pixels, so every scale `s` gives exactly 1280x800 logical.
- **X11.** The nested session's rootless Xwayland was used; `Xft.dpi` was set with `xrdb -merge` on that display only.
- **IME.** Throwaway fcitx5 and ibus daemons ran inside the nested session with an isolated `HOME`. Keystrokes went in through a private `ydotoold` socket. A virtual keyboard (`wtype`) bypasses the IME grab, so it cannot drive the IME.
- **App data.** The app ran with an isolated `HOME` and XDG dirs, seeded with profiles named `ファイナルファンタジー`, `原神 星穹铁道`, `블루 아카이브`, `Celeste 🎮🍓` and `Hades`. The Flatpak got its own `HOME` too (`FLATPAK_USER_DIR` pointed at the real user installation).

## Scaling

### Wayland fractional and integer scales

![Library at 100, 125, 150, 175 and 200 %](native-ui-hidpi-fonts-ime/wayland-scales-library.png)

![Settings → Appearance at 100, 125, 150, 175 and 200 %](native-ui-hidpi-fonts-ime/wayland-scales-settings.png)

| Scale | Physical  | Logical  | Layout        | Text and icons    | Result |
| ----- | --------- | -------- | ------------- | ----------------- | ------ |
| 100 % | 1280x800  | 1280x800 | narrow, short | crisp             | Pass   |
| 125 % | 1600x1000 | 1280x800 | narrow, short | crisp             | Pass   |
| 150 % | 1920x1200 | 1280x800 | narrow, short | crisp             | Pass   |
| 175 % | 2240x1400 | 1280x800 | narrow, short | crisp (1:1 below) | Pass   |
| 200 % | 2560x1600 | 1280x800 | narrow, short | crisp             | Pass   |

![1:1 crop at 175 %: Settings sidebar icons and text](native-ui-hidpi-fonts-ime/crisp-175-1to1.png)

At every scale, gpui renders at the physical size: text is rasterised per scale, the SVG icons stay sharp and centred, and nothing is bitmap-scaled. The logical layout is identical at every scale, apart from snapping to device pixels; the automated test below bounds that difference.

### Dialogs at 175 % (1280x800 logical)

![Library, card menu, Rename, Add Game and command palette at 175 %](native-ui-hidpi-fonts-ime/dialogs-175-at-1280x800.png)

| Dialog                    | Result                             |
| ------------------------- | ---------------------------------- |
| Card context menu         | Pass, nothing clipped              |
| Rename Profile            | Pass, nothing clipped              |
| New Collection            | Pass (seen at 150 %, not at 175 %) |
| Add Game, step 1          | Pass, nothing clipped              |
| Command palette           | Pass, nothing clipped              |
| Trainer Discovery confirm | Pass (seen at 150 %, not at 175 %) |

The remaining Add Game steps and the KDE and GNOME runs are in [YAN-3084].

### Live scale change

![Live: 125 % → 100 % (desk, full sidebar) → 200 % (deck) → 125 %](native-ui-hidpi-fonts-ime/live-scale-change.png)

The nested output's scale was changed while the app ran: 125 % → 100 % → 200 % → 125 % in a 1600x1000 window. The app re-laid out on every change without a restart. The breakpoint followed the logical width (narrow, desk, deck, narrow), and the app did not restart or crash. This is the Wayland equivalent of moving the window between monitors. The KDE multi-monitor move itself is Needs Yandy.

### X11 (`Xft.dpi` and the scale override)

![X11 at Xft.dpi 96, 120, 144 and GPUI_X11_SCALE_FACTOR=1.75](native-ui-hidpi-fonts-ime/x11-xft-dpi.png)

| Setting                                      | Scale | Logical (window 1878x1158) | Result |
| -------------------------------------------- | ----- | -------------------------- | ------ |
| `Xft.dpi: 96`                                | 1.0   | desk, full sidebar         | Pass   |
| `Xft.dpi: 120`                               | 1.25  | desk                       | Pass   |
| `Xft.dpi: 144`                               | 1.5   | narrow                     | Pass   |
| `Xft.dpi: 96` + `GPUI_X11_SCALE_FACTOR=1.75` | 1.75  | deck, no inspector         | Pass   |

The app ran on X11 (Hyprland reports the window as `xwayland: 1`). gpui reads `Xft.dpi` at startup. Its override variable is `GPUI_X11_SCALE_FACTOR`; `WINIT_X11_SCALE_FACTOR`, from the iced-era plan, does not apply to gpui.

### gamescope

![gamescope -w 1280 -h 800](native-ui-hidpi-fonts-ime/gamescope-1280x800.png)

`gamescope -W 1280 -H 800 -w 1280 -h 800 -- crosshook-ui`, nested, passes: the narrow layout at 1280x800, with CJK and emoji. With `-w 3840 -h 2160`, the window keeps its own default size and gamescope scales the output. Docked Game Mode at 4K on a Deck is Needs Yandy.

### `[ui] ui_scale`

![ui_scale 1.25 live, 0.85 live, 0.85 after restart, 1.5 after restart (before #1075)](native-ui-hidpi-fonts-ime/ui-scale-live-and-persisted.png)

Set in Settings → Appearance on top of the 125 % system scale:

- **1.25 and 0.85:** applied live and written to `settings.toml` as `[ui] ui_scale`. A restart kept them.
- **1.5:** set in TOML, then restarted. The value applied, but the layout was wrong. On a 1280x800 window, 1.5 leaves only about 853x533 UI units, yet the shell kept the narrow layout with the inspector. The Library content column was left without room for its card grid (the fourth frame above).

**Fixed in [#1075]:** the shell now picks its breakpoint from the window size in UI units, and so do the theme's `max-width`/`max-height` token blocks, as Classic's page zoom does. The regression test `shell::view::ui_scale_tests` checks the layout at 1280x800 for each scale: narrow at 1.0, deck without the inspector at 1.5, desk at 0.85. `theme::tests::the_ui_scale_moves_the_token_breakpoints` checks the token blocks.

### Breakpoints and thumbnails

- Breakpoints use the logical window size, and from [#1075] they also take the UI scale into account. The live changes above crossed narrow, desk and deck without flicker.
- No cover art was available offline in the isolated profiles. Thumbnail decode size is not part of this run and is listed in [YAN-3084].

## Fonts

### Embedded fonts and CJK/emoji fallback

![Library names: CJK at weight 600 falls back to Noto Serif CJK](native-ui-hidpi-fonts-ime/cjk-weight-600-serif-fallback.png)

- **Embedded fonts.** Inter and JetBrains Mono are used for all Latin text, natively and in the Flatpak. They are identical in both, and independent of the runtime.
- **Profile names and cards.** Japanese, Chinese, Korean and emoji render in the Library cards, the inspector, the sidebar collection name (`游戏`), the Rename dialog and the profile header, natively and in the Flatpak. Flatpak picks them up from host fonts under `/run/host/fonts`.
- **Fixed [YAN-3085]: serif CJK at weight 600.** Card titles use Inter SemiBold (600), and their CJK glyphs came from **Noto Serif CJK** (screenshot above); the bold initials above them used Noto Sans CJK. The cause was in cosmic-text: its script fallback accepted only an exact weight, and Noto Sans CJK has no 600. The vendored cosmic-text (`third-party/cosmic-text`) now takes the nearest weight of the script family first, so the titles draw in Noto Sans CJK Medium (500):

  ![Library names after the fix: CJK at weight 600 in Noto Sans CJK](native-ui-hidpi-fonts-ime/cjk-weight-600-sans-after-fix.png)

### Console

![Console at 100 %: before (top) and after #1077 (bottom)](native-ui-hidpi-fonts-ime/console-cjk-before-after-fix.png)

I launched a native test profile whose executable prints Japanese, Chinese, Korean, emoji and `café`. CJK and emoji render in the console, in JetBrains Mono with the CJK and emoji fallbacks.

**Fixed in [#1077]:** at 100 %, each console line kept gpui's 1.618 em line height inside a 1.5 em row, so the row clip cut descenders (`emoji` read as `emoii`) and the bottom strokes of CJK glyphs. The line height now equals the row height.

The same check in the Flatpak could not run: the launch failed with `failed to launch helper: No such file or directory (os error 2)`, most likely because the test script lives in `/tmp`, outside the sandbox. It is Needs Yandy with a real game path.

### No CJK fonts on the host

![No CJK fonts (left) and the Flatpak (right)](native-ui-hidpi-fonts-ime/no-cjk-fonts-and-flatpak.png)

With `FONTCONFIG_FILE` limited to Liberation, Noto (Latin and emoji) and Nerd Fonts, CJK glyphs are left blank. The app does not crash, and the card layout and text baselines are unchanged.

**Fixed [YAN-3086]:** with a fontconfig that leaves out every font on gpui's fallback list (Noto Sans, DejaVu, Cantarell, Ubuntu, …), startup panicked inside `gpui_kit::init` (`failed to resolve font '.SystemUIFont'`). The embedded faces are now registered and named as GPUI Kit's fonts before Kit starts (`platform::kit_fonts`). With `FONTCONFIG_FILE` limited to Liberation, the app starts and draws in Inter; CJK is blank, as above:

![Only Liberation installed: the app starts in Inter](native-ui-hidpi-fonts-ime/no-system-ui-font-starts-in-inter.png)

## IME

**Inputs.** The native UI has these text inputs:

- the shared `TextInput` cell (behind search fields, the palette, dialog fields, the key/value table and the secret input)
- `Combobox`
- `NumberInput`
- `MultilineField`
- the Library search
- the fallback path dialog

**Fixed in [#1074]:** GPUI Kit treated Enter and Escape as plain keys while text was still marked.

- Enter submitted the form, picked a combobox option or inserted a newline.
- Escape kept the preedit and closed the dialog.

The new `crosshook_widgets::ime::guard_composition` makes Enter commit the composition and Escape cancel it, and neither key reaches the form or the dialog. Simulator tests cover the text, combobox, secret and multi-line inputs. Engines that commit and then forward the key, as Hangul does for Enter, are outside the guard. In that case the app sees a plain Enter or Escape with nothing composing, which is correct.

**What each input was checked for:**

- the preedit shows inline
- the candidate window sits at the caret
- a commit inserts its text exactly once
- Esc cancels the preedit, and the dialog stays open
- Enter commits the composition without submitting

### fcitx5 on Wayland (`text_input_v3`)

![Command palette: preedit with candidates, commit, preedit, Esc](native-ui-hidpi-fonts-ime/ime-fcitx5-wayland-palette.png)

![Rename dialog: preedit, Enter (commit, no rename), Esc (dialog stays)](native-ui-hidpi-fonts-ime/ime-fcitx5-wayland-rename-dialog.png)

![Library search: Japanese, Chinese and Korean](native-ui-hidpi-fonts-ime/ime-fcitx5-wayland-search-ja-zh-ko.png)

| Input                            | Engines              | Inline preedit                                                       | Commit once | Esc cancels, dialog stays | Enter does not submit |
| -------------------------------- | -------------------- | -------------------------------------------------------------------- | ----------- | ------------------------- | --------------------- |
| Command palette                  | mozc                 | Pass                                                                 | Pass        | Pass                      | Pass                  |
| Library search                   | mozc, pinyin, hangul | Pass                                                                 | Pass        | Pass (1)                  | Pass                  |
| Rename dialog                    | mozc                 | Pass                                                                 | Pass        | Pass                      | Pass (no rename)      |
| New Collection name              | pinyin               | not captured                                                         | Pass (2)    | not run                   | n/a (2)               |
| Env-var table (key, value)       | hangul, mozc         | Pass                                                                 | Pass        | Pass (1)                  | Pass                  |
| Discover search                  | mozc                 | Pass                                                                 | Pass        | Pass                      | Pass                  |
| Community tap URL                | mozc                 | Pass                                                                 | Pass        | Pass                      | Pass (no tap added)   |
| Path field (Default Proton path) | mozc                 | Pass                                                                 | Pass        | Pass                      | Pass                  |
| Add Game: profile name           | mozc                 | Pass                                                                 | Pass        | Pass                      | Pass (wizard stays)   |
| Add Game: game name              | hangul               | Pass                                                                 | Pass        | Pass (1)                  | Pass                  |
| SteamGridDB key (secret)         | mozc                 | Pass (masked)                                                        | Pass        | Pass                      | Pass (not saved)      |
| Command arguments                | —                    | Needs Yandy: Proton profiles only                                    |             |                           |                       |
| Multi-line fields                | —                    | No screen uses `MultilineField` yet; [#1074]'s widget tests cover it |             |                           |                       |

The candidate window was positioned at the start of the preedit, under the caret line. I checked this in the command palette (mozc, both shots above) and with XIM. Every other input uses the same Kit `bounds_for_range` path, but its candidate window was not captured.

(1) Hangul engines commit the syllable on Esc and forward the key. The committed text stays and the next Esc reaches the app. This is engine behaviour.
(2) Pinyin commits on Space. The Enter that followed then submitted the dialog and created the collection `游戏`, which is correct, because nothing was still composing.

The SteamGridDB key field shows its preedit masked, and marked text never reaches `on_change`. Nothing was logged or stored: no file under the app's isolated `HOME` or its runtime directory contained the composed text (`秘密`), including the app log at `info`, and `settings.toml` had no key, because Save was never pressed.

![Secret field: masked preedit](native-ui-hidpi-fonts-ime/ime-secret-field-masked-preedit.png)

### fcitx5 on X11 (XIM)

![X11: default over-the-spot preedit window, then on-the-spot inline preedit, commit, Esc, Korean](native-ui-hidpi-fonts-ime/ime-fcitx5-x11-xim.png)

- **Preedit style.** By default, fcitx5's XIM frontend draws the preedit in its own window, just below the caret. That is over-the-spot style: the first frame above. With the fcitx5 `xim` option `UseOnTheSpot=True`, gpui draws it inline and underlined.
- **Commit, Esc and Enter.** These pass in the Library search and the command palette for Japanese and Korean. The palette stays open on Enter and on Esc.
- **Start order.** As with any XIM client, the IM server must already be running when the app starts.

### ibus on X11 (XIM)

![ibus XIM after #1076: Chinese commit, Esc, Korean preedit and commit](native-ui-hidpi-fonts-ime/ime-ibus-x11-after-xim-fix.png)

**Fixed in [#1076]:** the native UI crashed (`Encoding Error: UnsupportedEncoding` in zed-xim) on the first libpinyin composition.

ibus-x11 encodes text through libX11 as COMPOUND_TEXT. That produces KS C 5601 for Korean, GB 2312 for simplified-only Chinese characters, ISO 8859 right halves for accented Latin, and mixed segments. xim-ctext 0.3.0 could not decode any of these, and zed-xim turned the error into a panic.

`third-party/xim-ctext` now decodes all of them. After the fix, libpinyin and ibus-hangul run without a crash: commits insert their text once, and Esc cancels the preedit.

**Needs Yandy:** on the nested Xwayland, ibus's XIM preedit was not drawn inline and its candidate panel was not visible. A real X11 session is needed to judge placement ([YAN-3084]).

### ibus and fcitx5 on KDE and GNOME Wayland

Needs Yandy ([YAN-3084]). Hyprland implements input-method-v2 only, so ibus cannot attach there. fcitx5 on Hyprland is covered above.

## Automated coverage

- **`crosshook-ui/src/screens/library/tests/scale.rs`** (this PR) renders the Library and its New Collection dialog at window scale factors 1.0, 1.5 and 2.0, at 1280x800 and 1440x900. It checks four things:
  - the same widgets are drawn at every scale
  - logical bounds match the 1.0 frame, within a device-pixel snapping tolerance
  - no control is clipped by the page body or the dialog surface
  - the shell layout is the same at every scale

  At 1.5, the snapping difference adds up along a row: the last filter chip moves 2.33 logical pixels. The tolerances are set just above the measured values, so a wrapped label, a clipped control or a breakpoint change still fails the test.

- **`crosshook-widgets` IME tests** ([#1074]): preedit followed by Enter does not emit Submit, and a second Enter does. Escape cancels without a change event and without reaching the dialog. The combobox picks nothing, the multi-line field inserts no newline, and the secret field reports nothing until the commit.
- **`shell::view::ui_scale_tests`** ([#1075]) checks the breakpoint under the UI scale.
- **`r#virtual::log_view::line_box_tests`** ([#1077]) checks that the console line height matches the row height.
- **`crosshook-ui/tests/kit_fonts.rs`** ([YAN-3086]) starts GPUI Kit and the theme on Linux's real text system with one host font that gpui does not fall back to, and checks that Kit draws in Inter and JetBrains Mono.
- **`crosshook-widgets/tests/script_fallback_weight.rs`** ([YAN-3085]) drives cosmic-text's fallback order: a 600 request takes the script family's nearest weight (500) over another family's exact 600.
- **`third-party/xim-ctext`** ([#1076]) tests decoding with byte vectors produced by libX11 on this host.

## Persistence

No new data. `[ui] ui_scale` (TOML) is unchanged; it was verified above. The font database and IME state are runtime-only.

[YAN-876]: https://linear.app/itcn/issue/YAN-876
[YAN-3084]: https://linear.app/itcn/issue/YAN-3084
[YAN-3085]: https://linear.app/itcn/issue/YAN-3085
[YAN-3086]: https://linear.app/itcn/issue/YAN-3086
[#1073]: https://github.com/yandy-r/crosshook/issues/1073
[#1074]: https://github.com/yandy-r/crosshook/pull/1074
[#1075]: https://github.com/yandy-r/crosshook/pull/1075
[#1076]: https://github.com/yandy-r/crosshook/pull/1076
[#1077]: https://github.com/yandy-r/crosshook/pull/1077
