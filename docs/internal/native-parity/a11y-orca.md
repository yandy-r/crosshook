# Orca checklist for the native UI (M1-51)

How to check the native UI (`crosshook-ui`, [ADR-0006](../../architecture/adr-0006-native-ui-framework.md)) with the Orca screen reader. It covers ADR-0006 condition **C4**: Orca reads the name and role of every ported control, modal, card and log nodes exist, and live regions announce without moving focus. Run it again for each screen as it is ported, and at the M2-14 checkpoint ([YAN-867](https://linear.app/itcn/issue/YAN-867)).

The automated half is `cargo test -p crosshook-widgets a11y`. It reads the accessibility gallery's tree through `accesskit_consumer` and covers names, roles, states, actions, the dialog and live-region nodes, and focus during announcements. gpui's test platform never activates AccessKit, so the test records the node gpui builds for each widget (`Element::write_a11y_info` and the widget's own flags and synthetic children). It does not exercise the AT-SPI adapter. This checklist covers what the test cannot: the adapter and Orca's speech.

## Setup

1. Install Orca (Arch: `pacman -S orca`; Fedora: `dnf install orca`). The Python AT-SPI bindings come with it (`gi.repository.Atspi`).
2. Note the accessibility state so you can restore it afterwards:

   ```sh
   busctl --user get-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled
   ```

3. Start Orca with a speech log: `orca --replace --debug-file /tmp/orca.out`. Orca sets `IsEnabled` to `true`; gpui's AccessKit adapter activates only then.
4. Run `crosshook-ui` (`./scripts/dev-native.sh --native`) and open the screen to check.
5. Afterwards, quit Orca (`Insert+Q`, or end the process) and set `IsEnabled` back if it was `false`:

   ```sh
   busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b false
   ```

Read the speech with `grep -oE "SPEECH OUTPUT: '[^']*'" /tmp/orca.out`.

## Checklist

The steps and speech below are from the E1 runs of the `a11y_gallery` example, which was deleted in YAN-3518. On a screen of the app, check the same kinds of control with that screen's own labels.

Move with Tab and Shift+Tab, and activate with Enter. Each line gives the expected speech.

| #   | Step                                           | Expected                                                                                                 |
| --- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| 1   | Window opens                                   | The window title ("CrossHook accessibility gallery").                                                    |
| 2   | Tab through the sidebar                        | "Library page tab", "Profiles page tab", "Settings page tab".                                            |
| 3   | Tab to Save                                    | "Save button".                                                                                           |
| 4   | Tab past Launch                                | Launch is disabled: Tab skips it, and it has no click action.                                            |
| 5   | Tab to the checkbox, press Enter               | "Use MangoHud check box checked", then "not checked".                                                    |
| 6   | Tab to the switch, press Enter                 | "Gamescope toggle button not pressed", then "pressed".                                                   |
| 7   | Tab to the select                              | "Proton version combo box".                                                                              |
| 8   | Tab to the slider, press Right                 | "Volume slider 5 50 percent", then "6".                                                                  |
| 9   | Tab through the cards                          | "Elden Ring", "Hades II not selected", "Cyberpunk 2077 not selected".                                    |
| 10  | Enter on Announce polite                       | "Download finished", spoken after the button. Focus stays on the button (Orca says nothing about focus). |
| 11  | Enter on Announce assertive                    | "Launch failed: trainer not found", interrupting. Focus stays.                                           |
| 12  | Press Enter twice quickly on Announce polite   | Spoken once: the same text is not repeated within 2 s.                                                   |
| 13  | Enter on Show toast                            | "Profile imported" (the toast speaks through the announcer). Focus stays.                                |
| 14  | Enter on Open dialog                           | "Delete profile dialog", then "Cancel button". The dialog is modal (`modal` state in AT-SPI).            |
| 15  | Escape                                         | Back on "Open dialog button".                                                                            |
| 16  | Orca review: move into the log (`KP_8`/`KP_2`) | "Launch log" and its visible lines ("[wine] frame 199 presented").                                       |

A step fails when Orca says only a role ("button") with no name, says nothing, or announces the window instead of the control. Announcing a message must never move focus: Orca must not re-read the focused control or the window after an announcement.

## Results

### E1, 2026-12-01 (native build, not Flatpak)

Orca 51.1, AT-SPI 2.62.1, Omarchy (Hyprland, Wayland), the `a11y_gallery` example. Driven from the keyboard (`wtype`), with the AT-SPI tree read through `gi.repository.Atspi`. Text evidence: [`a11y-orca/e1-2026-12-01.txt`](a11y-orca/e1-2026-12-01.txt).

| Step  | Result  | Notes                                                                                                                       |
| ----- | ------- | --------------------------------------------------------------------------------------------------------------------------- |
| 1–3   | Pass    | Title, sidebar tabs and Save read as expected.                                                                              |
| 4     | Partial | Skipped by Tab and has no actions, but AT-SPI still reports Launch as `enabled`/`sensitive` (AccessKit adapter; see below). |
| 5–6   | Pass    | "check box checked", then "not checked"; "toggle button not pressed", then "pressed".                                       |
| 7     | Partial | Name and role only: the select's value ("GE-Proton10-4") is not spoken.                                                     |
| 8     | Pass    | "Volume slider 5 50 percent", then "6" on Right.                                                                            |
| 9     | Pass    | Cards read by name, with "not selected" on the unselected ones.                                                             |
| 10–11 | Pass    | Both messages spoken; the focused button keeps focus (AT-SPI `focused` state before and after).                             |
| 12    | Pass    | Two Enters 0.3 s apart: "Download finished" spoken once.                                                                    |
| 13–15 | Pass    | Toast spoken; "Delete profile dialog", `modal` state; focus restored to the opener on Escape.                               |
| 16    | Partial | The `log` node and its four rows are in the AT-SPI tree with their text; Orca's review keys were not driven.                |

Not covered in this run: GNOME Wayland, and Orca inside the Flatpak. Both are below.

### E1, 2026-12-01: GNOME Wayland, native build and inside the Flatpak ([YAN-2672](https://linear.app/itcn/issue/YAN-2672))

Orca 51.1, AT-SPI 2.62.1, GNOME Shell 51.1 and Mutter 51.1 from the Arch repositories (Arch ships GNOME 51, not 50; the Flatpak runtime is still `org.gnome.Platform//50`). GNOME ran headless (`gnome-shell --wayland --headless --virtual-monitor 1360x900`) in a private D-Bus session with its own runtime directory, beside the Hyprland desktop. Keys went through Mutter's RemoteDesktop API, so Orca and the app saw normal keyboard input, and gnome-shell provided the `org.freedesktop.a11y` keyboard monitor that Orca uses on GNOME. The gallery ran twice: a host build, and a build from `org.gnome.Sdk//50` run inside the `dev.crosshook.CrossHook` sandbox from a bundle built at `258ebc91`. Inside the sandbox `AT_SPI_BUS_ADDRESS` pointed at `/run/flatpak/at-spi-bus`, and the bundle's `--talk-name=org.a11y.Bus` let the adapter see `IsEnabled`. Both runs gave the same results. Text evidence: [`a11y-orca/e1-gnome-2026-12-01.txt`](a11y-orca/e1-gnome-2026-12-01.txt).

| Step  | Native  | Flatpak | Notes                                                                                                                                                                                                                                                                                                                     |
| ----- | ------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1–3   | Pass    | Pass    | "CrossHook accessibility gallery", the three page tabs and "Save button".                                                                                                                                                                                                                                                 |
| 4     | Partial | Partial | Tab skips Launch and it has no actions, but AT-SPI still reports it `enabled`/`sensitive` (known gap 1).                                                                                                                                                                                                                  |
| 5–6   | Pass    | Pass    | "check box checked", then "not checked"; "toggle button not pressed", then "pressed".                                                                                                                                                                                                                                     |
| 7     | Partial | Partial | "Proton version combo box" with no value (known gap 2).                                                                                                                                                                                                                                                                   |
| 8     | Pass    | Pass    | "Volume slider 5 50 percent", then "6"; AT-SPI value 5, then 6.                                                                                                                                                                                                                                                           |
| 9     | Pass    | Pass    | Cards by name, "not selected" on the unselected ones.                                                                                                                                                                                                                                                                     |
| 10–11 | Pass    | Pass    | Both messages spoken; the button keeps AT-SPI focus.                                                                                                                                                                                                                                                                      |
| 12    | Pass    | Pass    | Two Enters 0.25 s apart: "Download finished" spoken once.                                                                                                                                                                                                                                                                 |
| 13–15 | Pass    | Pass    | "Profile imported"; "Delete profile dialog", then "Cancel button", with the `modal` state; Escape returns to "Open dialog button".                                                                                                                                                                                        |
| 16    | Fail    | Fail    | Flat review reads the window title, then "Profile imported", and stops. The window root reports extents (-1, -1, -1, -1) and the log rows have no Component interface, so Orca finds two on-screen objects. [YAN-2786](https://linear.app/itcn/issue/YAN-2786) ([#847](https://github.com/yandy-r/crosshook/issues/847)). |

The app itself (`crosshook-ui` from the same bundle) is covered by the M2-14 checkpoint, [`a11y-checkpoint-alpha2.md`](a11y-checkpoint-alpha2.md).

## Known gaps

Re-checked on GNOME Wayland on 2026-12-01, still at `gpui-pre` 0.3.14 (`accesskit_atspi_common` 0.19.1): both adapter gaps remain, natively and in the Flatpak. The pin has not moved; the next re-check is at the gpui bump, [YAN-906](https://linear.app/itcn/issue/YAN-906) (M3-14). If either gap survives that bump, raise it on ADR-0006 as a C4 note.

- **Disabled controls read as enabled in AT-SPI.** The AccessKit AT-SPI adapter at our pin adds `Enabled`/`Sensitive` to every node whose role has no read-only state, including a disabled button. AccessKit `main` checks `is_disabled()` first. The widgets set the flag; the fix arrives with the gpui pin bump that takes the newer adapter.
- **A select's value is not spoken.** The `Focusable` combo box sets `value`, but the adapter does not expose a plain combo box's value to Orca. GPUI Kit's `Select` (forms, M1-17) brings its own node; check it when the forms land.
- **Orca flat review cannot reach the log.** Since #882 the log rows have window bounds ([YAN-2786](https://linear.app/itcn/issue/YAN-2786)). The window's root node still reports (-1, -1, -1, -1) on Wayland, though, and Orca treats every node outside that rectangle as off-screen. So flat review still stops at the window title (re-checked in the app on 2026-12-02, [`a11y-checkpoint-alpha2.md`](a11y-checkpoint-alpha2.md)). Tracked in [YAN-2803](https://linear.app/itcn/issue/YAN-2803) and the gpui bump, [YAN-906](https://linear.app/itcn/issue/YAN-906).

## Flatpak

The AT-SPI bus is reachable in the sandbox: `flatpak run` proxies it and sets `AT_SPI_BUS_ADDRESS`, and the AccessKit adapter (`accesskit_unix` 0.22.1) connects to that address first. Activation is the problem. The adapter waits for `org.a11y.Status.IsEnabled` from the `org.a11y.Bus` service on the **session** bus, and the sandbox's session bus proxy hides that name. So without a permission the adapter never activates and Orca sees no tree.

Required change, for the PR that ships the native UI in the Flatpak:

```yaml
finish-args:
  # The native UI's AccessKit adapter reads org.a11y.Status.IsEnabled to know when a screen
  # reader runs; the AT-SPI bus itself comes from AT_SPI_BUS_ADDRESS.
  - --talk-name=org.a11y.Bus
```

`GetAddress` on that name returns the host's socket, which the sandbox cannot reach, but the adapter never uses it while `AT_SPI_BUS_ADDRESS` is set. An AccessKit release with [AccessKit #817](https://github.com/AccessKit/accesskit/pull/817) (treat accessibility as enabled when `AT_SPI_BUS_ADDRESS` is set and `IsEnabled` cannot be read) would make the permission unnecessary. Classic (WebKitGTK) does not need it: GTK uses `AT_SPI_BUS_ADDRESS` directly.

## Persistence

None. The accessibility tree and the announcer's state are runtime-only.
