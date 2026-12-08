# Native parity checklist — Host Tools

- Classic screen and route: `HostToolsPage` (`/host-tools`) — `components/host-readiness/*`, `hooks/useHostReadiness.ts`
- Native screen and route: `Route::HostTools` (`host-tools`), `screens/host_tools` (hero, capability tiles, toolbar, inventory, card) mounted by `shell/view/host_tools.rs`
- Tracking issue: YAN-791 (Linear), https://github.com/yandy-r/crosshook/issues/1016
- Fixture and test paths: `crosshook-view-model/src/testing/host_tools.rs` (parity fixture), `crosshook-view-model/src/host_tools/{model_tests,select_tests}.rs`, `crosshook-view-model/src/nags/probe_tests.rs`, `crosshook-ui/src/bridge/host_tools.rs` tests, `crosshook-ui/src/screens/host_tools/tests.rs`, `crosshook-ui/src/shell/view/host_tools/tests.rs`

## Behavior

- [x] Inventory Classic actions, keyboard shortcuts and navigation outcomes.
- [x] Exercise the main flow, loading, empty, error and recovery states.
- [x] Confirm persisted edits, offline behavior and startup with an unavailable store where applicable.
- [x] Record approved differences and link the decision.

Classic results reproduced on the parity fixture (eight tools, five capabilities): the 15 filter cases A–O (category with trim and lowercase, availability, case-insensitive substring search over name, id, category key, docs link, version, path, install command and alternatives; the category label is not searched), the Required/Optional grouping and tones, the four hero metrics with their labels and accents, the tile order (unavailable, degraded, available, then label), Classic `formatCount`, `formatCategoryLabel` and `formatRelativeTime`, the 24-hour Stale rule, and the loading, no-data, no-match, initial-error and refresh-error states.

Approved differences vs Classic (decided in https://github.com/yandy-r/crosshook/pull/1024 and its follow-up PR):

- One probe for the page and the banners: Refresh asks the shell's nag board to re-probe (the same `host-readiness` job), and the page re-reads the persisted snapshot when that probe answers. The page asks for a probe on its own only when nothing is cached or the snapshot is stale, once per visit. Classic's provider probed once per app start; the native board already does that.
- With the metadata store unavailable (nothing persisted after a probe), the page runs one live probe of its own so it still shows the host.
- The page also shows the platform status strip and the board's readiness nags for `Surface::HostTools` (YAN-904). The per-card Dismiss reminder goes through the same board, so a dismissal hides the reminder on every surface; the card then drops its install command, as Classic's post-dismiss refresh did.
- Copy feedback is a toast ("Command copied", "Path copied", "Install command copied") instead of a 2-second "Copied!" label. A command or path is offered for copying only when the sanitized text shown is exactly what is copied; a capability's Copy install hint shows only for a plain, non-blank command (Classic copied an empty string for hints with alternatives only).
- Hover tooltips are shown inline: the tool description under each card title and the Stale chip's explanation beside it.

## IPC and application services

| Classic command or event             | Payload or observable result                       | Native service, effect or event                                                                                   | Test                                                          |
| ------------------------------------ | -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| `get_cached_host_readiness_snapshot` | `CachedHostReadinessSnapshot` or `null`            | `OnboardingService::cached_host_readiness_snapshot` via `HostToolsPort::cached` (`Effect::LoadCached`)            | `screens/host_tools` first-paint and skeleton tests           |
| `get_capabilities`                   | `Capability[]`                                     | `OnboardingService::capabilities` (derived from the cached snapshot) in `HostToolsPort::cached`                   | `host_tools::app` conversion tests; capability tile test      |
| `check_generalized_readiness`        | `ReadinessCheckResult` (persisted as the snapshot) | the nag board's `NagsPort::load` (`Effect::Probe` → `NagBoard::retry_probe`); live fallback `HostToolsPort::live` | refresh, failure and live-fallback tests; `nags::probe_tests` |
| `probe_host_tool_details`            | `HostToolDetails` (in memory only)                 | `HostToolsService::tool_details` (`host-tool-details` job) via `Effect::ProbeDetails`                             | details test; `bridge::host_tools` flattening test            |
| `dismiss_readiness_nag`              | SQLite `readiness_nag_dismissals` row (90 days)    | `NagBoard::dismiss(NagId::Tool(id))` → `AppNags::dismiss`                                                         | dismiss reminder test                                         |
| shell `open(url)`                    | browser opens the docs link                        | `external_links::validate` + OpenURI portal (`platform::links::open_link`), refusal toast                         | card and tile docs tests (link seam fake)                     |
| `navigator.clipboard.writeText`      | exact command or path                              | `platform::clipboard::Clipboard` adapter                                                                          | copy tests (`MemoryClipboard`)                                |

- [x] Compare success, failure, cancellation and event ordering where applicable.
- [x] Verify writes through the application service and reload the result from the fixture store.

## Focus and zones

- [x] Record the initial focus and the Sidebar, Content, Inspector, and Overlay controls that exist on this screen.
- [x] Cover Tab and Shift+Tab, arrows, F6 and Shift+F6, and route focus restoration.
- [x] Cover disabled, hidden and removed controls, keyboard activation, and modal entry, containment and return.

Initial focus: `host-tools.refresh` (route default). Zones: Sidebar + Content. Content controls in Tab order: platform strip and nag banners (`nag.<key>.*`), Retry (`host-tools.retry`) when a refresh failed, capability tiles (`host-tools.capability.<i>.copy|docs`), Refresh checks, Category, Availability, Search, Clear filters (`host-tools.clear`), then each card (`host-tools.tool.<i>.guidance|details|copy|docs|dismiss|copy-path`). Tiles and cards are content-zone focusables in wrapping rows, so arrows and the D-pad move spatially between them. Disabled: Refresh while a probe runs, Clear filters without an active filter, filters while refreshing with no tools, Guidance without docs or install help, Details while its probe runs.

## Accessibility

- [x] Assert accessible role, name, value and state for important controls.
- [x] Record the expected announcement for validation, loading, or modal changes.
- [ ] Record real display, screen-reader, GPU or controller results when the port requires hardware testing. Link any follow-up.

Buttons carry their visible label as the accessible name; Guidance and Details toggles expose `aria-expanded`; Copy install hint describes "Copy install command for {distro}". Copies and refused links announce through their toasts. Headless note: the Flatpak run with gamescope and MangoHud missing and the controller and display checks were not run on the headless build server; they are filed as [YAN-3035](https://linear.app/itcn/issue/YAN-3035) (Needs Yandy).

## Snapshots

| Scenario                                | Fixture state and viewport           | Approved hash                                                                                   | CI evidence            |
| --------------------------------------- | ------------------------------------ | ----------------------------------------------------------------------------------------------- | ---------------------- |
| Host Tools route (placeholder replaced) | `nags-platform-banners-*` (YAN-3038) | Platform strip and nags over `tests/support/m3_nags.rs`, approved from the CI reference runners | PR CI headless UI runs |

- [x] Review the current image and the diff for each changed baseline.
