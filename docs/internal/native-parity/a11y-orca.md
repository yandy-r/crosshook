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
4. Open the gallery:

   ```sh
   cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets \
       --features gallery --example a11y_gallery
   ```

   For a screen of the app, run `crosshook-ui` instead (from M1-19 on).

5. Afterwards, quit Orca (`Insert+Q`, or end the process) and set `IsEnabled` back if it was `false`:

   ```sh
   busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b false
   ```

Read the speech with `grep -oE "SPEECH OUTPUT: '[^']*'" /tmp/orca.out`.

## Checklist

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

Not covered on E1: GNOME Wayland, and Orca inside the Flatpak (the native UI is not in the Flatpak yet). These are tracked as follow-ups on YAN-884.

## Known gaps

- **Disabled controls read as enabled in AT-SPI.** The AccessKit AT-SPI adapter at our pin (`accesskit_atspi_common` 0.19.1, through `gpui-pre` 0.3.14) adds `Enabled`/`Sensitive` to every node whose role has no read-only state, including a disabled button. AccessKit `main` checks `is_disabled()` first. The widgets set the flag; the fix arrives with the gpui pin bump that takes the newer adapter.
- **A select's value is not spoken.** The `Focusable` combo box sets `value`, but the adapter does not expose a plain combo box's value to Orca. GPUI Kit's `Select` (forms, M1-17) brings its own node; check it when the forms land.

## Flatpak

The AT-SPI bus is reachable in the sandbox: `flatpak run` proxies it and sets `AT_SPI_BUS_ADDRESS`, and the AccessKit adapter (`accesskit_unix` 0.22.1) connects to that address first. Activation is the problem. The adapter waits for `org.a11y.Status.IsEnabled` from the `org.a11y.Bus` service on the **session** bus, and the sandbox's session bus proxy hides that name. So without a permission the adapter never activates and Orca sees no tree.

The [Flatpak manifest](../../../packaging/flatpak/dev.crosshook.CrossHook.yml) grants session-bus access to the status service:

```yaml
finish-args:
  # The native UI's AccessKit adapter reads org.a11y.Status.IsEnabled to know when a screen
  # reader runs; the AT-SPI bus itself comes from AT_SPI_BUS_ADDRESS.
  - --talk-name=org.a11y.Bus
```

The adapter obtains its connection from `AT_SPI_BUS_ADDRESS` when set. The AccessKit contributor verified the grant and closed [AccessKit #817](https://github.com/AccessKit/accesskit/pull/817), which proposed enabling the adapter automatically in the sandbox. Revisit the grant if a future gpui pin can activate the adapter without the status service. Classic (WebKitGTK) uses `AT_SPI_BUS_ADDRESS` directly through GTK.

The GNOME Wayland Orca run and Native Preview tree check are tracked in [YAN-2672](https://linear.app/itcn/issue/YAN-2672).

## Persistence

None. The accessibility tree and the announcer's state are runtime-only.
