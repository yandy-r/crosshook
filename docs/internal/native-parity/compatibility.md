# Native parity checklist: Compatibility

- Classic screen and route: `src/components/pages/CompatibilityPage.tsx` (`compatibility`), with `components/CompatibilityViewer.tsx`, `hooks/useCommunityProfiles.ts`
- Native screen and route: `crates/crosshook-ui/src/screens/compatibility/` (`Route::Compatibility`), built on its first visit by `crates/crosshook-ui/src/shell/view/compatibility.rs`; view-model `crates/crosshook-view-model/src/compatibility/`; bridge `crates/crosshook-ui/src/bridge/community/reports.rs`
- Tracking issue: Linear YAN-776 (GitHub #1009). The ProtonDB card and its overwrite confirmation shipped in PR #1015 (their rows live in [launch.md](launch.md), summarized below); this checklist covers the page. The Proton tab was removed from both UIs in YAN-3403: Proton versions are installed and managed in the [Proton Manager](proton-manager.md) only
- Fixture and test paths: `crates/crosshook-view-model/src/compatibility/tests.rs` (`testing::Script`), `crates/crosshook-ui/src/screens/compatibility/tests.rs` (the page over a fake port), `crates/crosshook-ui/src/shell/view/compatibility/tests.rs` (the real shell), `crates/crosshook-ui/src/bridge/community/reports.rs` (the production port over a seeded tap workspace on the fixture app)

Status legend: **Ported** (same behaviour), **Deferred** (not drawn; owned by the named PR), **Differs** (approved difference, reason given).

## Behavior

- [x] Inventory Classic actions, keyboard shortcuts and navigation outcomes.
- [x] Exercise the main flow, loading, empty, error and recovery states.
- [x] Confirm persisted edits, offline behavior and startup with an unavailable store where applicable.
- [x] Record approved differences and link the decision.

Nothing is persisted: the three filters and the section open states are runtime-only (Classic keeps them in React state). The reports come from the subscribed tap workspaces on disk (`CommunityService::list_profiles`, no network and not gated by Offline mode, as in Classic), so the page works offline.

Approved differences vs Classic:

- Filtering runs off the keystroke path: the view-model returns `Effect::Filter`, the screen runs the pure filter on gpui's background executor over a pre-lowercased snapshot and drops a stale generation (Classic's `useDeferredValue`). A blank filter shows every report at once.
- The results are a virtualized list of measured cards in a fixed-height viewport (the page scrolls around it) instead of a CSS grid, so thousands of reports build only what is in view.
- The Results section's header "meta" (`{f} of {n} entries`) is not repeated: `CollapsibleSection` has no meta slot and the same count is the viewer header's chip.
- The source line is Classic's `selectPreview` of the tap URL and the manifest path, which reads "{tap} +1" for every card; kept for parity.
- A platform tag that flattens to nothing and a description that is only whitespace (or flattens to nothing) are not drawn, where Classic would draw an empty chip or an empty paragraph. A card's accessible name lists its platforms, versions, author, description and source, because the list item's label replaces its content for a screen reader.
- A report's id includes the tap branch (one repository can be subscribed on two branches), and the cards are keyed by position as well, so the same manifest listed twice never collides. After a reload the cards keep the previous reports together with their positions until the filter pass over the new reports answers, so old positions are never applied to new reports.
- Classic refetches when its hook mounts and when a sync finishes; there is no "sync finished" app event, so the native page reads again on every route entry and, while the route is showing, on a lagged app bus (`UiEvent::Resync`). There is no polling.

## Controls

