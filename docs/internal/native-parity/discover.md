# Native parity checklist — Discover + TrainerDiscovery modal

- Classic screen and route: `DiscoverPage` (`/discover`) — `TrainerDiscoveryPanel`, `components/discovery/*`, `ExternalResultsSection`
- Native screen and route: `Route::Discover` (`discover`), `screens/discover` + `screens/discover/modal.rs`
- Tracking issue: YAN-908 (Linear), https://github.com/yandy-r/crosshook/issues/1000
- Fixture and test paths: `crosshook-view-model/src/discovery/tests.rs`, `crosshook-ui/src/screens/discover/tests.rs`, `crosshook-ui/src/bridge/discovery.rs` tests

## Behavior

- [x] Inventory Classic actions, keyboard shortcuts and navigation outcomes.
- [x] Exercise the main flow, loading, empty, error and recovery states.
- [x] Confirm persisted edits, offline behavior and startup with an unavailable store where applicable.
- [x] Record approved differences and link the decision.

Approved differences vs Classic:

- Profile import stays on Browse (YAN-907); Discover rows Select a trainer (typed `SelectedTrainer`) instead of importing in place. Decided in PR https://github.com/yandy-r/crosshook/pull/1006.
- External links open only through the existing Rust allow-list + OpenURI portal; non-allow-listed hosts (most catalog sources today) are refused with a toast. The allow-list was not widened; Classic opened any URL via the Tauri shell plugin.
- The Trainer tab entry stores and displays the typed selection; it does not rewrite `trainer_path` (a catalog manifest is a community profile, not a trainer executable).

## IPC and application services

| Classic command or event                                        | Payload or observable result                            | Native service, effect or event                                                           | Test                                                                   |
| --------------------------------------------------------------- | ------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| `discovery_catalog`                                             | `CatalogPage` (entries, facets, totals, degraded)       | `DiscoveryService::catalog` via `DiscoveryEffect::LoadCatalog`                            | view-model reducer tests; `screens/discover` gpui tests                |
| `discovery_search_external`                                     | `ExternalTrainerSearchResponse` / offline `Unavailable` | `DiscoveryService::search_external` via `DiscoveryEffect::SearchExternal`                 | offline reducer test; service tests (existing)                         |
| settings save (`discovery_enabled`, `external_trainer_sources`) | TOML settings                                           | `SettingsService::update` via `SaveDiscoveryEnabled` / `SaveSources`                      | source add/remove reducer tests                                        |
| shell `open(url)`                                               | browser opens URL                                       | `external_links::validate` + OpenURI portal (`platform::links::open_link`), refusal toast | `crosshook-app` `external_links` unit tests; `bridge/dialogs_tests.rs` |

- [x] Compare success, failure, cancellation and event ordering where applicable.
- [x] Verify writes through the application service and reload the result from the fixture store.

## Focus and zones

- [x] Record the initial focus and the Sidebar, Content, Inspector, and Overlay controls that exist on this screen.
- [x] Cover Tab and Shift+Tab, arrows, F6 and Shift+F6, and route focus restoration.
- [x] Cover disabled, hidden and removed controls, keyboard activation, and modal entry, containment and return.

Initial focus: `discover.search` (route default). Zones: Sidebar + Content on the page; the modal's controls live in the Overlay zone, focus-trapped by the ModalStack; Escape and gamepad B close it via the modal dismiss policy.

## Accessibility

- [x] Assert accessible role, name, value and state for important controls.
- [x] Record the expected announcement for validation, loading, or modal changes.
- [ ] Record real display, screen-reader, GPU or controller results when the port requires hardware testing. Link any follow-up.

Headless note: real display, screen-reader, GPU and controller checks were not run on the headless build server; they are filed as a Linear follow-up in M4 (Needs Yandy).

## Snapshots

| Scenario                              | Fixture state and viewport | Approved hash                                                                                    | CI evidence            |
| ------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------- |
| Discover route (placeholder replaced) | existing snapshot suite    | n/a — no new baseline committed from the headless server (baselines are blessed on Ubuntu 24.04) | PR CI headless UI runs |

- [x] Review the current image and the diff for each changed baseline.
