# crosshook-widgets

Reusable widgets, the focus layer, the accessibility layer (names, roles and states for screen readers, and the live-region announcer), the overlays (modals, confirms, menus, toasts, tooltips), the icon set, the theme, a text sanitizer and the form primitives for the native gpui UI (`crosshook-ui`, [ADR-0006](../../../../docs/architecture/adr-0006-native-ui-framework.md)). `crosshook-ui` uses the theme, fonts and icon asset source; the focus layer and the overlays are wired in by the navigation shell (M1-19).

Widgets take plain data and report user intent through callbacks. They never call `crosshook-app` or `crosshook-core` and never do blocking I/O; only `crosshook-ui/src/bridge/` does. `scripts/check-app-deps.sh` enforces this on the dependency tree.

## Focus layer (`src/focus/`, M1-15)

Every control can take focus, for keyboard use and Steam Deck D-pad navigation. gpui already has `FocusHandle`, Tab stops and `focus_visible`; the layer adds zones, focus memory, spatial moves and modal traps.

| Part        | What it does                                                                                                                                                                                                                                     |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `geometry`  | `Rect`, `Dir`, and `score` (distance along the key plus 2× the offset across it, or 0.25× when the spans overlap so a wide field stays "in line"). `lies_beyond` decides zone hand-off; `overlaps_across` limits wrap to the same row or column. |
| `item`      | `FocusId`, `RouteKey`, `Zone` (`Sidebar`, `Content`, `Inspector`, and the modal `Overlay` and `Palette`), `ModalZone`, `Role`, `A11y` and `FocusItem`.                                                                                           |
| `zones`     | `FocusZones`, the pure model: Tab order, arrows (in zone, then across a zone edge, then wrap), Home/End, F6 cycling, per-route memory, modal stack, disabled-skip and `sync` repair.                                                             |
| `layer`     | `FocusLayer`, the actions and `bind_keys`. Each frame's prepaint registers the controls (`registry`), and keys run model moves on gpui handles.                                                                                                  |
| `focusable` | `Focusable`, one generic wrapper for any control (button, checkbox, switch, select, slider, radio, card, text field): a ring, activation, and an `A11y` role and label.                                                                          |

### Keys

The navigation keys are bound in the `CrosshookFocus` context on the root element:

- Tab and Shift+Tab: the next or previous control in Tab order;
- the arrows: spatial moves;
- Home and End: the first or last control of the current zone;
- F6 and Shift+F6: the next or previous zone.

Enter and Space activate a control and are bound in `CrosshookFocusable`, which every owned non-text control carries. A text field does not carry it, so it keeps Space and Enter. A focused widget's own bindings (a text field's arrows) win because they sit deeper in the key context path.

A GPUI Kit widget that owns its focus handle (an input, a select) is wrapped with `Focusable::handle`. It then keeps its own keys and activation, and `on_activate` is ignored.

`crosshook-ui` binds these keys with `platform::kit_focus::bind_keys` (after `gpui_kit::init`), which adds one GPUI Kit override: Up and Down on a closed `Select` move focus instead of opening it. Enter or Space opens it, and the open menu keeps Up and Down for its items. Typed spaces reach a Kit `Input`. It keeps Left and Right for its caret (at either end of the text they move focus) and passes Up and Down. The `crosshook-ui` `focus_kit` example and tests cover both widgets.

Per-role arrow semantics:

- **Sliders** use `Focusable::on_step`. While a slider is focused, Left and Right step its value (bound in `CrosshookFocusStepper`), as on the Steam Deck; Up, Down and Tab still move focus. Arrows cannot move sideways past a slider, so **give a slider a row of its own**.
- **Radio groups** need nothing extra. Arrows move focus between the radios without changing the selection, and Enter or Space selects. Selecting on every arrow move would change settings whenever a D-pad user passes through the group.
- **Selects** follow the same rule: arrows pass a closed GPUI Kit `Select`, and Enter or Space opens it.

### Rules

- **Moves are O(n) in the drawn focusables.** A move among 500 of them takes well under 1 ms; a test asserts the median.
- **A focus change never changes layout.** Ring borders are always laid out and transparent when unfocused, so nothing moves.
- **The ring shows for keyboard and D-pad focus**, not after a click. It follows the focused handle, including a widget-owned one.
- **Layer moves reveal their target.** A registered scroll container moves just enough to make the focused control fully visible; mouse and ordinary programmatic focus never start that scroll. An explicit keyboard/controller action that targets one control can use `focus_and_reveal`; when the control is not drawn yet (a wizard moving to the stage that holds it) `request_focus_and_reveal(id)` asks the layer to try at the start of the next few frames, against the frame before, and then give up. The reveal animates with the theme's standard transition, and either reduced-motion switch makes it instant. A wheel/touchpad change or pointer focus cancels an in-flight reveal.
- **The ring is a static border.** No blur, no shadow. It takes the theme's accent-strong colour (orange under high contrast), 2px wide like Classic; controller mode widens it to 3px (a native choice, since the native ring has no glow). `Focusable::ring` overrides it per control.
- **Focus memory is runtime-only.** It is never persisted. The sidebar shares one memory across routes; the content and inspector zones remember per route.
- **Modals trap focus.** While one is open, F6 is inert, and focus moved behind it (a click) is pulled back on the next frame.
- **Every `Focusable` carries an `A11y` role, label and state.** They are set on the element through gpui's setters, so AccessKit reports them; see the accessibility layer below.

