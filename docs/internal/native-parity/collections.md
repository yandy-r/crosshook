# Native parity checklist — Collections

- Classic screen and route: the sidebar Collections section and its dialogs, with no route of their own: `context/CollectionsContext.tsx`, `components/collections/{CollectionsSidebar,CollectionAssignMenu,CollectionViewModal,useCollectionViewModalState,CollectionEditModal,CollectionImportReviewModal,CollectionLaunchDefaultsEditor}.tsx`, and the description-retry toast in `AppShell`. `BrowserDevPresetExplainerModal` is dev-only and is not ported.
- Native screen and route: the shell sidebar (`shell/view/collections/{mod,dialog,import,import_render}.rs`) and the view modal (`shell/view/collections/view/{mod,members,defaults,defaults_render,export}.rs`); the assign popover is the Library card menu's (`screens/library/collections.rs`, YAN-2722).
- Tracking issue: YAN-800 (Linear), https://github.com/yandy-r/crosshook/issues/1019. Manual follow-up: YAN-3043.
- Fixture and test paths: `crosshook-ui/src/screens/library/tests/collections/` (fake port `fake.rs`, scripted portal `chooser.rs`; `mod.rs`, `assign_input.rs`, `view.rs`, `defaults.rs`, `export.rs`, `import.rs`), `crosshook-ui/src/bridge/collections/tests.rs` (production port on the fixture app, golden file `crosshook-ui/tests/fixtures/collections/fixture-picks.crosshook-collection.toml`), `crosshook-ui/src/bridge/collection_import.rs` (defaults listing), `crosshook-view-model/src/library/{collections,collection_view,collection_defaults,collection_import}.rs`, `crosshook-app/src/services/collections/tests/{defaults_edit,export_file,import_apply}.rs`, `crosshook-core/src/metadata/collections_defaults_tests.rs`.

## Behavior

- [x] Inventory Classic actions, keyboard shortcuts and navigation outcomes.
- [x] Exercise the main flow, loading, empty, error and recovery states.
- [x] Confirm persisted edits, offline behavior and startup with an unavailable store where applicable.
- [x] Record approved differences and link the decision.

| Classic control                                                  | Native                                                                                                        | Status                       | Test                                                                                                            |
| ---------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Sidebar list (name, count), compact initial                      | `nav.collection.<id>` rows, `(n profiles)` name; initial in compact widths                                    | Ported                       | `sidebar_creates_and_renames_collections`; sidebar snapshots                                                    |
| New Collection CTA → `CollectionEditModal` (create)              | `nav.collections.new` → create dialog; duplicate names refused                                                | Ported                       | `sidebar_creates_and_renames_collections`, `escape_waits_for_a_pending_collection_write`                        |
| Import Preset CTA → file chooser → `CollectionImportReviewModal` | `nav.collections.import` → portal OpenFile → review                                                           | Ported                       | `collections::import::*`                                                                                        |
| Row click → `CollectionViewModal`                                | Row → view modal (count line, Edit, Close, search, members, Delete, Export Preset, Done)                      | Ported                       | `collections::view::*`                                                                                          |
| View: search (profile or game name)                              | Search field; Classic's `useLibraryProfiles` match                                                            | Ported                       | `the_search_filters_members_by_profile_or_game`; `collection_view` unit tests                                   |
| View: member card Launch / Edit / open                           | Member Open / Launch / Edit go where the Library card's go (Hero overview / launch options / profiles)        | Ported (approved difference) | `a_members_edit_goes_where_the_cards_edit_goes`                                                                 |
| View: Edit → `CollectionEditModal` (rename, description)         | Edit stacks the edit dialog on the view                                                                       | Ported                       | `sidebar_creates_and_renames_collections`                                                                       |
| View: two-step Delete collection                                 | `ConfirmSpec::destructive` stacked on the view (dialog map); arms after its delay                             | Ported (dialog map)          | `delete_asks_in_a_confirm_and_only_confirm_deletes`                                                             |
| View: Export Preset → save chooser → `collection_export_to_toml` | Portal SaveFile → `CollectionsService::export_to_file`                                                        | Ported                       | `collections::export::*`; `the_native_export_matches_the_classic_golden_file`                                   |
| `CollectionLaunchDefaultsEditor` (method, isolation, env rows)   | "Collection launch defaults" disclosure in the view; option buttons, env rows, Clear all / Reset draft / Save | Ported                       | `collections::defaults::*`; `collection_defaults` unit tests                                                    |
| Effective values with "inherited" indicators (issue scope)       | "Effective for <member>" with `collection` / `inherited` tags and Previous / Next                             | Added (issue scope)          | `effective_values_are_tagged_and_follow_the_member`; `defaults_round_trip_and_effective_values_equal_the_merge` |
| `CollectionAssignMenu` (card context menu, roving, Escape)       | Library card menu → Add to collection… (YAN-2722)                                                             | Ported                       | `collections::assign_input::*`, `rows_toggle_membership_and_focus_returns_to_the_card`                          |
| Description-retry toast (`AppShell`)                             | Typed toast with a Retry action; a failed retry raises it again                                               | Ported                       | `a_failed_description_retry_keeps_the_retry_toast`                                                              |
| Metadata store unavailable                                       | Collections hidden behind the "Collections unavailable" note; profiles still launch                           | Ported                       | `collections_empty_text` selector tests                                                                         |

