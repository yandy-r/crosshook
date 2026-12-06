# Native parity checklist — Health

- Classic screen and route: `HealthDashboardPage` (`/health`) — `components/pages/health-dashboard/*`, `components/{HealthBadge,OfflineReadinessPanel,OfflineStatusBadge,OfflineTrainerInfoModal}.tsx`, `hooks/{useProfileHealth,useOfflineReadiness}.ts`
- Native screen and route: `Route::Health` (`health`), `screens/health` (overview, table, details, offline, trainer_info, panels) mounted by `shell/view/health.rs`
- Tracking issue: YAN-783 (Linear), https://github.com/yandy-r/crosshook/issues/1017; hardware follow-up [YAN-3042](https://linear.app/itcn/issue/YAN-3042)
- Fixture and test paths: `crosshook-view-model/src/health/{tests,favorites_tests,versions_tests,offline_tests}.rs` and the inline tests of `health/{table,offline,signals}.rs`, `crosshook-ui/src/bridge/health.rs` tests, `crosshook-ui/src/screens/health/{tests.rs,tests/offline.rs}`, `crosshook-app/src/services/health/tests.rs`

## Behavior

- [x] Inventory Classic actions, keyboard shortcuts and navigation outcomes.
- [x] Exercise the main flow, loading, empty, error and recovery states.
- [x] Confirm persisted edits, offline behavior and startup with an unavailable store where applicable.
- [x] Record approved differences and link the decision.

Classic results reproduced on the parity fixture:

- **Sort**: every column but Source, with favorites pinned first in both directions. The default is status descending; status ties break on name, and the other columns use a stable sort.
- **Status filter pills** with their counts.
- **Search**: case-insensitive name search, debounced 150 ms.
- **Offline column**: the merged readiness. The report's brief wins, then the scanned or cached report, then a checks-only placeholder. It sorts by score, with -1 for a profile without one.
- **Summary cards** with their trends against the session's previous snapshots.
- **Status cell**: "(cached Nd ago)" for snapshots over 7 days old.
- **Panels**: issue breakdown, recent failures, launcher drift and community import health.
- **Version scan**: Check All Versions with `done/total` progress, and the startup version scan's line (running, then scanned and mismatch counts) from the startup report and its finished event (YAN-777, see [Version tracking](version-tracking.md)).
- **States**: the cached first paint, the degraded (metadata unavailable) banner, and the failure alert with Retry.