### Wiring

The root view owns one `FocusLayer`.

1. Create it with `FocusLayer::new(route, cx)` and call `bind_keys(cx)` once at startup.
2. Call `focus.begin_frame(window, cx)` at the start of `render`. A window with nothing focused gets the layer's root handle, so keys arrive before any control has focus.
3. Build every control with `Focusable::new(...).build(&mut focus, window, cx)`.
4. For each scrollable element whose controls the layer owns, keep a `ScrollHandle` in the view, pass it to gpui's `.track_scroll(&handle)`, and call `focus.track_scroll(&handle, |id| ...)` once per render after `begin_frame`. The predicate explicitly identifies member controls; never infer membership from overlapping window bounds, because fixed siblings such as footer buttons can overlap the scroller's content. Use `track_scroll_on_layer(&handle, layer, ...)` inside a modal focus scope. The smallest eligible viewport whose predicate accepts the focused id is the one that scrolls.
5. Wrap the root element with `focus.install(root, |view| &mut view.focus, cx)`.

For routes and modals:

- On a route change, call `set_route(route, window, cx)`. Focus lands on the route's remembered control (or the zone's first) once the new route has drawn.
- Use `open_modal(ModalZone::..., layer, window, cx)` (or `open_modal_with` to name the first control) and `close_modal(window, cx)`. Focus lands on the modal's first control once it has drawn, and `close_modal` restores the opener; `close_modal_after_press` keeps focus on a control the closing press already focused. Overlays drive these for you: open overlays through `Overlays`, never on the `FocusLayer` directly (see Overlays below).
- To draw a view written for a page (content-zone controls, such as the profile editor's form) inside a modal, wrap the drawing in `focus.with_modal_scope(ModalZone::Overlay, mcx.layer, |focus| ...)`: every `Zone::Content` control built through the layer inside the closure registers in that modal scope, so it is reachable under the focus trap. Tree order is Tab order, and the first control in the tree is where the modal lands.
- When an update hides or disables the focused control, the layer asks for one more frame and moves focus to the zone's remembered or first control. Call `sync` only to repair at once, between frames.
- `focused_rect()` gives the focused control's last bounds, for scrolling it into view.

## Accessibility layer (`src/a11y/`, M1-51)

What the widgets report to screen readers through gpui's AccessKit integration (`accesskit_unix`, AT-SPI on Linux). It closes ADR-0006 condition C4 for the widgets; [`docs/internal/native-parity/a11y-orca.md`](../../../../docs/internal/native-parity/a11y-orca.md) has the Orca checklist, the E1 results and the Flatpak permission.

| Part        | What it does                                                                                                                                                                                                                                 |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `state`     | `A11yState` and the `A11y` setters: `checked`, `expanded`, `selected`, `value`, `range`, `description`, `position`. `Focusable` writes them with gpui's `role`/`aria_*` setters, plus a disabled node for a disabled control.                |
| `live`      | `LiveRegions`, the toolkit-free announcer model: one message per region, de-duplication (2 s), rate limiting (one message per 500 ms; a burst speaks its first and last message) and expiry (10 s). Text is flattened with `text::one_line`. |
| `announcer` | `Announcer`, with `polite(msg)` and `assertive(msg)`: a `Role::Status`/`Live::Polite` node and a `Role::Alert`/`Live::Assertive` node, each with a synthetic label per message. Implements `overlay::Announcer`.                             |
| `log`       | `LogA11y`: makes a log view a `Role::Log` node with a synthetic row per visible line, keyed by line number, with its position in the whole log. Not live by default.                                                                         |
| `gallery`   | `A11yGallery` (feature `gallery`): every control kind with its state, a sidebar, cards, a log, the announcer, a toast and a dialog. `a11y::tests` reads its tree; `examples/a11y_gallery.rs` opens it for Orca.                              |

### Rules

- **Announcing never moves focus.** The region nodes hold no focus handle, and announcing only re-renders the announcer's own view.
- **No timer while idle.** The announcer runs one timer, only while a message waits or has yet to expire.
- **Announced text is path-free.** Callers pass fixed, user-safe wording, as for toasts.
- **A label's name is its value.** For a synthetic `Role::Label` node, set `value`, not `label`: AccessKit's AT-SPI adapter names labels from their value.
- **Modal dialogs are modal nodes.** The overlay host marks every modal surface `modal`, so Orca keeps its review cursor inside.

### Wiring

The root view owns one `a11y::Announcer`, places `announcer.view()` once in its root element (it takes no space), and passes a clone to `Overlays::with_announcer`. `LogView` applies `LogA11y` to the `div` around its line list (gpui's `uniform_list` has no accessibility support), with a row per line the last frame drew.

## Overlays (`src/overlay/`, M1-16)

Dialogs, menus, popovers, toasts and tooltips, drawn above the base UI and reachable by keyboard, mouse and Steam Deck. The layer is native rather than GPUI Kit's, so one focus system (`FocusZones`) owns every focus change. State is runtime-only and never persisted. Overlays are not wired into the shell until M1-19.

| Part                        | What it does                                                                                                                                                                                                                                                                                                    |
| --------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Overlays` (`host/`)        | The window's handle to every overlay, cheap to clone. `open_modal`, `confirm`, `confirm_then`, `alert`, `open_popover`, `open_menu`, `open_listbox`, `toast` and `dismiss_top`, plus `attach`, `install` and `render` for the root view, and `for_window` to find the overlays `attach` recorded for a window.  |
| `OverlayStack`              | The pure model of the open modals, dialogs, popovers and menus, bottom to top: ids that are never reused, at most `MAX_DEPTH` open, top-only dismissal and the close cascade. Tested without a window.                                                                                                          |
| `ToastQueue` and toasts     | The pure toast model with explicit `Instant` inputs: severity timings, hover and focus pause, 3 visible and a FIFO queue behind them. `ToastSpec` builds a toast; the view is a bottom-centre column, 450 px at most.                                                                                           |
| Context menu and popover    | `context_menu` wraps a child so a right click, Shift+F10 or the Menu key opens a menu of `MenuItem`s; `open_popover` shows any content next to an anchor. Opening a menu replaces any menu on top; a popover under it stays open. Menus accept up to `MAX_MENU_ITEMS` rows and scroll to reveal keyboard focus. |
| Tooltip                     | Keep a `Tooltip` with the view and call `wrap_focusable` to put its text on the control as an accessible description. The bubble repositions when its target moves.                                                                                                                                             |
| Confirm and alert           | `ConfirmSpec` (`destructive` opens focused on Cancel) and `AlertSpec` (one OK button). The caller awaits a `Confirmation`, or uses `confirm_then` for a callback. Use `Confirmation::with_reason` or `confirm_then_with_reason` to receive the close reason.                                                    |
| Anchored placement          | Menus, popovers and tooltips flip and shift around the anchor to fit the window.                                                                                                                                                                                                                                |
| `Confirmation`              | A hand-written future that resolves to a `bool`, with its `Resolver` half held by the host. A dropped `Resolver` (a closed window, a dropped host) resolves `false`.                                                                                                                                            |
| `Announcer`                 | The screen-reader seam for toasts and alerts, with `Politeness`. Pass `a11y::Announcer` to `with_announcer` to enable live announcements.                                                                                                                                                                       |
| `text::one_line`/`sanitize` | Untrusted text made safe for one line: control and invisible Unicode become spaces, whitespace collapses, and the result is cut to a bound with `…`. `sanitize` falls back to a placeholder. Moved here from the app crates.                                                                                    |

### Keys

`overlay::bind_keys` binds these, next to `focus::bind_keys`:

- Escape closes the top overlay. When the stack is empty, the handler propagates;
- Back, the gamepad's B button, is the `DismissOverlayBack` action with the same handler. The controller bridge dispatches it (M1-23); no controller button opens the context menu yet;
- Shift+F10 and the Menu key open the context menu of the focused wrapper (bound in `CrosshookContextMenu`);
- Tab and Shift+Tab inside a menu close it and restore focus, as WAI-ARIA recommends (bound in `CrosshookMenu`);
- Home, End and the arrows move between menu items through the focus layer: a disabled item is skipped.

### Rules

- **Top-only dismissal.** Escape, Back and an outside click close only the topmost overlay, and only when its policy honours that reason. A lower overlay never reacts while another is above it.
- **Closing a lower overlay closes the ones above it.** `Overlays::close` closes the overlay and everything over it, top first, and each resolves `false`. Focus is restored in that order.
- **A confirm fails closed.** It opens focused on Cancel. Confirm is dimmed for the first 400 ms (`CONFIRM_ARM_DELAY`). A mouse press must start after that delay, and successive clicks in a double click are ignored. Every dismissal (Escape, Back, Cancel, a full stack, a dropped host) resolves `false`; only an armed Confirm resolves `true`. A plain modal closes on a backdrop click; a confirm does not.
- **Toast timings come from one table.** Info and Success stay 5 s, Warning 8 s, and Error is sticky. A toast with an action stays at least 10 s. At most 3 are visible; up to 32 wait in a FIFO queue without a timer and get their full time when they appear. Hover and keyboard focus pause a toast independently, and it resumes with the time it had left once both clear.
- **Tooltip delays are 500 ms on hover and 300 ms on focus.** Tooltips are suppressed in controller mode and while a menu is open.
- **No idle timers.** The toasts and the tooltip delay each schedule one task on gpui's executor clock and cancel it by dropping the task; a confirm schedules one redraw when it arms. Nothing ticks or polls while idle.
- **Motion is enter-only.** Modals, menus and popovers animate in and never out; toasts and tooltips appear at once. Under reduced motion (the theme's, or gpui's) they draw their final state at once.
- **Roles are set on every surface.** Dialogs use the dialog role (the alert-dialog role when destructive), menus the menu role, Info and Success toasts the status role, Warning and Error toasts the alert role, and tooltips the tooltip role.
- **Text is path-free and sanitized at the boundary.** Toast and alert text never holds a filesystem path or a raw error string: callers pass fixed, user-safe wording. Debug builds assert on path-shaped wording. The spec constructors flatten and bound titles, bodies and labels.
- **Toasts and alerts speak through the window's `a11y::Announcer`.** `Overlays::new(cx).with_announcer(announcer.clone(), cx)`; without it the host uses `SilentAnnouncer`.
- **An outside click keeps focus on the clicked control.** When the press already focused a control that is reachable once the overlay closes, the close does not pull focus back to the opener.

Close observers run after the overlay host has updated. Register `on_toast_closed` and
`on_menu_closed` on the window's `Overlays`. `ModalSpec::on_dismiss` receives the closed overlay's
id and reason. `ModalSpec::on_dismiss_request` lets a modal's owner take Escape, the gamepad's B or
an outside click (whichever its `DismissPolicy` honours) itself: the hook runs deferred with the
`DismissReason`, the modal stays open and `on_dismiss` does not run until the owner closes it with
`Overlays::close` (or changes its content). Programmatic, action and cancel dismissals are
unaffected, and a modal without the hook closes as before.

See the [overlay module](src/overlay/mod.rs) for root-view wiring and draw order. The native
shell uses `platform::kit_focus::bind_keys` for focus and `overlay::bind_keys` for overlays.

## Split panes, multi-line field and secret input (M1-43)

- **`split::Split`** (`src/split/`): a two-pane splitter, horizontal or vertical, with min/max sizes and a collapse threshold in logical pixels (`SplitLimits`). The pure `SplitModel` does the arithmetic; `SplitState` holds it plus the drag in progress. Drag the handle with the mouse or a touch drag. With the handle focused, the arrows along the axis resize, Home/End go to min/max and Enter toggles collapse; arrows across the axis move focus. Double-click resets to the default. The split measures its container every frame it draws: a stored size larger than the container is kept but drawn within it (so the handle and the other pane stay on screen), and drags and keys never set a size that does not fit. The handle is a `Splitter` node with orientation, a numeric value and a range up to what fits; a collapsible pane also takes the screen reader's expand and collapse. A touch drag starts only where the handle itself is hit, never through an overlay drawn over it. The widget reports `SplitChange { size, collapsed, committed }`: `committed` is `false` for every drag move and `true` once at drag end and for each keyboard change. Persist only committed changes: `crosshook-ui` writes them to `[ui.panes.<pane_id>]` through the bridge's `PaneWriter`. Call `split::bind_keys` after `focus::bind_keys`.
- **`multiline::MultilineField`** (`src/multiline/`): GPUI Kit's `Textarea` in the theme's input box inside `form::Field` (label, required marker, help, error), with an optional max length in characters and a counter. A longer value set from outside is shown whole with the counter in the danger colour; edits never cut it (insertions are refused, deletions allowed). Tab and Shift+Tab leave the field; Ctrl+Tab inserts a tab only with `allow_tab(true)`. IME composition is GPUI Kit's. Call `multiline::bind_keys` after `gpui_component::init` and `focus::bind_keys`.
- **`form::SecretInput`**: masked by default with a focusable Show/Hide toggle. Copy and cut are blocked while masked, the value never reaches `Debug`, logs or the accessibility tree, `crosshook_view_model::Secret` zeroes its buffer on drop, and `SecretInputState::clear` empties the field when it leaves the screen. GPUI Kit's own text buffer cannot be zeroed from outside.

Examples: `cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example split_gallery` and `--example multiline_gallery` (both take `--high-contrast` and `--controller`). Text snapshots: `tests/snapshots/split_gallery.txt` (`UPDATE_SPLIT_SNAPSHOTS=1`) and `tests/snapshots/multiline_field.txt` (`UPDATE_MULTILINE_SNAPSHOTS=1`).

## Gallery

`examples/focus_gallery.rs` lays out every role in the three zones, plus a dialog. It prints `focus <id>`, `activate <id>` and `step volume <n>` for each event:

```sh
cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example focus_gallery
```

`examples/a11y_gallery.rs` (feature `gallery`) is the accessibility gallery, for an Orca walk-through:

```sh
cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --features gallery --example a11y_gallery
```

`examples/overlay_gallery.rs` opens every overlay: confirm and alert dialogs, a context menu, a popover, toasts of each severity (including the queue and pause behaviour) and tooltips:

```sh
cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example overlay_gallery
```

## Tests

```sh
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets
```

- `focus::zones::tests` are simulator tests. They cover traversal, spatial moves in a grid and in a form, zone hand-off and wrap, Home/End, F6, route memory, modal scoping, disabled-skip, repair, and the 500-focusable timing.
- `focus::gpui_tests` and `focus::scroll_tests` are `#[gpui::test]` tests on a headless window. They drive real keystrokes through the real keymap and cover a fresh window, activation, slider steps, sync repair, the modal trap and restore, route memory, the ring, Tab/arrow focus reveals, mouse no-scroll, animation settling and both reduced-motion switches.
- `a11y::` tests cover the announcer model, the node state, the log rows, and `#[gpui::test]` tests that read the accessibility gallery's tree through `accesskit_consumer`: names and roles of every control, checked state, actions of enabled and disabled controls, the live regions and log, a modal dialog node, a toast spoken through the announcer, and focus kept while announcing. gpui's test platform never activates AccessKit, so these tests record the node gpui builds for each widget (`a11y::snapshot`); the AT-SPI adapter and Orca are covered by the checklist.
- `overlay::` tests cover the models (stack, toasts, tooltip delays, placement, `Confirmation`) and `#[gpui::test]` tests on a headless window with a fake clock: the modal stack and focus restore, Escape and Back, the confirm arming delay, toast timing and pause, tooltips, menus and motion.

```sh
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets overlay::
```

## Icon set (`src/icons/`, M1-47)

Every icon is an SVG embedded in the binary, named by a typed `Icon` enum. `docs/internal/native-parity/icon-map.md` maps each one to the Classic icon it replaces and records why Lucide SVGs won over an icon font.

| Source (`assets/icons/`) | What                                                                            | Licence                                      |
| ------------------------ | ------------------------------------------------------------------------------- | -------------------------------------------- |
| `lucide/`                | UI icons, unmodified, selected in `lucide.txt`                                  | ISC; MIT for Feather-derived (Lucide 1.43.0) |
| `custom/`                | Filled heart and star (Lucide paths with a fill)                                | ISC (Lucide)                                 |
| `art/`                   | The nine route banner illustrations and the brand mark (`Art*`)                 | MIT (CrossHook)                              |
| `controller/<pad>/`      | Xbox, PlayStation and Steam Deck glyphs (`Xbox*`, `Playstation*`, `SteamDeck*`) | CC0 (Kenney Input Prompts 1.5A)              |

- **Draw** an icon with `Icon::Settings.element().size(px(20.)).text_color(color)`. gpui renders an `svg()` as an alpha mask tinted with `text_color`, so icons are single-colour; opacity layers (route art) and cut-outs (controller glyphs) survive.
- **Register** `IconAssets` as the application's asset source. `IconAssets::new(gpui_kit_assets::Assets)` serves icons under `crosshook/icons/` and passes every other path to GPUI Kit.
- **Controller glyphs:** `PadButton::Confirm.glyph(PadLayout::PlayStation)` returns the glyph for a button role on a pad family (M1-23).
- **Add an icon:** add its Lucide name to `lucide.txt` and run `./scripts/gen-widget-icons.sh --sync`, or drop an SVG into `custom/`, `art/` or `controller/<pad>/` and run `./scripts/gen-widget-icons.sh`; then and add a row to the icon map. Only icons a screen uses are embedded; the budget is 300 KB (today: 60 icons, 31 KB of SVG, about 118 KiB of stripped binary).
- **Checks:** `./scripts/gen-widget-icons.sh --check` (the shell CI job and `lint.sh`) needs no cargo and fails when `src/icons/generated.rs` is stale or the file names in `lucide/` differ from `lucide.txt`. `./scripts/gen-widget-icons.sh --check-pin` (the Rust CI job and `lint.sh`) needs cargo and fails when a `lucide/` SVG is not byte-identical to the pinned `gpui-kit-assets` copy, naming each drifted file; `--sync` restores it. `cargo test -p crosshook-widgets icons` rasterizes every icon through gpui's `SvgRenderer` and compares it, ±1 pixel per 4×4 cell, with the coverage snapshot in `tests/snapshots/icon_gallery.txt` (refresh with `UPDATE_ICON_SNAPSHOTS=1` after reviewing the change), and checks the icon map, the asset source and the size budget.
- **Look:** `cargo run -p crosshook-widgets --example icon_gallery` shows every icon on a real display.

Licence texts are in `packaging/licenses/`; the Flatpak installs them to `/app/share/licenses/dev.crosshook.CrossHook/`.

## Theme (`src/theme/`, M1-14)

The native design tokens as typed Rust values, the modifiers that change them, embedded fonts, and a style function for each widget variant.

| Part        | What it does                                                                                                                                                                          |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tokens.rs` | Hand-maintained source of truth: `ColorToken`, `LengthToken`, `DurationToken`, `ShadowToken`, and the token blocks in cascade order (started as a copy of Classic's `variables.css`). |
| `resolve`   | `TokenValues::resolve`: applies the blocks whose condition holds (high contrast, controller mode, `max-width`/`max-height`), then `var()` and `color-mix()`.                          |
| `mod.rs`    | `Theme` (a gpui global) and `ThemeOptions`: contrast, controller mode, reduced motion, density and UI scale; scaled lengths, text sizes, durations and shadows.                       |
| `styles/`   | `button`, `input` (`controls`), `surface`, `tone` (`containers`), `text`, `icon` (`typography`): plain style values with an `apply` for any gpui element.                             |
| `fonts`     | Inter (400–700) and JetBrains Mono (400, 700), subset and embedded; `fonts::register` adds them to gpui's text system.                                                                |
| `gallery`   | `ThemeGallery` (feature `gallery`, `src/gallery.rs`), opened by `crosshook-ui --gallery`. It lives beside `theme` because it uses the focus layer, which uses `theme`.                |

### Rules

- **`tokens.rs` is the source of truth.** Edit tokens there by hand; Classic's `variables.css` no longer feeds it. `theme::tests::blocks_are_well_formed` checks the table's shape (every token in `:root`, none twice in a block, every later block conditional). See `docs/internal-docs/design-tokens.md` § _Native theme tokens_.
- **No blur, static shadows only.** Only cards, raised elements and modals get one plain box shadow; nothing animates a shadow. Classic's gradients become solid token colours.
- **Density scales spacing only** (tokens named `padding`, `gap`, `margin`, `offset`), never touch targets. UI scale applies to every length and text size.
- **Reduced motion** makes every duration zero and `Theme::animates` false; the shell also sets gpui's `App::set_reduce_motion`, which stops `with_animation` and GPUI Kit's animations. Check `animates` before starting an animation: a zero-length repeating one never settles.
- **One window drives the breakpoints.** `Theme::sync_viewport` follows the first window that calls it and ignores the rest, so windows of different sizes cannot redraw each other in a loop. When that window closes, the next one to call it takes over. Between breakpoints it only compares a signature. Breakpoints use window pixels, before `ui_scale`. It needs a `Theme` global: rebuild the theme with `Theme::with_options` or `with_viewport` (they keep the owner and viewport), not `Theme::new`.
- **Fonts are explicit.** Text uses `fonts::UI_FAMILY`/`MONO_FAMILY`, so it looks the same on the GNOME and freedesktop runtimes; CJK and emoji fall back to fontconfig. Faces are static because gpui's Linux text system loads variable fonts only at their default weight. `scripts/gen-theme-fonts.sh` rebuilds them from the pinned releases (it keeps every `name` record, so Medium and SemiBold stay in the `Inter` family).
- **Primary buttons pick their text colour by WCAG contrast.** They rest on `AccentFill`, not `Accent` (white on the accent is 4.3:1, under AA), and high contrast takes dark text on the yellow (Classic's white on yellow fails AA). `styles::readable_on` and `styles::contrast_ratio` are public: the shell uses them to map GPUI Kit's foregrounds in `crosshook-ui/src/platform/kit_theme.rs`.

### Tests

- `theme::tests`: the table's shape, token values, `var()` and `color-mix()` after overrides, cascade specificity, breakpoints, every token under every condition, density, scale and reduced motion, and the gallery snapshot (`tests/snapshots/theme_gallery.txt`: every token and style value in the default, high-contrast and controller-mode variants, plus the default theme at 800×700 inside Classic's short-window blocks; refresh with `UPDATE_THEME_SNAPSHOTS=1` after reviewing the change). Pixel snapshots come with the gpui test harness (M1-24).
- `theme::gpui_tests`: a root view that calls `Theme::sync_viewport` while its window is resized across the breakpoints, the first window owning the breakpoints until it closes, and `with_options` and `with_viewport` keeping that owner.
- `theme::resolve::tests`: the `var()` arms for durations and shadows, which `tokens.rs` does not use yet, and the depth guard.
- `theme::fonts::tests`: each face's family and weight, the 1 MiB budget, the licence texts, and that `register` succeeds.
- `gallery::tests` (`--features gallery`): draws the gallery headless in each variant and toggles a switch from the keyboard.

```sh
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --features gallery -- theme gallery
cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-ui --features gallery -- --gallery
```

## Form primitives (`src/form/`, M1-17)

Controls for the ported forms, bound to `crosshook_view_model::Form<T>`. The primitives hold no form data. A screen passes each field's current value every frame and turns the `on_change` callback into `Form::edit`. `FieldStatus::of(&form, field)` reads that field's error (from `FormModel::validate` after a failed submit, or a backend `Validation { field }` error via `Form::apply_errors`) and whether it is dirty. Errors show only on touched fields.

| Primitive       | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| --------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Field`         | Label, required marker, help text, and the error (an `Alert`) under a control. An error replaces the help text; a `hint` is a second line that shows alongside the help and stays while the error does.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `Select`        | A pick list. Enter, Space, the gamepad's A or a click opens it. In a window whose root view attached `Overlays` the list opens as a list box overlay (`Overlays::open_listbox`) in the overlay focus zone: it stacks above an open modal or popover, focus moves to the selected option and returns to the trigger on close, Up, Down (D-pad), Home and End move between enabled options, letters jump by label, Enter, Space or A picks, and Escape, B, Tab or a press outside closes. LB/RB stay in the list. Without overlays (or when the overlay stack refuses the list) it opens inline with the trigger keeping focus: Up, Down, Home and End move the highlight, Enter commits, Escape or a click on the trigger closes. On a closed select typing picks the match at once, like a native select. |
| `Combobox`      | A select with a search field. Typing filters, prefix matches first. Down and Enter commit; Escape restores the selected label.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `NumberInput`   | `NumberSpec` (min, max, step, decimals) clamps and snaps to the step grid, and shows at least the step's decimals. Enter or blur commits typed text, and unparsable text reverts. Up, Down and the wheel (while focused) step it; in controller mode Left and Right step and Up and Down move focus.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `TabStrip`      | WAI-ARIA tabs, horizontal or vertical, with automatic activation. The arrows along the strip select and wrap, and skip disabled tabs. Home and End go to the first and last tab. The strip is one Tab stop: its selected tab. With a `TabScroll` (`.scroll(..)`), a horizontal strip in a column narrower than its tabs scrolls sideways: shift+wheel and touchpad scrolls move it and never reach the page, even at either end of the strip (a plain wheel stays with the page), and the focused tab, else the selected one, is scrolled into view when the focus, the selection, the tab count, the window width or the UI scale changes.                                                                                                                                                               |
| `KeyValueTable` | The env-var editor: add, remove and edit rows. `row_errors` flags duplicate names (case-sensitive, trimmed) and values without a name; a screen that validates the rows itself passes `cell_errors` instead, per cell. `on_change` must update the screen's rows (the next frame resets typed text otherwise); `on_blur` reports the cell that lost focus with the rows, as the persistence hook for blur saves (Classic's env vars), on top of `on_change`.                                                                                                                                                                                                                                                                                                                                              |
| `SecretInput`   | A masked field with a reveal toggle that reports a `Secret`, masked again when focus leaves both. `Secret`, `SecretInputState` and `SecretInput` all print `<redacted>` in `Debug`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `TextInput`     | A single-line field bound to a form value, with `on_change`, `on_blur` and `on_submit`. `Suggestions` offers rows under it while it has focus, through GPUI Kit's own `<input list>` popup: the options containing the typed text, case-insensitively, in order, minus the exact typed text. Down highlights, Up and Down move, Enter or a click puts the row's text in the field (reported like typing) and Enter on the typed text submits. A screen keeps one `Suggestions` per field, replaces its options with `set` when a lookup finishes, and attaches it with `TextInput::suggestions`. Nothing is offered for a disabled field, and nothing here does I/O.                                                                                                                                      |
| `Checkbox`      | A labelled check box on the focus layer with an optional code hint (`-f`). Stateless: `checked` in, `on_change(next)` out; Enter, Space, click and A toggle it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `OptionGroup`   | One catalog group (launch optimizations, command arguments): a legend, an optional warning banner and one row per option with a `Checkbox`, its description, pills and an info button whose tooltip (or, without overlays, accessible description) explains it. Plain `OptionRow` data in, `on_toggle(id, next)` out; no option id is known to the widget.                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `AutosaveChip`  | Saving, Saved and Not saved, from `AutosaveStatus::of(&form)`. It is a live status region and is not focusable.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |

Wiring:

- Call `form::bind_keys(cx)` once, after `focus::bind_keys`.
- Stateful primitives take a small entity for ephemeral UI state (whether the list is open, the highlight, the text being typed), for example `cx.new(|cx| ComboboxState::new(window, cx))`. The screen creates it once and keeps it.
- Text editing uses GPUI Kit's `InputState`, adopted by the focus layer with `Focusable::handle`. The app must run `gpui_component::init` (via `gpui_kit::init`).
- Callbacks are stored in those entities, so a screen captures itself weakly (`cx.weak_entity()`).

Every primitive is a `Focusable` with an accessible role, label and state (`aria_expanded`, `aria_selected`, numeric value, toggled). Their keys sit in key contexts deeper than the focus layer's, so they win only while their control is focused, and only while needed (an open list, a strip's own axis). A closed select leaves the arrows to spatial navigation. Controller mode (`ThemeOptions::controller_mode`) opens select lists at full height, lets Left and Right (the D-pad) step number fields while Up and Down leave them, and makes tabs and the table's buttons full touch-target size.

