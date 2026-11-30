# crosshook-widgets

Reusable widgets for the native gpui UI (`crosshook-ui`, [ADR-0006](../../../../docs/architecture/adr-0006-native-ui-framework.md)). This crate is not wired into `crosshook-ui` yet.

Widgets take plain data and report user intent through callbacks. They never call `crosshook-app` or `crosshook-core` and never do blocking I/O; only `crosshook-ui/src/bridge/` does. `scripts/check-app-deps.sh` enforces this on the dependency tree.

## Focus layer (`src/focus/`, M1-15)

Every control can take focus, for keyboard use and Steam Deck D-pad navigation. gpui already has `FocusHandle`, Tab stops and `focus_visible`; the layer adds zones, focus memory, spatial moves and modal traps.

| Part        | What it does                                                                                                                                                                         |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `geometry`  | `Rect`, `Dir`, and `score` (distance along the key plus 2× the offset across it). `lies_beyond` decides zone hand-off.                                                               |
| `item`      | `FocusId`, `RouteKey`, `Zone` (`Sidebar`, `Content`, `Inspector`, and the modal `Overlay` and `Palette`), `Role`, `A11y` and `FocusItem`.                                            |
| `zones`     | `FocusZones`, the pure model: Tab order, arrows (in zone, then across a zone edge, then wrap), Home/End, F6 cycling, per-route memory, modal stack, disabled-skip and `sync` repair. |
| `layer`     | `FocusLayer`, the actions and `bind_keys`. Each frame's prepaint registers the controls, and keys run model moves on gpui handles.                                                   |
| `focusable` | `Focusable`, which wraps any control (button, checkbox, switch, select, slider, radio, card, text field) with a ring, activation and an `A11y` role and label.                       |

### Keys

The navigation keys are bound in the `CrosshookFocus` context on the root element:

- Tab and Shift+Tab: the next or previous control in Tab order;
- the arrows: spatial moves;
- Home and End: the first or last control of the current zone;
- F6 and Shift+F6: the next or previous zone.

Enter and Space activate a control and are bound in `CrosshookFocusable`, which every owned non-text control carries. A text field gets `CrosshookFocusText` instead, so it keeps Space and Enter. A focused widget's own bindings (a text field's arrows) win because they sit deeper in the key context path.

### Rules

- **Moves are O(n) in the drawn focusables.** A move among 500 of them takes well under 1 ms; a test asserts the median.
- **A focus change only repaints.** Ring borders are always laid out and transparent when unfocused, so nothing moves.
- **The ring is a static border.** No blur, no shadow. Its colours mirror Classic's accent-strong colour and its high-contrast override until the M1-14 theme tokens replace them.
- **Focus memory is runtime-only.** It is never persisted.
- **Every `Focusable` carries an `A11y` role and label.** The accessibility tree (M1-51) reads them.

### Wiring

The root view owns one `FocusLayer`.

1. Call `bind_keys(cx)` once at startup.
2. Call `focus.begin_frame(window, cx)` at the start of `render`.
3. Build every control with `Focusable::new(...).build(&mut focus, cx)`.
4. Wrap the root element with `FocusLayer::install(root, |view| &mut view.focus, cx)`.

For routes and modals:

- On a route change, call `set_route`, then `sync` after the next frame.
- Use `open_modal` and `close_modal` for dialogs and the palette.

## Tests

```sh
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets
```

- `focus::zones::tests` are simulator tests. They cover traversal, spatial moves in a grid and in a form, zone hand-off and wrap, Home/End, F6, route memory, modal scoping, disabled-skip, repair, and the 500-focusable timing.
- `focus::gpui_tests` are `#[gpui::test]` tests on a headless window. They drive real keystrokes through the real keymap.