Approved differences vs Classic (decided in the YAN-800 PRs):

- Member actions reuse the Library's detail callback instead of Classic's launch-then-navigate, so the view behaves like a Library card (https://github.com/yandy-r/crosshook/pull/1037).
- The edit dialog has no Delete, as in Classic; deleting is the view's, behind the dialog-map confirm.
- The defaults editor saves only its three fields: `CollectionsService::update_launch_defaults` keeps the stored optimizations, gamescope, trainer gamescope and MangoHud overrides (Classic resends the whole object), in one locked read-modify-write, and names the kept overrides in the editor (https://github.com/yandy-r/crosshook/pull/1038).
- Export goes through the shared `export_target` guard (absolute `.toml` outside CrossHook folders, regular files only, atomic, no folder creation, replace only when the chooser allowed it), and writes Classic's exact bytes (https://github.com/yandy-r/crosshook/pull/1039).
- **Import review lists every launch default the preset would store** (one `key = value` line each, empty tables included, unknown keys named as ignored), where Classic shows only "Defaults: included". Import applies the preview the user reviewed, not the file re-read from disk, and checks each ambiguous answer against that entry's candidates. Default values are sanitized but never cut, a second Import Preset is refused while a preview is still being read, and the taken-name check follows sidebar reloads (https://github.com/yandy-r/crosshook/pull/1040).

## IPC and application services

| Classic command or event                          | Payload or observable result                        | Native service, effect or event                                                       | Test                                                                                |
| ------------------------------------------------- | --------------------------------------------------- | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `collection_list`                                 | `CollectionRow[]`                                   | `CollectionsService::list` via `CollectionsPort::list`                                | `the_production_port_creates_and_toggles_memberships`                               |
| `collection_create`                               | new id                                              | `CollectionsService::create`                                                          | same                                                                                |
| `collection_rename`                               | —                                                   | `CollectionsService::rename`                                                          | `sidebar_creates_and_renames_collections` (fake)                                    |
| `collection_update_description`                   | —                                                   | `CollectionsService::update_description`                                              | `a_failed_description_retry_keeps_the_retry_toast` (fake)                           |
| `collection_delete`                               | —                                                   | `CollectionsService::delete`                                                          | `delete_asks_in_a_confirm_and_only_confirm_deletes` (fake)                          |
| `collection_add_profile` / `_remove_profile`      | —                                                   | `CollectionsService::{add,remove}_profile` via `set_member`                           | `the_production_port_creates_and_toggles_memberships`                               |
| `collection_list_profiles`                        | member names                                        | `CollectionsService::list_profiles` via `members`                                     | `defaults_round_trip_and_effective_values_equal_the_merge`                          |
| `collections_for_profile`                         | rows                                                | `CollectionsService::collections_for_profile` via `assignment`                        | `the_production_port_creates_and_toggles_memberships`                               |
| `collection_get_defaults`                         | `CollectionDefaults` or `null`                      | `CollectionsService::get_defaults` via `defaults`                                     | `defaults_round_trip_and_effective_values_equal_the_merge`                          |
| `collection_set_defaults`                         | —                                                   | `CollectionsService::update_launch_defaults` via `save_defaults` (keeps other fields) | same; `tests/defaults_edit.rs`                                                      |
| launch path `apply_collection_defaults`           | effective profile                                   | `profiles.load` + `CollectionsService::apply_defaults` via `effective`                | same (asserts equality with `CollectionsService::resolve`)                          |
| `collection_export_to_toml`                       | preset file                                         | `CollectionsService::export_to_file` via `export`                                     | `the_native_export_matches_the_classic_golden_file`; `tests/export_file.rs`         |
| `collection_import_from_toml`                     | `CollectionImportPreview`                           | `CollectionsService::import_from_toml` via `preview_import` (kept for apply)          | `import_applies_the_reviewed_preview_not_the_file_on_disk`                          |
| `applyImportedCollection` (Classic orchestration) | create + description + defaults + members, rollback | `CollectionsService::apply_import` via `apply_import`                                 | `tests/import_apply.rs`; `import_applies_the_reviewed_preview_not_the_file_on_disk` |

- [x] Compare success, failure, cancellation and event ordering where applicable.
- [x] Verify writes through the application service and reload the result from the fixture store.

## Playwright scenarios (`tests/collections.spec.ts`)

| Scenario                                                              | Native test                                                                                          |
| --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| create collection flow via sidebar CTA                                | `sidebar_creates_and_renames_collections`                                                            |
| open and close CollectionViewModal                                    | `a_row_opens_the_view_and_escape_returns_to_the_row`                                                 |
| assign menu opens on library card context menu and keyboard navigates | `the_assign_popover_roves_wraps_and_closes_with_escape`                                              |
| import preset flow (review dialog, Escape)                            | `import_preset_opens_the_review_and_escape_writes_nothing` (the browser-dev explainer is not ported) |

## Focus and zones

- [x] Record the initial focus and the Sidebar, Content, Inspector, and Overlay controls that exist on this screen.
- [x] Cover Tab and Shift+Tab, arrows, F6 and Shift+F6, and route focus restoration.
- [x] Cover disabled, hidden and removed controls, keyboard activation, and modal entry, containment and return.

Sidebar: rows, New Collection, Import Preset (only with a file chooser). View modal: initial focus on Edit; Escape / B return focus to the row; dismissal is refused while a delete, export or defaults save (and its re-read) is in flight. Create / edit dialog: initial focus on Name; Escape refused while a write is pending. Import review: initial focus on the name; Import is disabled (skipped by traversal) until a name is set, not taken, and every ambiguous entry is answered. Assign popover: arrows rove and wrap, Escape / B return to the card; controller-only operation is tested through the synthetic gamepad channel.

## Accessibility

- [x] Assert accessible role, name, value and state for important controls.
- [x] Record the expected announcement for validation, loading, or modal changes.
- [ ] Record real display, screen-reader, GPU or controller results when the port requires hardware testing. Link any follow-up. → YAN-3043.

Hardware pass on g7 (2026-12-05, [YAN-3043](https://linear.app/itcn/issue/YAN-3043); record in [m4-health-and-collections.md](../native-desktop-e1/m4-health-and-collections.md)): Flatpak Export Preset and Import Preset through the GNOME portals passed (the native and Classic exports are byte-identical, an existing file is only replaced after the chooser asks, the review lists every default, Cancel creates nothing). Orca announced the view modal, `Method native, selected` and the import review's choice buttons. The controller-only assign popover and view modal passed with a virtual uinput pad; physical controller presses and the Steam Deck were not run, so the box stays open.

Member buttons are named with their profile (`Edit alpha`), option buttons carry their state (`Method native, selected`), env fields are named by their key, and errors are `Role::Alert`. Every string read from a preset file or the store is drawn through `crosshook_widgets::text::one_line` (control and invisible characters removed, length bounded with a visible `…`).

## Snapshots

| Scenario                 | Fixture state and viewport                                            | Approved hash | CI evidence         |
| ------------------------ | --------------------------------------------------------------------- | ------------- | ------------------- |
| Sidebar with collections | existing sidebar baselines (no collections host in snapshot fixtures) | unchanged     | Native UI snapshots |

- [x] Review the current image and the diff for each changed baseline.