`Focusable::tab_stop(false)` removes a control from the Tab order while arrows still reach it, for roving groups such as the tab strip. Spatial scoring counts the offset across a move only as a tie-break when the two controls' spans overlap. Otherwise a full-width field straight below a small button would lose to a small control further away.

Gallery: `cargo run -p crosshook-widgets --features gallery --example form_gallery [-- --controller]` shows every primitive on one `Form`. `form::tests::gallery` snapshots the layout of its focus stops, in default and controller mode, to `tests/snapshots/form_gallery.txt`; regenerate it with `UPDATE_FORM_SNAPSHOTS=1`. The other `form::tests` modules drive each primitive with real keystrokes. `form_flow` covers Tab and arrow traversal across all of them, validation display after a failed submit (client and backend), tab switching, and that a typed secret never reaches `Debug` output.

## IME composition guard (`src/ime.rs`, M5-04)

`ime::guard_composition(element, &input)` wraps the element around a GPUI Kit `Input` or `Textarea`. While an input method has preedit text marked, Enter commits the composition without submitting the form, picking a combobox option or inserting a newline, and Escape removes the preedit without closing the surrounding dialog. With nothing marked, both keys pass through. Every text field here uses it (`TextInput`, `SecretInput`, key/value cells, `Combobox`, `NumberInput`, `MultilineField`), and so do `crosshook-ui`'s own Kit inputs (the Library search and the fallback path dialog). A new Kit input must be wrapped too. The guard does not cover xkb dead-key sequences, because gpui commits them before it dispatches the key, and gpui offers no way to reset the platform IME. The simulator tests start a composition with `form::tests::compose`.