| Classic control                                                                                                                | Native                                                                                                                                    | Status  | Test / note                                                                                                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Header eyebrow "Compatibility hub", title, description                                                                         | the hub panel, texts verbatim                                                                                                             | Ported  | `the_page_is_the_trainer_reports_under_the_hub_header`                                                                                                                                     |
| Status pill (Syncing / inline errors / "{n} trainer report(s) indexed" / "No trainer reports…")                                | `compatibility.pill.status`                                                                                                               | Ported  | `the_status_pill_reads_loading_error_count_or_nothing_indexed` (view-model); `loading_wins_over_everything_until_the_reports_arrive`                                                       |
| Pill "Profiles: …"                                                                                                             | `compatibility.pill.profiles`                                                                                                             | Ported  | `the_page_is_the_trainer_reports_under_the_hub_header`                                                                                                                                     |
| Trainer database heading, count chip "{f} of {n} entries"                                                                      | the viewer panel and `compatibility.count` pill                                                                                           | Ported  | `typing_narrows_the_cards_once_the_background_pass_answers`                                                                                                                                |
| "Filters" collapsible section (open)                                                                                           | `CollapsibleSection` `compatibility.section.filters`, open until toggled (runtime-only)                                                   | Ported  | `filters_and_results_start_open_and_fold_on_demand`                                                                                                                                        |
| Game / Trainer / Platform inputs, placeholders "Filter by …", datalist suggestions                                             | `TextInput` with `Suggestions`: unique, trimmed, sorted values of the reports                                                             | Ported  | `typing_narrows_…`; `suggestions_are_unique_trimmed_and_sorted_without_regard_to_case` (view-model)                                                                                        |
| Filter semantics (trim, case-insensitive substring, platform matches any tag, deferred)                                        | `SearchIndex::filter`, generation-guarded                                                                                                 | Ported  | `the_filter_trims_ignores_case_and_matches_any_platform_tag`, `a_stale_pass_is_dropped`, `a_long_report_list_filters_without_stalling_an_update`                                           |
| "Results" collapsible section                                                                                                  | `compatibility.section.results`                                                                                                           | Ported  | `filters_and_results_start_open_and_fold_on_demand`                                                                                                                                        |
| Loading "Loading compatibility data..." (wins over error and empty)                                                            | status line `compatibility.loading`                                                                                                       | Ported  | `loading_wins_over_everything_until_the_reports_arrive`, `results_follow_loading_then_error_then_empty_then_cards`                                                                         |
| Error (danger text)                                                                                                            | alert line `compatibility.error`; a retry (route entry) recovers                                                                          | Ported  | `a_failed_read_shows_the_error_inline_and_a_retry_recovers`                                                                                                                                |
| Empty "No indexed community compatibility entries are available yet." (also when filters hide all)                             | status line `compatibility.empty`                                                                                                         | Ported  | `nothing_indexed_shows_the_empty_message`, `typing_narrows_…`                                                                                                                              |
| Result card: game, "trainer • version", rating badge, platform chips, Game / Proton / By chips, description, muted source line | one card per report; rating tone unknown neutral, broken danger, partial warning, working success, platinum info; text through `one_line` | Ported  | `a_card_shows_the_report_with_untrusted_text_flattened`, `rating_badges_use_classics_tones`, `ratings_and_trainer_lines_read_like_classic`                                                 |
| Select / Import buttons                                                                                                        | not drawn                                                                                                                                 | Ported  | Classic's page passes no `onSelectEntry` / `onImportEntry`, so it draws neither                                                                                                            |
| Refetch on mount                                                                                                               | on mount, on every route entry and on `UiEvent::Resync`                                                                                   | Differs | `entering_the_route_again_reads_the_reports_again`, `bridge/community/reports.rs` `a_lagged_app_bus_reads_the_reports_again`, `a_resync_refetches_and_coalesces_while_a_read_is_in_flight` |
| ProtonDB card (tier badge, summary, suggestions with apply / dismiss, ProtonDB links, copy) and the stale badge with its age   | `crosshook_widgets::protondb::ProtonDbCard`, exported for Hero Detail (M4-14); rows in [launch.md](launch.md)                             | Ported  | PR #1015: widgets `protondb::tests`, launch sub-tab `protondb` tests                                                                                                                       |
| Overwrite confirmation (conflicting keys with current and suggested values; Cancel leaves the profile untouched)               | modal-stack `OverwriteDialog`; accept through `ProfileWriter::accept_protondb_suggestion` with env-safety re-validation                   | Ported  | `cancel_closes_the_modal_and_leaves_the_profile_untouched`, widgets `protondb::overwrite_tests`, app `unsafe_env_suggestions_are_rejected_without_disk_or_event_effects`                   |

## IPC and application services

| Classic command or event       | Payload or observable result                              | Native service, effect or event                                                                        | Test                                                                                                              |
| ------------------------------ | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------- |
| `community_list_profiles`      | `CommunityProfileIndex` entries, each manifest's metadata | `CommunityService::list_profiles` via `ReportsPort::reports` (`AppCommunity`) → `Effect::FetchReports` | `the_production_port_lists_the_subscribed_workspaces_manifests` (bridge, fixture app with a seeded tap workspace) |
| (none: Classic polls its hook) | reports read again                                        | route entry and `UiEvent::Resync` → `Intent::Load` / `Intent::Resync`                                  | shell and screen tests above                                                                                      |

- [x] Compare success, failure, cancellation and event ordering where applicable.
- [x] Verify writes through the application service and reload the result from the fixture store. The page writes nothing.

## Focus and zones

- [x] Record the initial focus and the Sidebar, Content, Inspector, and Overlay controls that exist on this screen.
- [x] Cover Tab and Shift+Tab, arrows, F6 and Shift+F6, and route focus restoration.
- [x] Cover disabled, hidden and removed controls, keyboard activation, and modal entry, containment and return.

Initial focus: `compatibility.section.filters` (route default, `the_compatibility_route_hosts_the_native_page_and_draws_its_default_focus`, and the all-route gamepad contract in `shell/view/gamepad_tests/contract.rs`). Zones: Sidebar and Content; no inspector and no modal. Tab order: the Filters header and its three inputs, the Results header, the card list (one stop; the arrows, Page Up/Down and Home/End move its cursor). A collapsed section removes its controls from the focus order; folding Filters while an input holds focus returns focus to its header.

## Accessibility

- [x] Assert accessible role, name, value and state for important controls.
- [x] Record the expected announcement for validation, loading, or modal changes.
- [ ] Record real display, screen-reader, GPU or controller results when the port requires hardware testing. Link any follow-up.

The loading, empty and placeholder lines are `status` nodes (polite) and the error is an `alert`. Cards are list items with position and set size, named by game, trainer and rating. Real display, screen-reader and controller checks were not run on the headless build server.

## Snapshots

| Scenario                  | Fixture state and viewport | Approved hash                                                                 | CI evidence            |
| ------------------------- | -------------------------- | ----------------------------------------------------------------------------- | ---------------------- |
| Compatibility route (new) | none                       | n/a: no baseline committed from the headless server (blessed on Ubuntu 24.04) | PR CI headless UI runs |

- [x] Review the current image and the diff for each changed baseline.