Approved differences vs Classic (decided in https://github.com/yandy-r/crosshook/pull/1025, #1034 and the offline PR):

- **Health scan progress is indeterminate.** "Checking profile health…" shows while Re-check All runs; the core batch reports no per-profile progress. The version scan shows `done/total`.
- **Controller Y is not Re-check.** Y is the shell-wide context-menu intent. Re-check All is the route's default focus and is activated with A.
- **The offline trainer dialog opens from the offline badge in a profile's details**, not from the profile editor's "Offline help". As YAN-783 asks, it adds to Classic's Aurora and WeMod help:
  - the trainer type and what it means offline;
  - what limits the profile;
  - the offline requirements;
  - trainer hash verification (Verify trainer hash);
  - Copy details;
  - a link to the user guide (`docs/features/offline-trainers.doc.md`).
    A successful verify re-checks the profile, so its badge follows.
- **Fix Proton Paths opens the Proton Manager's migration review**, its native home.
- **`locale_cmp` approximates `localeCompare`** (case-folded, lowercase first), which matches ICU on the fixture's names.

## IPC and application services

| Classic command or event                              | Payload or observable result       | Native service, effect or event                                                                               | Test                                     |
| ----------------------------------------------------- | ---------------------------------- | ------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| `batch_validate_profiles`                             | `EnrichedHealthSummary`            | `HealthService` batch (`health-batch` job) via `HealthPort::batch` (`Effect::Batch`)                          | Re-check All and newest-batch tests      |
| `get_profile_health`                                  | `EnrichedProfileHealthReport`      | `HealthService::profile_health` via `HealthPort::single` (`Effect::Single`)                                   | row re-check and superseded-result tests |
| `get_cached_health_snapshots`                         | `CachedHealthSnapshot[]`           | `HealthService::session_snapshots` via `HealthPort::cached`                                                   | cached first paint, baseline test        |
| startup report `jobs.health` / `startup-job-finished` | startup batch                      | `StartupHealth` via `HealthPort::startup`; `UiEvent::StartupJobFinished(Health)`                              | first paint and startup tests            |
| `get_cached_offline_readiness_snapshots`              | `CachedOfflineReadinessSnapshot[]` | `HealthService` via `HealthPort::offline_cached`                                                              | `offline_tests`                          |
| `batch_offline_readiness`                             | `OfflineReadinessReport[]`         | `OfflineService::batch_readiness` via `HealthPort::offline_scan`, once per page after the readiness job       | `offline_tests`                          |
| `get_trainer_type_catalog`                            | `TrainerTypeEntry[]`               | `OfflineService::trainer_type_catalog` plus `is_steam_deck` via `HealthPort::trainer_types`                   | dialog tests                             |
| `verify_trainer_hash`                                 | `HashVerifyResult`                 | `OfflineService::verify_trainer_hash` via `HealthPort::verify_hash`                                           | verify test                              |
| `check_version_status`                                | version status in metadata         | `HealthPort::check_version` (`Effect::CheckVersion`)                                                          | `versions_tests`                         |
| `version-scan-complete`                               | startup scan counts, re-validate   | `HealthPort::startup_version_scan`; `UiEvent::StartupJobFinished(VersionScan)` → `StartupVersionScanFinished` | `versions_tests`, health screen tests    |
| `profiles-changed`                                    | favorites, renames, edits          | `UiEvent::ProfilesChanged` → background batch; favorites only → `FavoritesChanged`                            | favorites tests                          |
| clipboard / shell `open(url)`                         | copy, browser                      | `Clipboard` adapter; `platform::links::open_link` allow-list                                                  | dialog Copy and guide test               |

- [x] Compare success, failure, cancellation and event ordering where applicable.
- [x] Verify writes through the application service and reload the result from the fixture store.

## Focus and zones

- [x] Record the initial focus and the Sidebar, Content, Inspector, and Overlay controls that exist on this screen.
- [x] Cover Tab and Shift+Tab, arrows, F6 and Shift+F6, and route focus restoration.
- [x] Cover disabled, hidden and removed controls, keyboard activation, and modal entry, containment and return.

Initial focus: `health.recheck-all` (route default). Content controls in order:

1. Re-check All, Check All Versions and the actions.
2. The status pills (`health.filter.*`) and the search (`health.search`).
3. The table: header sort buttons `health.table.sort.<n>`, then the rows `health.table.rows`. Enter on a row toggles its details.
4. The details: the offline badge `health.offline.badge`, Re-check `health.recheck` and Fix `health.fix`.
5. The collapsible panels.

The offline trainer dialog takes focus on Close. Tab stays inside it, and Escape, B or Close close it.

## Accessibility

- [x] Assert accessible role, name, value and state for important controls.
- [x] Record the expected announcement for validation, loading, or modal changes.
- [ ] Record real display, screen-reader, GPU or controller results when the port requires hardware testing. Link any follow-up.

- The offline badge is a button named with Classic's badge text, e.g. "Offline readiness: ready, score 85 of 100. Show offline trainer info".
- The details are a named region and the offline section a named group.
- Re-check All announces its result.
- Hardware pass on E1 (Hyprland, 2026-12-05, [YAN-3042](https://linear.app/itcn/issue/YAN-3042); record in [m4-health-and-collections.md](../native-desktop-e1/m4-health-and-collections.md)):
  - G4 `health_scroll` over the seed-42 500-profile fixture at 180.06 Hz: p95 5.557 ms at the Library's 4 ms wheel cadence (one refresh period, 5.554 ms); the runner's standard 33 ms cadence gives p95 38.89 ms, which echoes the input ([YAN-3245](https://linear.app/itcn/issue/YAN-3245)).
  - G6 during Re-check All (6 batches of 500 profiles): 0 UI-thread stalls over 16 ms; the 40 ms positive control was caught.
  - Keyboard order, F6, sort/filter/search against Classic, the offline dialog (containment, Escape, Verify trainer hash, Copy details, guide through the portal), reduced motion idle (0 frames in 30 s) and the 960 px window passed. The run fixed the bench probe ([YAN-3240](https://linear.app/itcn/issue/YAN-3240)) and Re-check All losing focus ([YAN-3241](https://linear.app/itcn/issue/YAN-3241)); follow-ups [YAN-3244](https://linear.app/itcn/issue/YAN-3244) (narrow table scrolling) and [YAN-3246](https://linear.app/itcn/issue/YAN-3246) (Verify focus).
  - Not run: physical controller presses (D-pad, B; a virtual uinput pad passed) and the Steam Deck.

## Snapshots

| Scenario                            | Fixture state and viewport | Approved hash                                                                                    | CI evidence            |
| ----------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------- |
| Health route (placeholder replaced) | none yet                   | n/a — no new baseline committed from the headless server (baselines are blessed on Ubuntu 24.04) | PR CI headless UI runs |