## Motion, skeletons and selectable text (`src/motion/`, `src/skeleton/`, `src/selectable/`, M1-44)

- **Motion** (`motion`): one `MotionPreset` per Classic `@keyframes` rule (nine) plus the two token
  transitions (`Transition::Fast`, `Transition::Standard`). `animate` and `spin_svg` draw the final
  state, with no animation element, whenever `motion_allowed` is false: the theme's reduced motion
  (the `[ui]` preference; `auto` follows the portal's `reduced-motion` key, resolved in
  `crosshook-ui`'s bridge) or gpui's `reduce_motion`. Nothing here starts a timer, so a window with
  nothing animating requests no frames.
- **Skeletons** (`skeleton`): `Skeleton::block`, `line` and `card`, on the `SkeletonColorTo`
  token. The opacity shimmer runs only while the owner marks it `visible` and motion is allowed.
  The module docs hold the adoption table of Classic's skeleton sites and their native owners.
- **Selectable text** (`selectable`): read-only text with drag, Shift+click, Shift+arrows,
  Shift+Home/End and Ctrl+A selection, as one `Role::Text` focus stop. Ctrl+C and the optional
  context menu report the exact text to `on_copy`; the owner writes it through the shell's
  clipboard seam. Call `selectable::bind_keys` once per app. Many-row text uses `LogView`'s
  row-range selection instead; `LogView::on_copy` routes its copies through the same seam.

### Tests

`cargo test -p crosshook-widgets -- motion:: skeleton:: selectable::` covers every preference mode
on a fake clock (frame requests counted with `simulate_next_frame`), the 60 s idle gate, mouse and
keyboard selection through the real keymap, a 5,000-line copy from a virtualized log, and the
reduced-motion snapshot `tests/snapshots/selectable_skeleton_reduced.txt` (update with
`UPDATE_SELECTABLE_SNAPSHOTS=1`).

## Collapsible section (`src/collapsible/`, YAN-2950)

`collapsible::CollapsibleSection` is Classic's `CollapsibleSection`: a disclosure header (a chevron and the uppercase title over a hairline) and a body that folds away.

- **Stateless.** The owner passes `expanded` every frame and turns `on_toggle(next)` into its own state. `collapsible::Disclosure` keeps Classic's two open rules: `latched(default)` reads `defaultOpen` once, then the user's toggles win; `following(value)` follows a value (the gamescope body follows "enabled") until the user toggles, and starts following again when the value changes. Every owner passes its own default (Classic's `defaultOpen` defaults to open; here there is no implicit one), and reads a nested section's default outside its parent's body closure, since Classic mounts nested sections with their panel. Collapsed state is runtime-only, as in Classic, and never persisted.
- **Header.** One focus stop with the button role, the title (as given, not uppercase) as its name and the expanded state, which AT-SPI reports on toggle. A click, Enter, Space and the controller's A (sent as Enter by the shell) toggle it, and focus stays on the header. A header without `on_toggle` does nothing, and Classic's `meta` slot is not ported (no caller uses it). Inside a dialog, pass the modal's zone and `layer`.
- **Body.** Built through `body(|focus, window, cx| …)` only while expanded, so collapsed controls are neither focus stops nor in the accessibility tree. If an owner collapses a section whose body holds focus, `body_holds(|id| …)` (usually a prefix match on the body's focus ids) sends focus back to the header; without it the focus layer repairs focus onto some drawn control.
- **Motion.** None: the body shows on the toggle's own frame and nothing requests frames, so the reduced-motion preference has nothing to reduce.

`cargo test -p crosshook-widgets --lib collapsible` covers the open rules, Enter/Space and click toggles, the Tab order with the body open and closed, the header's accessible name and state with collapsed controls absent from the tree, focus kept on the header and handed back to it after an owner's collapse, and that a toggle asks for no animation frame.

## ProtonDB card and shared parts (`src/protondb/`, `src/parts.rs`, YAN-776)

`protondb::ProtonDbCard` is Classic's `ProtonDbLookupCard`: the tier badge, a stale badge, the summary, the banner, Open in ProtonDB and Refresh, the community recommendation groups (Copy, "Apply Suggested Env Vars") and the smart suggestions (Enable / Apply / Overwrite, Dismiss). The Launch Environment sub-tab uses it today; Hero Detail and the install review use it lookup-only.

- **Stateless.** `ProtonDbCard::new(prefix, &ProtonDbGuidance, now)` takes plain data from `crosshook-view-model` (`now` dates the relative ages; the crate has no clock), `trainer_version`, `editable`, `can_open`, and `on_refresh`, `on_open`, `on_copy(key, text)`, `on_apply(group, key)`, `on_accept(Acceptance)`, `on_dismiss(key)`. `build(focus, window, cx)` returns `None` while the state has no Steam App ID. The widget calls no service.
- **Lookup-only.** A control without a callback is not drawn. With no `on_apply`, `on_accept` and `on_dismiss` the card has no apply, enable, overwrite or dismiss control and no smart suggestions (they have nothing to act on).
- **Stale badge.** A `Warning` pill `Stale · <age>` (focus and element id `<prefix>.stale`, selector `pill:<text>`) next to the tier badge while the lookup is stale; the text comes from the view-model's `stale_badge`.
- **Untrusted text.** Everything ProtonDB sends goes through `text::one_line` before it is drawn or named. Ids: `<prefix>.tier`, `.state`, `.open`, `.refresh`, `.group.<n>.apply`, `.group.<n>.env.<m>.copy`, `.smart.env.<n>.accept` / `.dismiss`; the outer element is `<prefix>` with selector `section:ProtonDB Guidance`.
- **Overwrite confirmation.** `protondb::OverwriteDialog` is the body of the modal that confirms conflicting variables: every key with the current and suggested value, a per-key "Keep current" / "Use suggestion" choice (`choice_suffix(row, resolution)`), Cancel (`CANCEL`) and "Apply selected changes" (`CONFIRM`). The owner opens it with `Overlays::open_modal` while `pending_overwrite()` is set, builds it in the content closure from the current state, and opens the modal focused on `CANCEL`. Escape and B (the dialog policy has no outside-click dismissal) go through the owner's `on_dismiss`.
- **Shared parts.** `parts` holds the small drawing helpers the cards and sections share: `observed`, `text_line`, `status_line`, `alert_line`, `code_line`, `pill`, `banner`, `alert_banner`, `button` and `labelled_button`, with the debug selectors tests read (`pill:`, `banner:`, `status:`, `alert:`, `code:`). `observed` wraps an element for headless tests only with the `test-support` feature.

`cargo test -p crosshook-widgets --lib protondb` covers the tier and stale badges, the lookup-only card, every callback, inert controls while the profile cannot be edited, the sanitized text, and the dialog's rows, choices, Cancel and Confirm inside a real modal.
