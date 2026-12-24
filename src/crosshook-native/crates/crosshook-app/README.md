# crosshook-app

Application layer for CrossHook: an owner handle (`App`) that owns (or
borrows) a Tokio runtime, exposes a bounded event bus, spawns cancellable
background work, and hosts toolkit-independent services over `crosshook-core`
stores. It is the seam between `crosshook-core` and UI shells (Tauri today,
native UI later). It contains **no UI toolkit dependency**; shells enter
through the two-phase `bootstrap` contract below (`pre_runtime` →
`App::bootstrap`).

## Design

| Piece        | What it is                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `App`        | Cloneable owner handle. Last-clone drop cancels app tasks and (owned) shuts the runtime down with `shutdown_background`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `App::spawn` | Eagerly spawns on the app runtime; returns a `Send + 'static` future usable from any executor. Shutdown resolves it to `Cancelled`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `EventBus`   | Bounded broadcast bus; slow subscribers get `AppEvent::Resync { missed }` and the retained tail. `#[non_exhaustive]`: `Resync`, `StartupJobFinished { job: StartupJobKind }` (published after a startup job's result is stored in the report), `ProfilesChanged { reason: ProfileChangeReason, names, origin }` (published by `ProfileWriter` after a profile write persisted; Tauri bridges it to `profiles-changed`, and emits `{reason:{kind:"saved"},names:[]}` on `Resync`), and the counts-only scan completions `HealthScanCompleted { total, healthy, stale, broken }`, `OfflineReadinessScanCompleted { total_profiles }` and `VersionScanCompleted { scanned, mismatches }` (each published right after the matching `StartupJobFinished`, on success only; the Tauri bridge does not re-emit them), and `SessionStarted { session_id, profile_name, kind, seq }` / `SessionExited { session_id, profile_name, kind, code, signal, seq }` (published by the launch session registry inside its lock, in `seq` order; Tauri bridges them to `launch-session-changed` and emits `{kind:"resync"}` on `Resync`). |
| `AppError`   | Sanitized presenter error: stable `AppErrorKind` + message with home paths redacted. Panic payloads and store paths never leak.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `presenter`  | Public `sanitize_display_path_with_home` for redacting `$HOME` in displayed paths.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `ipc`        | The Classic (Tauri) wire contract without any toolkit: `AppSettingsIpcData`, the session-changed and running-sessions DTOs, the startup-bridge mapping (`startup::wire_events`), the launch relay mapping and payloads, `RunCommandError` and the run-executable, update, prefix-dep and protonup progress payloads, `batch_lines`, and the `WireEvent` (name + serialized JSON) a shell forwards to its emitter. Fixtures under `src/ipc/fixtures/` pin the JSON. `src-tauri/src/event_bridge.rs` only subscribes and emits; the module leaves with `src-tauri`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `bench`      | Startup-benchmark hooks (`CROSSHOOK_BENCH*`): the env decision, replay-plan validation, the one-shot monotonic `READY` marker (`signal_ready`) and the paced log replay (`replay_log`), the `CROSSHOOK_BENCH_SCENARIO` allowlist (`active_scenario`; the G5 `health_table` and G4 `health_scroll` health-page scenarios send `health_ready`/`health_rows_too_few` marks; `replay_scroll` defers the replay: READY parks the plan, the shell takes it with `take_deferred_replay` after `bench_begin` and runs `replay_after_go`, which waits for a runner-sent `GO\n` on stdin (bounded `poll(2)` thread, 120 s) and brackets the replay with `BENCH_REPLAY <ns> start                                                                                                                                                                                                                                                                                                                                                                                                                                                  | done <lines>`) and the validated `BENCH_BEGIN`/`BENCH_MARK`/`BENCH_CLOCK` stderr markers (`bench_begin`, `bench_mark`, `bench_clock`; closed phase set, bounded `seq`/time, per-process cap), and the pre-`READY` `BENCH_WAITING: window not presented`/`window presented again` notices (`report_presentation`; changes only). Inert unless `CROSSHOOK_BENCH=1`. |
| `services`   | Async services below. Blocking store I/O runs in `spawn_blocking`; panics and cancellations map to `AppError`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |

Limits: non-abortable blocking work inside spawned tasks is unsupported (tasks
are dropped at shutdown); callers must not capture an `App` clone inside a
never-ending task (it retains the owner and prevents shutdown). Dropping the
future returned by `App::spawn` does not cancel the task: it detaches and runs
until it completes or the app shuts down.

## Bootstrap

Startup is a typed, two-phase ordering contract in `bootstrap`. Shells must
run Phase A first; Phase B consumes its token, so skipping Phase A is a
compile error.

1. **Phase A** — `pre_runtime(PreRuntimeOptions) -> Result<PreRuntime, BootstrapError>`:
   synchronous, before any Tokio runtime, GTK, or thread spawned by CrossHook. Fixed order: single-instance lock (step 0; see
   _Single instance_) → Flatpak gate (+ XDG override in host-XDG shared mode)
   → first-run Flatpak migration (isolated mode only) → legacy Tauri app-id
   migration → UI `EnvPolicy` hook. Environment mutation happens only here,
   checked with a `Threads:` read; a multi-threaded entry (for example threads
   from preloaded libraries such as the Steam overlay) is logged and recorded
   as `Degraded("multi-threaded at entry")` on the env step, but every step
   still runs. `/proc` unreadable proceeds with a warning. Migration failures are
   best-effort: recorded in the report, never fatal.
2. **Phase B** — `App::bootstrap(pre, BootstrapOptions) -> Result<(BootstrappedApp, StartupReport), BootstrapError>`:
   consumes the token and initializes in a fixed order (runtime → instance
   bus name → settings store → logging → remaining stores → catalogs → metadata reconciliation →
   nag sync), then schedules the startup jobs. Fatal failures are typed
   `BootstrapError`s (`StoreInit`, `Runtime`, `AlreadyRunning`) — never
   `process::exit`. Degraded facilities (metadata DB, unreadable settings,
   logging) continue and are flagged in the report; an unusable run-log
   directory is only logged and surfaces when a job needs a log.

### Step log

Every step of both phases appends one `StepRecord { step, outcome }` to a
shared `StepLog`, including skipped steps, so one canonical order holds in
every mode. `PreRuntime::steps()` exposes Phase A's log and
`BootstrappedApp::bootstrap_steps()` the combined log; `verify_pre_runtime_order()` is
the shared Phase-A order checker. The full sequence (18 steps) is asserted in
`tests/bootstrap_report.rs`.

### Startup report

`StartupHandle::snapshot()` (also `BootstrappedApp::startup_report()`, served by the
`get_startup_report` command) returns a live, idempotent `StartupReport`:

- `auto_load_profile`, `start_route` and `onboarding` are **live** — recomputed from the
  settings/profile stores on every snapshot, so a webview reload after
  dismissing onboarding never re-shows it.
- `flatpak` and `degraded` are **frozen** at bootstrap.
- `jobs` accumulate: health batch, offline-readiness notice, version scan,
  umu refresh and background portal each hold a `JobState<T>`
  (`pending | running | complete{data} | failed{message} | skipped{reason}`).
  Results are stored **before** `AppEvent::StartupJobFinished` is published
  (state-then-publish), so a late subscriber pulling a fresh report never
  misses a completion. `StartupHandle::wait_finished(kind)` awaits a job's
  terminal `JobSnapshotKind` with no sleeps.

The JSON shape is the frontend contract: snake_case keys, `JobState`
internally tagged `"state"`; pinned byte-for-byte by the serde tests in
`bootstrap/report/tests.rs`.

### Start route

`start_route::StartRoute` is where Classic opens when started with the
argument `--route=hero:<profile>:<tab>` (or `--route <value>`), passed by
Classic to `BootstrapOptions::with_start_route`. Runtime-only.

- The value is untrusted. It is parsed into a closed type: a tab from
  `StartTab::ALL`, a name `ProfileStore` accepts, at most one route, bounded
  length. Anything else is no route.
- Each snapshot reports it only while the profile exists and loads. Otherwise
  `start_route` is `null` and Classic opens its Library; it is never an error.
- The React shell opens it once per webview session and skips the auto-load on
  that page load, so two profile loads never race. A reload behaves like a
  normal start: the Library, with the auto-load.
- A second Classic start with a route only raises the running window. The route
  is dropped: an activation must not move a window the user is working in.

### Test seams

The crate feature `test-seams` enables `crosshook-core/bootstrap-trace` and
exposes `#[doc(hidden)]` seams for tests: the `PreRuntimeHost` trait +
`pre_runtime_with_host` / `pre_runtime_misordered_with_host` (drive Phase A
against a fake host, no real environment mutation), and the core `trace` log
the `tests/bootstrap_ordering.rs` harness asserts ordering rules R1–R6
against (own `main`, re-exec per scenario). Production builds keep the host
seam crate-private and omit the misordered path. `claim_bus_name_at`,
`claim_bus_name_without_handler_at` and `activate_named` (same feature) drive the D-Bus round trip in
`tests/instance_activation.rs` against a per-process test name. The `cargo tree` normal-edge
feature checks in CI and `scripts/lint.sh` reject `bootstrap-trace` in shipped builds;
`verify:no-mocks` separately guards frontend mock code.

### Single instance

`instance_lock` keeps Classic and the native UI from running at the same
time (they share one app-id and the same stores).

- **Lock (Phase A step 0).** Non-blocking exclusive `flock`s on
  `$XDG_RUNTIME_DIR/app/dev.crosshook.CrossHook/instance.lock` (the Flatpak
  app's runtime dir, shared by every sandbox instance) and, for native runs,
  also `$XDG_RUNTIME_DIR/crosshook/instance.lock`. Native runs take both, so
  a native and a Flatpak CrossHook exclude each other before any migration;
  an unusable shared directory only warns in native mode. `$XDG_RUNTIME_DIR`
  is read through the host seam, never `BaseDirs`. Each directory is created
  `0700` and must be a real directory owned by the effective user with no
  group/other write bits; each file is opened
  `O_RDWR|O_CREAT|O_NOFOLLOW|O_CLOEXEC`, mode `0600`, must be a regular file
  and is never written. The kernel releases the locks on exit or `kill -9`,
  so they never go stale, and games never inherit them. After locking, each
  descriptor's device and inode must still match its path; a file replaced
  between open and lock is reopened within the same budget. (`flock` cannot
  see a holder whose file another same-user process unlinked; the bus name
  covers that case in Phase B.) Contention on any lock returns `BootstrapError::AlreadyRunning` before the gate or any
  migration (ordering rule R6). An unset, relative, unsafe or unusable
  runtime dir degrades the step and startup relies on the bus name.
- **Bus name (Phase B, right after the runtime).** `dev.crosshook.CrossHook`
  is owned with `DoNotQueue` (2 s bound) and serves
  `org.freedesktop.Application.Activate(a{sv})` at
  `/dev/crosshook/CrossHook`. A taken name is also `AlreadyRunning`. No
  session bus degrades the step; if the locks also do not cover both
  packagings (no lock, or a native run whose Flatpak-shared lock file was
  skipped), `degraded.instance_unguarded` is `true` and Classic shows a
  warning banner.
  `BootstrapOptions::with_instance_bus(InstanceBus::Skip { .. })` opts out
  (required when bootstrapping inside a Tokio runtime, such as
  `#[tokio::test]`). Shells call `InstanceGuard::release_bus_name()` once
  exiting can no longer be cancelled (Classic: `RunEvent::Exit`, before the
  bounded shutdown); the release is bounded to 500 ms, and the lock stays
  held until the process ends.
- **Activation.** A second launch calls
  `activate_running_instance(ActivationRequest::from_env(), ACTIVATE_TIMEOUT)`
  (outside any Tokio runtime; inside one it returns `ActivationError::Bus`),
  forwarding `XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID`. If the name has no
  owner yet, or the owner goes away before the call, it waits for
  `NameOwnerChanged` and retries within the same 2 s budget. The Classic
  shell exits 0 on success and 1 otherwise, with one message per error:
  `TimedOut` (owner did not answer), `NoOwner` or `Starting` (the instance
  is starting up or shutting down; try again), `ShuttingDown`,
  `RaiseFailed`, `Rejected(detail)` (an unexpected error, for example from a
  process that is not CrossHook but owns the name), `Bus` (no usable
  session bus).
  The owner replies only after the UI handled the request. Requests that
  arrive before the UI calls
  `BootstrappedApp::instance().set_activation_handler(..)` are buffered
  (latest wins) and their replies wait up to 1.5 s for it; if startup fails
  first (the guard is dropped) they are answered "shutting down".
  `ActivationHandler::activate` runs on the blocking pool, waits (bounded)
  for the UI's main thread to raise the window and returns
  `ActivationStatus`; failures reply with the CrossHook-specific D-Bus
  errors `dev.crosshook.CrossHook.Error.{ShuttingDown,Starting,RaiseFailed}`.
  Incoming platform data is untrusted: only those two string keys (≤ 512
  bytes, no control characters) are kept.
- **Handoff.** A launch started with `CROSSHOOK_INSTANCE_HANDOFF=1` (the
  native UI's renderer fallback and restart, which re-exec the binary after
  the bounded shutdown) removes the variable in Phase A and waits up to
  `HANDOFF_WAIT` (12 s, above the ~9 s worst-case exit: the `[ui]` flush plus
  `App::DEFAULT_SHUTDOWN_TIMEOUT`) for the previous owner's lock, with an
  inotify `IN_CLOSE` watch on the lock files it opened and `poll` (no
  sleeps). The wait fails closed: if the watch cannot be set up while the
  lock is held, the launch is `AlreadyRunning`, never unguarded.
- **Benches** reuse the real `XDG_RUNTIME_DIR` and session bus: close
  CrossHook before benching, or the bench run activates it and exits 0.

## Services

| Service                  | API                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Delegating Tauri commands                                                                                                                                                                                                                                                                                                                         |
| ------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SettingsService`        | `load() -> SettingsSnapshot` (data + profiles-dir restart state), `update(closure)` (atomic, normalized), `save_request(SettingsSaveRequest)`, `save_steamgriddb_key`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | `settings_load`, `settings_save`, `settings_save_steamgriddb_key`                                                                                                                                                                                                                                                                                 |
| `RecentFilesService`     | `load()`, `save(data)` (unknown keys preserved), `push(RecentFileKind, path)` (move to front, dedupe, cap at `recent_files_limit`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `recent_files_load`, `recent_files_save`                                                                                                                                                                                                                                                                                                          |
| `CatalogService`         | `optimization_catalog()`, `command_argument_catalog()`, `mangohud_presets()` (in-memory reads)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `get_optimization_catalog`, `get_command_argument_catalog`, `get_mangohud_presets`                                                                                                                                                                                                                                                                |
| `DiagnosticsService`     | `export(DiagnosticsRequest) -> DiagnosticsExport` (absolute + sanitized display path); `DiagnosticAttachment`s are archived under `app/`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | `export_diagnostics` ; `metadata_status()` (in-memory `MetadataStatus` for the degraded-state banner)                                                                                                                                                                                                                                             |
| `HealthService`          | `batch_summary()` (runs as a supervised `health-batch` job), `profile_health(name)`, `cached_health_snapshots()`, `cached_offline_readiness_snapshots()` (blocking I/O on the pool; wire types keep their serde names)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `batch_validate_profiles`, `get_profile_health`, `get_cached_health_snapshots`, `get_cached_offline_readiness_snapshots`                                                                                                                                                                                                                          |
| `OnboardingService`      | `check_generalized_readiness()`, `capabilities()` (all supervised `host-readiness` jobs via an injectable `HostProbe`), `cached_host_readiness_snapshot()`, `dismiss_onboarding()`, `dismiss_legacy_nag(LegacyNag)` (TOML first, then best-effort SQLite with a warning when the DB is disabled), `dismiss_readiness_nag(tool, ttl_days)` (SQLite only), `reset_nag_dismissals()` (Settings › General, Reset dismissed tips: clears the two TOML timestamps first, then every SQLite row; `MSG_NAG_RESET_FAILED` when the rows could not be cleared; native UI only, Classic has no caller)                                                                                                                                                                                                                                                                                            | `check_generalized_readiness`, `get_cached_host_readiness_snapshot`, `get_capabilities`, `dismiss_onboarding`, `dismiss_umu_install_nag`, `dismiss_steam_deck_caveats`, `dismiss_readiness_nag`                                                                                                                                                   |
| `HostToolsService`       | `tool_details(tool_id)` (supervised `host-tool-details` job via an injectable `HostProbe`), `gamescope_session()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | `probe_host_tool_details`, `check_gamescope_session`                                                                                                                                                                                                                                                                                              |
| `OfflineService`         | `check_readiness(name)`, `batch_readiness()`, `verify_trainer_hash(name)` (on a degraded metadata store they still score and hash, without the trainer hash cache, and mark the results `uncached: true`), `trainer_type_catalog()`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | `check_offline_readiness`, `batch_offline_readiness`, `verify_trainer_hash`, `get_trainer_type_catalog`                                                                                                                                                                                                                                           |
| `StartupScansService`    | Runs the startup health batch → offline-readiness notice → version scan sequence in order as the body of the bootstrap-scheduled `startup-scans` job; state-then-publish per step, one failing step does not stop the next                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | none (scheduled by `App::bootstrap`; results surface through `get_startup_report` and the named scan-completion events)                                                                                                                                                                                                                           |
| `BackgroundGrantHolder`  | `request_and_store(&impl BackgroundPortal)`, `store_result`, `protection_state`, `wait_for_initialization`; `XdgBackgroundPortal` is the production portal                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | `get_background_protection_state`; the background-portal startup job runs `request_and_store`, the launch watchdog awaits init                                                                                                                                                                                                                    |
| `ProfileWriter`          | Async profile facades (`save`, `delete`, `duplicate`, `rename`, `set_favorite`, section/optimization/command-argument saves, bundled/manual presets, `config_history`/`config_diff`/`config_rollback`/`mark_known_good`/`mark_latest_known_good`, `import_lutris_with_progress`, `import_community`, `preview_legacy`/`import_legacy` (one `O_NOFOLLOW` read of a regular `.profile` file ≤ 64 KiB; refuses a malformed `SteamAppId` (`Validation`, field `steam.app_id`) or a file changed since the review; never overwrites), `export_toml`, `export_toml_file` (Classic TOML bytes, written atomically to a `.toml` path outside every CrossHook folder), ProtonDB accept, Proton migration apply) plus lock-free reads (`list`, `load`, `list_summaries`, `list_favorites`, `list_bundled_optimization_presets`); mutations return `ProfileCommit<T> { output, new_revision_id }` | The 23 `profile_*` commands, `protondb_accept_suggestion`, `apply_proton_migration`, `apply_batch_migration`, `lutris_import_profiles`, `community_import_profile`, `community_import_catalog_revision`                                                                                                                                           |
| `LaunchService`          | `start_game(LaunchRequest)` / `start_trainer(LaunchRequest) -> LaunchSession` (per-session bounded event stream, subscribed before spawn), `validate`, `preview`, `steam_launch_options_command`, `launch_history`, `reset_sessions`, `running_sessions_snapshot() -> RunningSessions { sessions, seq }`, plus `for_cli(stores, log_dir, CliLaunchOptions)` and `LaunchEvents::finished() -> SessionEnd` for the CLI                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | `launch_game`, `launch_trainer`, `launch_reset_sessions`, `validate_launch`, `preview_launch`, `build_steam_launch_options_command`, `list_launch_history_for_profile`, `list_running_sessions` (see `LaunchService` below)                                                                                                                       |
| `StorageService`         | `StorageService::new(profiles, metadata, jobs)`; `start_scan() -> JobHandle` (exclusive `prefix-storage-scan` job key), `scan()` (awaitable convenience: start → wait `Finished` → take the result), `scan_result(&JobId)`, `cleanup(targets)` (authorized against a fresh scan, server-built targets only), `history() -> PrefixStorageHistoryResponse` (empty lists + `available:false` on a degraded store)                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | `scan_prefix_storage`, `cleanup_prefix_storage`, `get_prefix_storage_history`                                                                                                                                                                                                                                                                     |
| `ModsService`            | `ModsService::new(profiles, metadata, jobs)`; `list(profile) -> ProfileModsResponse`, `add`, `update`, `remove` (`Unavailable` before any write on a degraded store), `detect(profile)` (supervised `mods-detect` job; works with the DB down), `analyze(profile)` (coexistence issues)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | `list_profile_mods`, `add_profile_mod`, `update_profile_mod`, `remove_profile_mod`, `detect_profile_mods`, `analyze_mod_coexistence`                                                                                                                                                                                                              |
| `CollectionsService`     | `CollectionsService::new(metadata, profiles)`; CRUD (`list`, `create`, `delete`, `add_profile`, `remove_profile`, `list_profiles`, `rename`, `update_description`, `collections_for_profile`), defaults (`get_defaults`, `set_defaults`, `apply_defaults`, pure `resolve_defaults_sync`), TOML transfer (`export_to_toml`, `import_from_toml`; import is a non-mutating preview)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | the 13 `collection_*` / `collections_for_profile` commands                                                                                                                                                                                                                                                                                        |
| `LauncherExportService`  | `LauncherExportService::new(profiles, settings, metadata)`; `export`, `validate`, `check_exists`, `check_for_profile`, `delete`, `delete_by_slug`, `list`, `reexport_by_slug`, `preview_script`, `preview_script_with_body`, `preview_desktop`, `profile_launcher`, `profile_launcher_for_export`, `save_preview`; settings-load policy below                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | the launcher export commands                                                                                                                                                                                                                                                                                                                      |
| `VersionService`         | `VersionService::new(profiles, metadata)`; `check_status(name)`, `set_trainer_version` (`Unavailable` on a degraded store), `acknowledge_change`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | `check_version_status`, `set_trainer_version`, `acknowledge_version_change`                                                                                                                                                                                                                                                                       |
| `SteamService`           | `SteamService::new(metadata, settings)`; `default_client_install_path()`, `list_proton_installs()`, `auto_populate()`, `fetch_game_metadata`, `fetch_cover_art` (and `fetch_cover_art_cancellable`, the native cover loader's variant that drops an unfinished download when its token fires), `import_custom_art`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `default_steam_client_install_path`, `list_proton_installs`, `auto_populate_steam`, `fetch_game_metadata`, `fetch_game_cover_art`, `import_custom_art`                                                                                                                                                                                            |
| `CommunityService`       | `CommunityService::new(settings, taps, profiles, metadata, writer, jobs)`; `add_tap`/`remove_tap` (normalized, deduped), `list_profiles`, `list_indexed_profiles`, `export_profile`, `export_profile_file` (native: same JSON, atomic, refuses targets in CrossHook folders), `prepare_import` (read-only preview), `import_profile` (contained in a subscribed tap workspace), `prepare_catalog_import` and `import_profile_at_revision` (Classic Trainer Discovery), `start_sync() -> JobHandle`, `sync()` (awaitable: start → wait `Finished` → take the result), `sync_result(&JobId)`                                                                                                                                                                                                                                                                                             | `community_add_tap`, `community_list_profiles`, `community_list_indexed_profiles`, `community_export_profile`, `community_prepare_import`, `community_import_profile`, `community_prepare_catalog_import`, `community_import_catalog_revision`, `community_sync`                                                                                  |
| `LutrisService`          | `LutrisService::new(profiles, writer, jobs)`; `prepare_import(directory)` (read-only), `import_profiles(entries)` (awaitable: start the batch job → wait `Finished` → take the result), `start_import(entries) -> LutrisImportRun` (typed per-entry `LutrisImportEvent` stream, then one `Finished(Outcome)`), `import_result(&JobId)` (take-once)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `lutris_prepare_import`, `lutris_import_profiles`                                                                                                                                                                                                                                                                                                 |
| `SteamLibraryService`    | `SteamLibraryService::new(profiles, writer)`; `scan(steam_client_install_path)` (read-only, marks games that already have a profile), `import(app_ids, steam_client_install_path)` (rescans, then writes through the shared `ProfileWriter`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | `steam_library_scan`, `steam_library_import`                                                                                                                                                                                                                                                                                                      |
| `DiscoveryService`       | `DiscoveryService::new(settings, metadata, taps)`; `catalog(query)`, `search_external(query)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | `discovery_catalog`, `discovery_search_external`                                                                                                                                                                                                                                                                                                  |
| `ProtonDbService`        | `ProtonDbService::new(metadata, profiles)`; `lookup(app_id, force_refresh)`, `suggestions(app_id, profile_name, force_refresh)`, `dismiss_suggestion(..)`. Accepting a suggestion stays on `ProfileWriter`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | `protondb_lookup`, `protondb_get_suggestions`, `protondb_dismiss_suggestion`                                                                                                                                                                                                                                                                      |
| `ProtonUpService`        | `ProtonUpService::new(metadata, settings, steam, jobs)`; `list_providers`, `list_available_versions`, `resolve_install_roots`, `get_suggestion`, `suggestion_for_game`, legacy `install_version`, `install_recommended`, `start_install(owner, request, version) -> ProtonInstallStart`, `cancel_install(owner, op_id)`, `plan_uninstall`, `uninstall`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `protonup_list_providers`, `protonup_list_available_versions`, `protonup_resolve_install_roots`, `protonup_get_suggestion`, `protonup_suggest_for_game`, `protonup_install_version`, `protonup_install_recommended`, `protonup_install_version_async`, `protonup_cancel_install`, `protonup_plan_uninstall_version`, `protonup_uninstall_version` |
| `ProtonMigrationService` | `ProtonMigrationService::new(profiles, writer, steam)`; `check`, `apply`, `apply_batch` (writes through the shared `ProfileWriter`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | `check_proton_migrations`, `apply_proton_migration`, `apply_batch_migration`                                                                                                                                                                                                                                                                      |
| `UmuService`             | `UmuService::new(metadata, settings)`; `refresh`, `coverage(Option<String>)` (blank or absent app id → `Unknown`), `clear_gameid_cache() -> usize`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `refresh_umu_database`, `check_umu_coverage`, `clear_umu_gameid_lookup_cache`; bootstrap also calls `refresh`                                                                                                                                                                                                                                     |
| `InstallService`         | `InstallService::new(jobs, log_dir)`; `default_prefix_path(profile_name)`, `validate(request)`, `start(request) -> ProcessRun<InstallCompletion>` (`install-game` job holding the prefix key; the unowned path Classic's `install_game` uses), `start_owned(owner, request)` (the same job on an owner slot, for `cancel(owner)`), `cancel(owner)`; `InstallCompletion = Result<InstallGameResult, AppError>`                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | `install_default_prefix_path`, `validate_install_request`, `install_game` ; `run_to_completion(request)` (start, then wait for the reviewable result; the run's log events are not relayed)                                                                                                                                                       |
| `UpdateService`          | `UpdateService::new(jobs)`; `validate(request)`, `start(owner, request) -> (UpdateGameResponse, ProcessRun<UpdateCompletion>)` (`update-game` job holding the prefix key), `cancel(owner) -> bool`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | `validate_update_request`, `update_game`, `cancel_update`                                                                                                                                                                                                                                                                                         |
| `RunExecutableService`   | `RunExecutableService::new(jobs)`; `validate(request)`, `start(owner, request) -> (RunExecutableResponse, ProcessRun<RunCompletion>)` (`run-executable` job holding the resolved prefix key; `RunExecutableStartError` keeps the typed validation variant), `cancel(owner) -> bool`, `stop(owner) -> bool`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | `validate_run_executable_request`, `run_executable`, `cancel_run_executable`, `stop_run_executable`                                                                                                                                                                                                                                               |
| `PrefixDepsService`      | `PrefixDepsService::new(settings, profiles, metadata, jobs)`; `detect_binary`, `check(profile, prefix, packages)` (no key), `start_install(profile, prefix, packages) -> ProcessRun<DepInstallCompletion>` (`prefix-deps-install` job), `repair_status(prefix)` / `repair_status_for(prefix, profile)`, `repair(prefix)` / `repair_for(prefix, profile)` (`prefix-version-repair` job), `dependency_status(profile, prefix)`; pure `resolve_tool`                                                                                                                                                                                                                                                                                                                                                                                                                                      | `detect_protontricks_binary`, `check_prefix_dependencies`, `install_prefix_dependency`, `get_prefix_version_repair_status`, `repair_prefix_windows_version`, `get_dependency_status`; bootstrap runs startup journal recovery                                                                                                                     |

`LauncherExportService` reads the global umu preference (the fallback for a
profile without its own) under one policy when the settings fail to load.
Read-only paths (`check_for_profile`, the stale flags of `list`, and
`profile_launcher` for the export panel's load) fall back to `Auto` and log a
`warn!` with the redacted error. Paths whose output is written
(`reexport_by_slug`, its slug match included, and the panel's export and
preview through `profile_launcher_for_export`; a preview can be saved to a
file) return the settings error and write nothing, so a launcher is never
written with an umu mode the user did not choose.

Profile-based export, re-export by slug and freshness checks share the core
request builder. All three trim leading and trailing whitespace from names,
paths and IDs. A launcher generated with padded paths can appear stale until
it is re-exported under the same slug.

Rename keeps a launcher's umu and runtime fields: a profile rename removes
the old launcher files, and re-exporting builds the request from the renamed
profile.

Bootstrap, Classic IPC, and native Settings use the same umu refresh gate. An
overlapping refresh returns `Conflict`; offline mode returns `Unavailable`.
Native Settings reads the effective local CSV and can check saved profiles
without network access. Confirmed GAMEID cache clearing checks all three
displayed counts in the same transaction as the delete.

Attachment names must be a single relative file name (no `/`, `\`, `..`, NUL,
or empty); invalid names fail with `Validation { field: "attachments" }` before
anything is written. With `redact_paths`, UTF-8 attachment contents are
home-path redacted.

`RecentFilesService` clones share one in-process I/O lock, so `load`, `save`,
and `push` through any clone are serialized. Writers outside it (another
process, the CLI, or a separately constructed service) are not covered; the
file write itself stays atomic, so the worst case is a lost update.

### ProfileWriter

Every profile write, imports included, goes through `ProfileWriter`; shells
never call `ProfileStore` mutators, metadata observe or revision helpers
themselves. Each mutating facade validates and trims the profile name
(`ProfileStore::validate_profile_name`) before any side effect, then funnels
into one crate-private commit pipeline: load → mutate → persist the TOML
**once** → observe the write → capture a config revision (SHA-256 dedupe
against the latest row) → invalidate the cached health snapshot (scope
below) → publish `AppEvent::ProfilesChanged { reason, names, origin }` with the
trimmed names and an optional runtime-only `WriteOrigin`. `save` leaves the
origin absent; native autosaves tag their own events so they can distinguish
them from other writers' changes. The native full-profile editor, Trainer and
Environment (including ProtonDB environment recovery) call
`save_checked_with_origin`. It loads the editable
profile, compares the runtime revision, applies the edit, and persists under
the same lock. A conflict returns the current revision without writing,
capturing history, or publishing an event. **Keep my changes** builds from the
latest profile and can recreate a deleted profile. Classic's Environment blur
autosave calls `save_environment` (IPC `profile_save_environment`): under the
same lock it replaces only `launch.custom_env_vars` of the stored profile and,
when the stored record differs from the record the editor last saw, returns
`EnvironmentSave::Conflict` with the stored record and writes nothing. Its
writes are untagged, like `save`; manual saves still use `profile_save`. The
checked path uses the usual TOML serializer and full-save effects. Dedicated launch and
section writers expose matching `save_*_with_origin` variants for their native
bridges. `create` is the create-only full save (the native onboarding
wizard): it checks that no profile has the name and writes under the same
writer lock, returning `Conflict` and writing nothing when one does. The
facade picks the `ProfileChangeReason`, so callers cannot mislabel provenance.

- **Health invalidation scope.** Full save, rename, duplicate, rollback,
  Proton migration and the Lutris, community and Steam library imports delete the
  cached health row of each written profile; delete drops it before the soft
  delete. Section, optimization and command-argument saves, presets and
  ProtonDB accepts leave it in place (those fields do not affect health), and
  favorites are metadata-only. The frontend still re-validates health for
  every reason except `favorite_toggled`, coalescing bursts into one
  in-flight batch plus at most one trailing re-run.
- **Custom environment gate.** Every write that can change
  `launch.custom_env_vars` runs core's `gate_custom_env` before the TOML is
  written (YAN-1581): full saves (`save`, `create`, `save_checked_with_origin`,
  `save_environment`), ProtonDB env accept, and the community and Lutris
  imports. An entry is a problem when its key is runtime-reserved
  (`is_reserved_env_key`: `LD_PRELOAD`, `PATH`, `STEAM_COMPAT_*`, …) or it
  fails the launch's entry rules (empty key, `=` or NUL in the key, a key that
  is not a shell identifier, NUL in the value). A write that adds or changes a
  problem entry fails with `Validation { field: "custom_env_vars" }` (community
  import: `community_profile`; Lutris: that entry fails) and writes nothing.
  Existing profiles are preserved: a problem entry the stored profile already
  holds with the same value is kept and logged as a warning, and rollback
  restores a revision's entries as they were (logged the same way). The launch
  still drops reserved keys with its own warning (YAN-2822), and the community
  export leaves such entries out so CrossHook's own manifests stay importable.
  Legacy `.profile` imports carry no environment.
- **Imports.** `import_lutris_with_progress` and `import_community` run the
  core importer inside the commit, under the write lock, so unique-name
  derivation and the TOML writes cannot interleave with other writes. Each
  publishes one `Imported` event with the written names (Lutris with nothing
  written publishes nothing). The Lutris import's callback receives each Lutris entry's terminal status
  (`LutrisImportProgress { index, total, source_path, suggested_name, outcome,
profile_name, error }`) right after that entry is settled; the callback
  runs under the lock on the blocking pool and must not block or write
  profiles. Community import also seeds the display-only version
  snapshot from the manifest metadata. `import_steam_library` re-checks
  which App IDs already have a profile under the write lock, so two
  concurrent Steam imports cannot create the same game twice. Imports never
  overwrite: community
  import takes the derived name or the first free `<name>-N` (up to `-1000`,
  else `Conflict`).
- **Write lock.** Clones share one `Arc<Mutex<()>>`; every mutation takes it
  inside `spawn_blocking` (a poisoned lock is recovered), so an autosave
  cannot interleave with a full save. Reads do not take it. Writers outside
  the service (another process, the CLI) are not covered: last completed
  write wins.
- **Event.** Published inside the blocking closure once the TOML persisted,
  even if advisory metadata effects fail or panic (a panic is caught and
  logged and its remaining effects skipped), so a dropped caller future
  cannot lose it. Nothing is published for validation or write failures, a
  no-op rename, or migration `AlreadyValid`/`Failed`. Rename sends `names: [new]`
  with `reason.from: old`; delete the removed name; duplicate the copy.
  `names: []` is reserved for the bridge's `Resync`. `FavoriteToggled` is
  metadata-only (no TOML, revision or health change), so listeners skip
  health re-validation for it. The Classic IPC payload adds `origin` only for a
  tagged write (`{ mount, seq }`, runtime-only); untagged payloads keep their
  previous exact shape.
- **Degraded metadata.** A TOML write still succeeds; observe, revision and
  health steps are skipped and logged once. History, diff, rollback, known-good,
  bundled presets and favorites return `Unavailable` instead.
- **Rollback** verifies the stored revision (SHA-256, plus HMAC when a key is
  loaded) before writing, then records a `RollbackApply` revision with
  lineage.

On-disk bytes for save, rename, duplicate and rollback are pinned against
pre-refactor fixtures in `tests/profile_writer_golden.rs`; the fixtures are
frozen and are never regenerated from the writer.

### LaunchService

Every game or trainer launch goes through `LaunchService`; `src-tauri` keeps
only thin `#[tauri::command]` delegates plus the per-session relay in
`src-tauri/src/event_bridge.rs`, which emits the `launch-log`,
`launch-diagnostic`, `launch-complete` and `injection-log` events. The
service-event to payload mapping (`ipc::launch::wire_events`, the xdg_backend
suppression and the `LaunchResult` DTO) lives in `crosshook_app::ipc::launch`.

The CLI starts its game session through the same service, built by
`LaunchService::for_cli` (`services/launch/cli.rs`) instead of
`App::bootstrap`: one launch per process must work beside a running GUI, so it
takes no instance lock and runs no startup jobs, and the service owns that
process's only registry. `CliLaunchOptions` carries the two CLI facts. The
profile name fixes the log name (`cli-<slug>-<ms>.log`). `scripts_dir`
replaces the detected helper roots with exactly one directory, which must pass
the same core trust check (owner, modes, sibling helpers) on every launch and
has no fallback; no request or IPC payload can set it. `LaunchEvents::finished`
lets the CLI wait for the finalizer's post-`Exited` steps, and for a gamescope
watchdog that ended the session, before it exits.

`start_game`/`start_trainer` share one `prepare` step (kind flags forced,
runtime-reserved custom env keys (`protondb::is_reserved_env_key`) dropped,
each a warning, never a refusal (YAN-2822; the preview and the Steam launch
options line drop them too), validate **first** — an invalid request has no side effect — UMU enrichment,
warning collection, log-file creation, gamescope plan), then dispatch to a
core builder and hand the built command to `run_session`. The session is
registered in one `LaunchSessionRegistry` **owned by `Services`** (clones
share it; `src-tauri` manages only the service, never a second registry),
the event channel is created **before** spawn (subscribe-before-start), and
the child is spawned through the `ProcessSpawner` seam — one method,
`spawn(&mut tokio::process::Command)` — which production backs with
`TokioSpawner` and tests with a scripted fake, so the finalizer and cascade
are testable without Proton. Right before the spawner, the service applies
core's `platform::inherited_env` restore (YAN-2521): loader variables a UI
shell set on its own process (the native UI's renderer override) get the
user's values back, or are removed, unless the command sets them explicitly.
The job child runner (`services::process`) applies the same restore.

`LaunchSession { id, kind, warnings, log_path, events }` hands the caller a
per-session bounded `broadcast` stream (`LAUNCH_EVENT_CAPACITY` = 256) of
`LaunchEvent::{Log, Injection, Diagnostic, Exited}`; every event carries its
`session_id`. A lagging receiver gets a `Log(LogBatch::Dropped { n })` notice
(`n` counts skipped events) instead of the skipped events. If the bounded final
drain at exit cannot read the whole backlog, the stream carries one
`Log(LogBatch::Truncated { bytes })` notice (estimated unread bytes; never 0);
the raw log file stays complete. `Exited` is published exactly once, last.
A spawn failure returns `LaunchStartError { error, events }` carrying the
pre-spawn injection rows via `drain_ready()`.

- **Finalizer order.** The session task runs teardown under a drop/panic
  guard (`SessionGuard`): build the diagnostic report (bounded 2 MiB
  `read_log_tail`, sanitized paths), record the history row, success effects
  (version snapshot, then known-good tag) on a clean or indeterminate exit
  (the snapshot keeps the prior row's manually set trainer version while the
  trainer file hash is unchanged, and its game version while the Steam build
  is unchanged), publish the diagnostic, the trainer injection wrap-up, `Exited`, then the
  linked-child cascade (game sessions), post-exit hooks (via `run_blocking`),
  deregistration and portal unregister. A panic still runs the remaining
  steps.
- **Gamescope gating.** One pure predicate, `gamescope_required(request,
kind, env)` (plus `execution_method` and `pid_capture_required`), decides
  the watchdog and the PID-capture path; host facts arrive as `LaunchEnv`
  (`with_env` fixes them in tests). Core's `should_skip_gamescope` keeps
  deciding builder arguments only — it is not the watchdog gate.
- **No kill path.** The service never signals a process: no process groups,
  `killpg`, `kill_processes_using_prefix`, `JobRegistry` jobs, or a kill
  method on the spawner. Teardown goes through the core gamescope watchdog
  and the registry's cancel channel; the cancel consumer is a watchdog only
  when gamescope is required, the child has a PID and the executable has a
  basename, a Steam game watch for
  `steam_applaunch` game sessions (below), else a drain. A drained
  `proton_run` game session also gets the `proton_run` game watch (below).
- **Running-session events.** `LaunchService::new` takes the app `EventBus`
  and builds the registry `with_observer`: every insert and every actual
  removal bumps a registry `seq` and publishes `AppEvent::SessionStarted` /
  `SessionExited { code, signal }` **inside the registry lock**, so bus order
  equals `seq` order and each session gets exactly one `SessionExited`
  (finish passes the child's status, except a Steam game whose helper exited
  0 or was signalled, or a `proton_run` game whose watch saw the game exit
  first, where the watch below publishes none; drop, spawn failure and a
  `start_game` future dropped before the session task exists pass none).
  `running_sessions_snapshot()` returns `RunningSessions { sessions, seq }`
  read under the same lock; a client subscribes first, snapshots, then
  applies only events with a greater `seq`. `profile_name` is the trimmed
  registry key, `None` for anonymous launches. Tauri maps these to the
  `launch-session-changed` event (`{"kind":"resync"}` on a bus lag) and the
  `list_running_sessions` command.
- **External game watch (YAN-1799).** Games started from the Steam client
  (native or Flatpak Steam) appear as game sessions too, with no polling:
  bootstrap (XDG stores only, never fixtures or the CLI) starts
  `watch_external_games` on the app runtime, which sleeps on an inotify fd
  for `~/.steam` and `~/.var/app/com.valvesoftware.Steam/.steam` (watched
  through `/proc/self/fd` of held `PinnedRoot` handles) and wakes only when
  Steam finishes writing or renames `registry.vdf`. Core's
  `steam::read_running_app_ids` reads it beneath the handle (no symlinks,
  regular file, 8 MiB cap) and returns the App IDs with `apps/<id>/Running`
  `1` or a non-zero `RunningAppID`; an unreadable file leaves the state as
  is (as does a file without the Steam key, i.e. empty or mid-rewrite).
  On each Steam write, every running App ID not yet tracked that a profile
  uses (`profiles_by_steam_app_id`, read only while such an id runs) is
  registered as a game session for that profile through
  `register_if_no_session_of_kind` (one lock: skipped when the profile
  already has a game session, e.g. CrossHook launched it); when Steam clears
  it, the session is deregistered with no exit status and its linked
  trainers get `LinkedSessionExit`. A reset ends an external session at once
  (nothing is signalled; the reset itself signals the profile's trainers
  once) and suppresses its App ID until
  Steam reports it stopped. No Steam directory: the watch logs once and stays
  off. Runtime-only; no settings, no metadata.
- **Steam game watch.** A `steam_applaunch` game's child is the Steam helper,
  which exits while the game keeps running. When the helper exits with code
  0, the finalizer hands its deregister step to a watch that waits up to
  10 minutes for the game executable (Steam may pre-cache shaders or update
  first), polls it every 2 s (on the blocking pool) until three consecutive
  probes miss it (any hit resets the count, so a game re-exec does not end
  the session), and then deregisters with no exit status. The probe is
  tri-state (`probe_process_running`): a failed host `ps` under Flatpak is
  unknown, which neither counts as a miss nor resets the count. A game that
  never appears is deregistered at the appear timeout. While the helper still
  runs (and nothing was reset), the watch also probes every 2 s until it
  first sees the game; a game seen before the handoff skips the appear
  window, so one that was closed or crashed in its first half-minute ends
  about 6 s after the handoff, while a game not seen yet keeps the full
  window. A helper killed by a
  signal also hands off, with a 60 s appear window, because a signal after
  its `steam -applaunch` line leaves the game starting. A reset during the
  helper's startup only records the reason; the session ends when the
  helper exits. The finalizer also drains a second cancel subscription
  before building the report, so a reset sent just before the helper exits
  is in the report. After the handoff, a reset or closed cancel channel
  deregisters at once. A helper with a non-zero exit code or no status
  deregisters right away with its real status and the watch never probes.
  It matches by executable name and never kills anything. When the finalizer
  hands off, it also hands off the linked-trainer cascade (the helper's exit
  is not the game's): the watch sends `LinkedSessionExit` to the game's
  trainers through the same `cancel_linked_children` path as the finalizer
  on every ending (game gone, appear timeout, reset), right after it
  deregisters (so a trainer started then finds no game to link to); a
  refused handoff cascades in the finalizer.
- **`proton_run` game watch.** A `proton_run` game's child is
  `proton waitforexitandrun`, and Proton's `steam.exe` wrapper stays alive
  while any other process runs in the prefix, a trainer included (YAN-3096).
  So a watch runs beside every `proton_run` game session whose cancel
  consumer is the drain (not gamescope game sessions, whose watchdog already
  ends the compositor child on game exit; not trainers or trainer-only
  launches) with the Steam watch's probe and miss rule: it polls
  the game executable every 2 s until first seen (giving up after 10 minutes,
  which leaves the session to the child), then ends the session after three
  consecutive known misses: it deregisters with no exit status and sends
  `LinkedSessionExit` to the game's trainers, while the wrapper may still
  run. The session's `Exited` event still comes from the child's exit. When
  the child exits first, the finalizer drops the watch's stop sender and the
  watch stands down. The finalizer and the watch share one `CascadeOnce`, so
  a trainer is cascaded to once whichever ends the game first. It never
  kills the wrapper or the trainer. Like the Steam watch it matches by name,
  so a launcher whose own executable exits while a differently named game
  keeps running ends the session early.
- **Steam trainers.** A `steam_applaunch` trainer runs through core's direct
  Proton trainer builder (`build_steam_trainer_command`, `proton_run`
  semantics on the Steam prefix) on native and Flatpak builds, so the
  session's child is the trainer's own Proton (or gamescope) process: the
  session lasts as long as the trainer, the gamescope watchdog follows the
  same predicate as a `proton_run` trainer, and the game's
  `cancel_linked_children` cascade reaches it (YAN-2842). No runtime helper
  script runs it; the launch preview shows the same `proton_run` command
  (YAN-2853).
- **Post-exit pipe drain.** A piped (Proton) session ends when its own child exits,
  not when the last holder of its output pipes does: a Proton game's
  `wineserver` inherits the game's stdout and stderr and stays up while a
  trainer shares the prefix. After the child exits, the tee gets
  `POST_EXIT_PIPE_GRACE` (2 s) to reach EOF; past that it keeps draining into
  the log file in the background (never aborted, so the holder gets no
  `SIGPIPE` while CrossHook runs) and the session finishes, so `Exited` and the trainer cascade
  are not held up. Lines written before the exit are in the stream.
- **Storage boundary.** No schema or TOML changes: the finalizer writes
  existing `launch_operations` rows (`record_launch_started` /
  `record_launch_finished` with the diagnostic JSON), version snapshots and
  known-good tags, all fail-open on a degraded store. Sessions, events and
  `session_id`s are runtime-only and never persisted.

Wire payloads are pinned by the frozen Phase-0 fixtures in
`src/ipc/fixtures/events/` (byte-identical modulo the
added `session_id`, which `LaunchResult` now carries too); the CLI's
stdout/stderr/exit codes are pinned by `crosshook-cli/tests/fixtures/launch/`.

### Community, Lutris, discovery and ProtonDB

`Services::new` builds **one** `ProfileWriter` and clones it into `profiles`,
`community` and `lutris`, so community and Lutris imports share the write lock
with every other profile mutation. `src-tauri` delegates service operations and
maps errors to strings while preserving existing command names, argument keys
and response shapes.

- **Classic Trainer Discovery review.** `community_prepare_catalog_import` reads
  a contained manifest and returns the proposed profile and its revision.
  Classic reviews additional settings before calling
  `community_import_catalog_revision`. That command checks the revision against
  the contained source and saves through `ProfileWriter`. Preview and a revision
  mismatch leave the profile store untouched.

- **Sync is a supervised job.** `CommunityService::sync` runs as a
  `community-sync` job without an exclusive `JobKey`: concurrent requests
  queue on an async lock instead of failing with `Conflict`. Tap git steps go
  through the core `TapGitRunner` seam; the production runner builds each
  child with the lifecycle host-command builder and `supervise_child`, so
  cancelling the job (or app shutdown) during a git step kills the git process
  and yields `Cancelled` with no index or metadata write. Cancellation after an
  index write yields `Cancelled` but leaves committed rows in place; completed
  writes are not rolled back. Cancellation is a backend capability only: there
  is no generic job-cancel IPC and Classic has no
  cancel button. Order after the git steps: index → offline-state upsert →
  `last_sync_at` read-back (warning-only on a disabled store); the first
  per-tap hard error still aborts the sync.
  Successful results remain available through `sync_result` until taken, even
  if the job registry evicts their outcomes; `start_sync` callers must take
  their results. The `sync` convenience waiter takes or discards its result
  automatically, including when dropped. Both live in the shared
  `jobs::TakeOnceResults` owner (see [Jobs](#jobs)): a waiter that is dropped
  abandons its job's result and reaps the job once it finishes, and only the
  newest `DEFAULT_RESULT_RETENTION` (16) untaken results are kept.
- **Tap identity and Git configuration.** A normalized URL, optional branch and
  optional commit pin identify one subscription. New clones use a SHA-256 name
  derived from that triple. Each batch can reuse a legacy slug directory for
  one matching clone, based on its origin, tracked ref and HEAD. Unverified
  legacy directories stay on disk while sync uses the new name. SQLite v30
  retains legacy tap and dependent rows, including cache timestamps. An indexed
  result adopts the old tap ID when the checkout matches the legacy record.
  Each managed Git command sets `core.hooksPath=/dev/null`. The Git environment
  allow-list consists of CrossHook's explicit `GIT_CONFIG_NOSYSTEM`,
  `GIT_CONFIG_GLOBAL`, `GIT_TERMINAL_PROMPT`, `GIT_HTTP_LOW_SPEED_LIMIT` and
  `GIT_HTTP_LOW_SPEED_TIME`. Native SSH uses the usual executable and user
  configuration via `PATH` and `HOME`, and can use the inherited
  `SSH_AUTH_SOCK`. Flatpak host Git starts through the gateway's cleared
  environment.
- **Lutris import is a supervised job.** `import_profiles` and the
  native-facing `start_import` run one selected batch as a `lutris-import`
  job holding the exclusive `lutris-import` `JobKey`, so one batch runs at a
  time: a second start while one runs fails with `Conflict` (`a Lutris
import is already running`) and writes, spawns and publishes nothing. The
  body is one `ProfileWriter::import_lutris_with_progress` commit, so the
  batch holds the shared write lock from its first entry to its single
  `Imported` event (nothing when no profile was written); per-entry skips,
  name-validation failures and write failures are reported in the result and
  never abort the batch or publish on their own. There is no cancellation
  API: only app shutdown ends a batch early, and a commit that already
  landed still completes as `Succeeded`. Progress is real, not timed: the
  core loop (`apply_lutris_import_with_progress`) reports each entry's
  terminal status right after its TOML write, and the job forwards it as
  `LutrisImportEvent::Entry(LutrisImportProgress)` in submission order and
  as a generic `JobProgress` with fixed text on the registry channel (names
  and error texts travel only on the typed channel). `LutrisImportRun::next`
  yields every entry report and log line, then exactly one
  `Finished(Outcome)` — published after the event, the stored result and the
  closing summary line — and reaps the job; the generic progress is not
  repeated. Results are take-once through `import_result(&JobId)`, available
  until taken even after the job was reaped or evicted (`None` for a job that
  ended without storing one, `NotFound` for unknown ids); `start_import`
  callers must take theirs, and a dropped `LutrisImportRun` neither cancels
  the batch nor discards its result. The `import_profiles` waiter takes or
  discards its result automatically, including when dropped. Untaken results
  are bounded by the same shared `jobs::TakeOnceResults` owner: storing a new
  result evicts the oldest untaken entries beyond the bound, and only the
  newest `DEFAULT_RESULT_RETENTION` (16) untaken ones are kept, so a native run
  whose result is never taken cannot grow the map. Job, progress, selection and results are runtime-only:
  no schema or settings change and no recent-path write.
- **Tap validation.** `add_tap` normalizes and validates URL, branch and
  pinned commit before persisting (invalid input is a `Validation` error and
  nothing is written), and dedupes on the normalized
  `(url, branch, pinned_commit)` triple. `remove_tap` is service-only (no
  Classic IPC command) and leaves clones and SQLite rows alone.
  Invalid stored URLs or branches fail both `list_profiles` and `import_profile`
  with the same validation error rather than silently ignoring subscriptions;
  they remain removable through `remove_tap`. Invalid stored pins retain the
  existing listing/import tolerance and are rejected at sync checkout time.
  Subscriptions differing only by pin have independent workspaces and SQLite
  index entries.
- **Offline policy.** With `offline_mode` on, `sync` fails with `Unavailable`
  before any git run, and `search_external` serves fresh or stale cache only
  (`Unavailable` when nothing is cached). The catalog, the indexed lists and
  ProtonDB lookup/suggestions are not gated and keep their `degraded`,
  `from_cache`, `is_stale` markers.
- **Containment.** `import_profile` (mutating) requires a regular `.json`
  file inside some resolved subscribed-tap workspace, checked with
  `crosshook_core::fs_util::ensure_within_workspace`. `prepare_import` is a
  read-only preview of a file the user picked, so it keeps accepting any local
  regular `.json` file and reads the canonical path. Tap classification is
  diagnostic only and is unavailable, without blocking the preview, if settings
  or a stored tap cannot be loaded. The community indexer skips symlink
  entries. Tap imports and the indexer, like Lutris config and `pga.db` reads,
  open files beneath a held root directory handle
  (`crosshook_core::fs_util::PinnedRoot`): `openat2` with `RESOLVE_BENEATH |
RESOLVE_NO_MAGICLINKS`, or, where `openat2` returns `ENOSYS`/`EPERM` (older
  kernels, seccomp), an `openat(O_NOFOLLOW)` walk from the held root. A
  directory swapped after the path check cannot move the read outside the
  root, the regular-file check runs on the opened handle, and `pga.db` is
  loaded into a read-only in-memory copy instead of being reopened by path.
  `prepare_import` still reads the user-picked path directly.
- **Errors.** Mappers for `CommunityTapError`, `LutrisImportError` and
  `WorkspacePathError` return sanitized messages (no paths, git stderr or
  SQL); user-entered validation text is kept verbatim.
- **Fetch policy.** Core checks every request URL at the network boundary
  and every redirect target (at most 5 redirects) with the same rule.
  External search sources must be `https` with a public host and no
  userinfo: single-label, `localhost`, `.local`, `.internal`, `.lan` and
  `.home.arpa` names are refused, and so are loopback, private, link-local,
  CGNAT, multicast, reserved, unspecified and broadcast IP literals
  (including IPv6 forms that embed an IPv4 address). The rule checks the URL,
  not the address a name resolves to. ProtonDB requests go only to
  `https://www.protondb.com` on the default port. Response bodies are read
  through a streamed byte cap (external search 1 MiB; ProtonDB summary and
  counts 64 KiB, report feed 8 MiB), so an oversized or undeclared body
  stops at the cap. ProtonDB app ids must be 1–12 ASCII digits with no
  leading zero before any URL or cache key is built; any other id returns
  the empty result without a cache read or request. A refused URL, oversized
  body or network failure on an external search or a ProtonDB summary takes
  the usual stale-cache fallback; on ProtonDB counts or report feed it only
  degrades the recommendations of an otherwise ready snapshot. Errors carry
  no URL.
- **Unchanged.** External search keeps its 1 h cache TTL, ProtonDB its 6 h TTL
  and stale fallback, dismissals their 30-day retention. A ProtonDB snapshot
  whose recommendations failed for a reason that may clear on retry (anything
  but a missing report feed) never replaces an existing cache row and, with
  none, is cached for 10 minutes only.

### Steam library import

`SteamLibraryService` turns installed Steam games into profiles. It shares the
one `ProfileWriter`, so imports take the same write lock as every other
profile mutation.

- **Scan.** `scan` runs `crosshook_core::steam::scan_installed_games` on the
  blocking pool: Steam roots → libraries → `appmanifest_*.acf`. A game is
  offered when its manifest reports it fully installed (`StateFlags & 4`),
  it is not a Steam tool (Proton, Steam Linux Runtime, redistributables), its
  install directory is one path component inside the library's
  `steamapps/common`, and a Windows executable exists there. Everything else
  is reported in `skipped` with a reason (`tool`, `native_linux`,
  `not_fully_installed`, `invalid_manifest`, `duplicate`). The Proton catalog
  is loaded once per scan. Nothing is written.
- **Untrusted manifests.** Manifests must be regular files (no symlinks or
  FIFOs) of at most 256 KiB; the VDF parser caps nesting at 64 levels.
  Executable detection never follows symlinks and stops at depth 4 or 4000
  entries; ties between candidates leave the executable empty instead of
  guessing.
- **Import.** `import` takes App IDs only (at most 2000, each 1–12 digits,
  deduplicated) and never accepts profiles from the frontend. It rescans
  outside the lock, then `ProfileWriter::import_steam_library` re-checks
  ownership by App ID under the lock, builds a `steam_applaunch` profile,
  applies the new-profile defaults from settings, and saves it under a unique
  slug name. One `Imported` event carries the written names; nothing is
  published when nothing was written. Unknown and already imported IDs are
  reported as skipped, and a failed save as a fixed, path-free message.
- **Storage.** Profiles are ordinary TOML profiles; scan results are
  runtime-only. No schema or settings change.

### Protonup, Proton migration and umu

`ProtonUpService`, `ProtonMigrationService` and `UmuService` own the orchestration
behind the 17 commands above. Tauri only delegates, maps `AppError` messages
and relays install progress; command names, argument keys, Serde shapes and
the `protonup:install:progress` event payload are unchanged.

- **Install identity and jobs.** Both install entry points resolve the server
  catalog entry rather than trusting a caller DTO. `start_install` checks
  provider/version, download URL, checksum URL and checksum kind before
  allocating a job. It starts a `protonup-install` job in the shared registry
  with key `protonup-install:<provider>:<version>`; a concurrent duplicate
  returns `Conflict`. Its `JobId` is the `op_id`. The progress relay continues
  after broadcast lag and supplies a terminal failure when the installer
  fails without emitting one. Legacy `install_version` runs as a job under the
  same key (a concurrent duplicate returns `success:false` with
  `this Proton version is already being installed`). App shutdown cancels
  both install jobs. Downloads and archive reads observe the job token, and
  only a validated build is moved from private staging into the install path.
- **Game suggestion.** `suggestion_for_game(game_name, steam_client_install_path)`
  looks the game up in the persisted community index off the async executor
  (first row wins; the name is matched trimmed and Unicode-lowercased) and
  hands the row's Proton version to `get_suggestion`. It yields `Unknown` with no fields only for a blank name, no row naming the
  game, or a store whose listing API returns no rows (a disabled store lists
  an empty index; it does not fail). An index read error is not hidden: it
  propagates as `Err`, which IPC maps to the plain error string. Callers
  treat the suggestion as advisory: on an error the UI shows no suggestion.
  `protonup_get_suggestion` (`get_suggestion`) stays on the wire as a
  compatibility API and the inner step of `suggestion_for_game`; do not
  remove the command.
- **Recommended install.** `install_recommended(version)` resolves the
  provider as the first registry entry whose catalog lists the trimmed
  version exactly (cache-first, never forced, with the prerelease setting;
  the default provider when none does) and then calls legacy
  `install_version` with an empty target and `force: false`, so the offline
  gate, root authority and the shared job key stay in one place; in offline
  mode it reads no catalog and returns the same refusal. Neither
  `suggestion_for_game` nor `install_recommended` takes an `InstallOwner`.
  App shutdown cancels the recommended install through the legacy job.
- **Cancel ownership.** A shared runtime-only owner ledger records the
  install before `start_install` returns and removes it when the job ends.
  The adapter derives `InstallOwner` from the injected webview label, never a
  JavaScript argument. This separates windows, **not contexts in one window**.
  Unknown, foreign, completed, already-cancelled and unrelated job ids receive
  the same `NotFound` text (`install operation was not found`) without reaching
  the job registry's cancel path; IPC maps that result to `false`, and own
  active cancellation to `true`.
- **Install root authority.** After the offline check, both install entry
  points bind `target_root` to backend-resolved roots before any job starts.
  The trusted candidates are the install roots derived from every
  backend-discovered Steam root plus the home-relative defaults, excluding
  `invalid-path` candidates. A non-empty target (leading `~` expanded; it must
  be absolute and have no `..`) must canonically equal a trusted candidate.
  A missing path resolves through its deepest existing ancestor. The
  installer then receives the candidate's own spelling. An empty target picks
  core's default among the trusted candidates. A mismatch returns
  `install destination is not a known Proton install root`, and having no
  writable default returns the existing no-writable-root text. Legacy
  `install_version` reports these as `success:false` with `InvalidPath`;
  `start_install` returns `Validation { field: "target_root" }`.
  `resolve_install_roots` lists exactly this trusted set; its
  `steam_client_install_path` argument is not consulted, so a caller's Steam
  path never adds a listed root. Release and checksum downloads revalidate
  every redirect hop against the release-host allowlist (at most 10 hops) and
  report a fixed reason that does not include the redirect target.
- **Uninstall authority.** `ProtonRootSource` supplies backend-discovered Steam
  roots and derived install candidates; its production implementation starts
  from `SteamService::default_client_install_path()` and core Steam discovery,
  while tests inject roots without changing `HOME`. A caller's Steam path is
  honoured only when it canonically matches a backend-discovered root;
  otherwise it is ignored. Root listing is not deletion authority. Plan and
  execute reject relative paths and raw `..`, resolve the tool's parent so an
  alias spelling of a Steam root still matches, check `ensure_within_workspace`
  against valid install
  candidates, then use core's canonical direct-child and system-path checks.
  Execute re-plans before removal rather than trusting a previous client plan;
  these checks do not make deletion race-free.
- **Offline policy.** With `offline_mode` on (or when settings cannot be read,
  which fails closed with its own fixed text), `start_install` returns
  `Unavailable` with `offline mode is enabled` before catalog or job work;
  legacy `install_version` returns `success:false`, `NetworkError` and the same
  text. Catalog reads suppress `force_refresh` and retain cache/stale markers;
  an expired cache can still attempt a live fetch through core's cache-first
  reader. umu refresh and coverage have no new offline gate.
- **Error policy.** Uninstall errors, mapped installer errors, failed/cancelled
  progress and umu refresh errors use fixed path-free policy texts (for
  example, `path is not inside a known Proton install root`, `Proton install
failed`, `failed to refresh the umu database`). Underlying paths, URLs and
  error details are logged with `tracing` only; structured path DTO fields
  remain available.
- **Migration and umu.** Migration scans run blocking discovery off the async
  executor and display-sanitize returned paths; `apply` and `apply_batch` use
  the shared `ProfileWriter`. Bootstrap umu refresh calls `UmuService::refresh`;
  coverage reads the cached CSV, and clearing the GAMEID cache returns the
  deleted row count.

### Install, update, run-executable and prefix deps

`InstallService`, `UpdateService`, `RunExecutableService` and
`PrefixDepsService` own the 16 commands above. `src-tauri` only delegates,
maps errors and relays a run's events; command names, argument keys and event
names are unchanged, and wire changes are additive only: `run_id` (the job
id) on the `update_game` and `run_executable` results and on both
`run-executable-*` payloads (`run-executable-log` is `{ run_id, line }`), and
`in_progress`/`last_recovery` on `PrefixVersionRepairStatus`. `update-log`
stays a bare string, `RunCommandError` keeps its tagged shape, and the
`prefix-dep-*` events echo the raw request `profile_name`/`prefix_path`.

- **App owns spawning.** Core only builds prepared commands
  (`prepare_install`, `build_update_command`, `prepare_run_executable`,
  `prepare_install_packages(..).into_parts()`); Proton runs use core's
  crate-private `build_direct_proton_command_lifecycle_with` and
  winetricks/protontricks (the read-only `list-installed` check included) use
  `host_command_with_env_and_directory_lifecycle`, so under Flatpak
  `--watch-bus` follows `--host`. The shared `services::process` plumbing
  spawns the child with a null stdin, `process_group(0)` and `kill_on_drop`,
  and supervises it with `supervise_child_with_kill`. The prefix-deps restore
  and `list-installed` children also run in their own process group, with a
  timeout that `SIGKILL`s the group and bounded output drains. Installer,
  updater, executable, Proton and prefix paths must be absolute
  (`*PathNotAbsolute` validation errors on the matching field).
- **Shutdown.** App shutdown cancels every job, so quitting CrossHook now
  ends a running installer, updater, ad-hoc executable or dependency install
  instead of orphaning it: `src-tauri` calls
  `App::shutdown(App::DEFAULT_SHUTDOWN_TIMEOUT)` on `RunEvent::Exit` (see
  _Jobs_), and turns `SIGINT`/`SIGTERM`/`SIGHUP` into that same exit.
- **One run, then one completion.** `start_run` returns a `ProcessRun` only
  after the job body signalled `started`, so no output precedes the handle.
  `started` is sent only after the child spawned: a spawn failure fails the
  start call itself (`Io`, with the unused log removed), and a run cancelled
  before the spawn spawns nothing. `ProcessRun::next` yields `RunEvent::Log`
  batches, then exactly one `RunEvent::Finished(Option<C>)` (`None` when the
  job ended without a completion; prefix-deps then reports restore state
  `pending`) and reaps the job; a dropped run is reaped in the background.
  `run_child` returns only after the bounded final log drain, so the
  completion always follows the last log line.
- **Per-prefix exclusivity.** Every job that touches a prefix holds
  `JobKey("prefix:<canonical pfx>")`: `install-game`, `update-game`,
  `run-executable` (resolved prefix, throwaway included),
  `prefix-deps-install`, `prefix-version-repair` and
  `prefix-version-recovery`. A canonical path named `pfx` is keyed as is;
  any other path is keyed on the `<path>/pfx` Proton will create, so a job on
  a fresh compat-data root and a later job on its `pfx` share one key. A
  second job on the
  same prefix (symlink aliases included) gets `Conflict` (`another operation
is already running for this prefix`, or `installation already in progress
for prefix: …` for prefix deps); different prefixes run in parallel.
  `check` takes no key: it runs as an unkeyed `prefix-deps-check` job, so
  app shutdown cancels and waits for it like the others.
- **Check cleanup (YAN-2832).** A `list-installed` check exports a fresh
  random marker, `CROSSHOOK_PREFIX_CHECK_SCOPE=<hex>`, to every process it
  starts (`flatpak-spawn --env` carries it to the host). Its timeout or cancel
  `SIGKILL`s its process group, but that misses Wine processes that
  `setsid()` out and, under Flatpak, the host process itself (killing the
  `flatpak-spawn` proxy only makes the session helper `SIGINT` the host
  group, which a hung winetricks can outlive). So after a timeout, a cancel
  or a tool killed by a signal the job runs `sweep_scope_until_clear` (the
  prefix sweep narrowed to processes that also carry exactly that environ
  entry; on the host under Flatpak) for up to `SWEEP_GRACE`. It never
  signals another process on the prefix, such as a running game or an
  install, and while one uses the prefix it also spares the check's own
  wineserver and Wine services (`SHARED_WINE_PROCESSES`, by `comm`): a game
  that started meanwhile may have attached to them. A signal death is no exit
  code natively and `128 + signal` through `flatpak-spawn`. A check whose
  tool exited by itself is not swept, so a lingering wineserver can still
  save the registry.
- **Installer priority (YAN-3237).** The install-game child starts at
  niceness 10 (`process::priority::run_in_background`), and every process it
  starts (Proton, wineserver, the prefix's services) inherits it. When the
  installer exits, its prefix winds down just as the UI opens the install
  review; at the normal priority the scheduler shared the UI thread's core
  with those processes and the review's opening frames went over 16 ms on
  E1. At niceness 10 they yield to the UI on a shared core and run at full
  speed otherwise. Under Flatpak only the `flatpak-spawn` proxy is lowered:
  the host side does not inherit it (YAN-3281). Update, run-executable and
  prefix-dependency children keep the normal priority.
- **Cancel ownership.** `cancel_update`, `cancel_run_executable` and
  `stop_run_executable` keep their no-argument IPC. A runtime-only owner slot
  (`JobOwner` from the injected webview label) is claimed at the start of
  `update_game`/`run_executable` and records the run's job id and kill
  token. Each window has at most one active run: a second start gets
  `Conflict` (`another run is already active for this window`). A foreign
  owner or no active run is a no-op (`false`); a cancel while the run is
  still being prepared ends it `Cancelled` with nothing spawned. Cancel sends
  `SIGTERM` to the process group and `SIGKILL` after `DEFAULT_KILL_GRACE`,
  and output written after the exit is still drained for up to
  `DRAIN_GRACE`; stop `SIGKILL`s the group at once. After either, the job
  sweeps the prefix (see _Supervision rule_). No stored PID is signalled.
  Install-game has no cancel IPC either: Classic's `install_game` stays on
  the unowned `InstallService::start` (through `run_to_completion`, which
  does not relay the run's log events), so only app shutdown cancels it. The
  native UI starts installs with `InstallService::start_owned(owner, request)`
  and cancels them with `InstallService::cancel(&owner)`: the owner slot is
  claimed before any provisioning or log creation and held until the
  completion was sent (so the same one-run-per-owner `Conflict` applies while
  the installer runs, drains, sweeps or builds its review result), the
  installer's log lines stream on the returned `ProcessRun` before
  `Finished(InstallCompletion)`, a cancel during the preparation ends the run
  `Cancelled` without spawning (provisioning may have completed; the empty
  log is removed), and a cancel after the spawn is the same `SIGTERM`, grace,
  drain and sweep. Prefix-deps installs are cancelled only by app shutdown.
- **Supervision rule: the process group is not the run.** A job's
  `SIGTERM`/`SIGKILL` only reaches its own process group, and the Wine stack
  leaves it on purpose: wineserver daemonizes with `setsid()`, Wine starts
  GUI processes (the executable, `explorer.exe`, `services.exe`,
  `winedevice.exe`, …) double-forked into new sessions (`spawn_process` in
  `ntdll/unix/process.c`), umu-run starts its child with
  `Popen(start_new_session=True)` and pressure-vessel runs bwrap with
  `--new-session` (unless `--terminal=tty` or devel mode). So after a cancel,
  stop or supervision failure of `install-game`, `update-game`,
  `run-executable` or `prefix-deps-install`, the job runs
  `sweep_prefix_until_clear` on its prefix before the completion: it
  `SIGKILL`s every process whose `WINEPREFIX`/`STEAM_COMPAT_DATA_PATH` names
  the prefix and rescans every 50 ms until none is left or `SWEEP_GRACE`
  (1 s) elapsed. This also kills processes on that prefix that CrossHook did
  not start (a game running on it, a manual `winecfg`). Survivors are
  reported in the run log as a count of processes that still use the
  prefix. The safety rules of `kill_processes_using_prefix` apply
  (see _Jobs_): never CrossHook or its ancestors; under Flatpak the sweep
  runs on the host.
- **Throwaway prefixes.** A run without a prefix gets a unique
  `_run-adhoc/<slug>-<suffix>` directory, so same-stem runs never share or
  delete one prefix. The job sweeps it (also after a natural exit, since a
  lingering wineserver must not outlive its prefix) and removes it before
  sending its completion, still holding the key. If processes survive the
  sweep, the prefix is kept and the run log says `The temporary prefix was
not cleaned up because processes still use it.`. Under Flatpak the host
  sweep decides the same way, and a host sweep that cannot run or report keeps
  the prefix. Only a direct child of the
  `_run-adhoc` root is deleted, symlinks are never followed, and a failed
  attempt gets a kill sweep and at most two retries (no shell `rm`); if all
  fail, the log says the prefix could not be removed.
- **Windows-version journal.** `PrefixVersionJournal` (seams `JournalStore`,
  `PrefixVersionRestorer`, `PrefixInUse`) writes the `pending` row before the
  install child spawns. The restore runs on its own 90 s timeout, also after
  a failed install; an install cancelled by app shutdown (the only cancel)
  skips it and leaves the row `pending` for startup recovery, because a
  restore started then would outlive the bounded shutdown. The row is deleted
  only after a restore verified against `system.reg`, a failed restore or a
  failed delete marks it `failed`, and a child that never ran leaves it
  `pending`. Each install first
  recovers a `pending` row of its own prefix and refuses with `This prefix
requires Windows version repair before installing dependencies.` while one
  remains. Startup recovery (`prefix-journal-recovery`, scheduled by
  `App::bootstrap`) retries `pending` rows only, each in a
  `prefix-version-recovery` job under the prefix key; busy and in-use
  prefixes stay `pending` (the in-use probe fails closed under Flatpak, where
  host processes are invisible), and so does a prefix whose restore had not
  started when app shutdown cancelled its job (repair too; a restore already
  running stays bounded by its timeout). `failed` rows wait for an explicit repair,
  and it is skipped when the metadata store is unavailable or under
  `CROSSHOOK_BENCH=1`. Replayed rows are re-validated (tool, verb, App ID,
  binary path, and a stored prefix path that must equal its canonical `pfx`)
  before anything runs; a row that fails is marked `failed`. An explicit
  repair clears the prefix's `last_recovery`, which reports automatic
  recoveries only.
- **Tool selection and offline.** The pure `resolve_tool` runs protontricks
  only on a Steam app's own prefix: a valid nonzero Steam App ID and a target
  prefix that is `compatdata/<App ID>` (or its `pfx`, as requested or
  canonicalized), since protontricks always works on that prefix with the
  Proton Steam picked for the App ID. For a Steam-launched profile it is there
  preferred over winetricks found on `PATH` (a winetricks Settings override is
  honoured; a Proton-run profile keeps winetricks with its own Proton);
  otherwise winetricks on `PATH` is the fallback. winetricks always runs with a Proton build, never
  the system Wine: the prefix's own build (the one Proton's `config_info`
  next to `pfx` names, whose Wine matches the prefix, so it never "updates"
  it) when its `wine` and `wineserver` resolve, else the profile's
  (`steam.proton_path` for Steam launches, `runtime.proton_path` for Proton
  runs). Core sets `WINE`, `WINELOADER` and `WINESERVER` to its
  `files/bin` (or legacy `dist/bin`) Wine and puts that `bin` dir first on
  `PATH`, and the check also sets `WINEDLLOVERRIDES=mscoree,mshtml=` so Wine
  never opens the mono/gecko install prompts. Without a usable Proton build
  the check, install or restore fails with a `proton_path` validation error
  (fixed, path-free text) and winetricks never runs, so the host's system Wine
  never touches a Proton prefix. One ordered resolver, core
  `resolve_proton_build` (YAN-2857), picks the build for the check, the
  install, the replayed restore and an explicit repair, and returns it with
  its source: the first usable build of the prefix's own, then the profile's
  (the checking or installing profile, or the journal row's profile on a
  replay), then (explicit repair only, YAN-2843) the Proton of the profile
  asking for the repair when the prefix it launches in
  (`steam.compatdata_path` for a Steam launch, `runtime.prefix_path` for a
  Proton run) resolves to the same `pfx` (`repair_for`/`repair_status_for`; the Tauri
  commands pass their `profile_name`; a requester on another prefix is no
  candidate). Journal rows store no Proton path. Startup and pre-install
  recovery never use a requesting profile. When no build is usable, the last
  candidate is still used if it names a build, so the command fails with "no
  wine and wineserver binaries" (`ProtonWineNotFound`); with no build at all
  it fails with "set the profile's Proton path" (`ProtonRequired`). The
  prefix's own build is never that fallback. Either way winetricks never
  runs and a replayed row ends `failed`. The repair status's additive `repair_proton` (`source`:
  `prefix_build`, `install_profile`, `requesting_profile` or `missing`, plus
  the build's directory name, never a path, without control or bidi
  characters and at most 64 characters; not resolved while a job holds the
  prefix) lets Classic and native name the
  build before the user repairs; a requesting profile's build may update the
  prefix, and the text says so. A Proton prefix's Wine DLLs are links into
  the build that set it up, so no other build can start Wine in it once that
  build is uninstalled (YAN-3203). When the prefix's `config_info` names a
  build whose directory is gone (a build that still shows but cannot run is
  never replaced) and the repair picked another usable build
  (the installing or the requesting profile's), an explicit repair (never
  startup or pre-install recovery) first sets the prefix up with that build:
  core's `setup_prefix_with_proton` runs `proton run wineboot -u` through the
  lifecycle Proton builder (`STEAM_COMPAT_DATA_PATH` is the `pfx`'s
  compat-data root, own process group, 120 s timeout), which upgrades the
  prefix to that build, then checks that `config_info` records that
  build. App shutdown during the setup skips the restore and leaves the row. A failed setup marks the row `failed` with a path-free error naming
  the build, and winetricks never runs. `repair_proton.sets_up_prefix`
  (additive) tells Classic and native to say plainly that the repair upgrades
  the prefix. winetricks runs with `WINETRICKS_LATEST_VERSION_CHECK=disabled`
  (its online check printed HTTP headers that hid the real error), and a
  failed restore or setup reports Wine's own `wine:` lines first. A failed
  `list-installed` check or install reports only its exit code and a fixed,
  path-free hint for a known cause (core's `wine_failure_hint`: Proton's
  Wine could not start, could not load its system DLLs, or another user owns
  the prefix); the check's sanitized output goes to the app log and the
  install's to its run log (YAN-2846). Check, install and both panels share
  one tool selection (`select_profile_tool`): the repair status's additive
  `dependency_tool` (filled when a profile asks) names the tool that runs
  (`tool`, `from_settings`) and, as `fallback` with a fixed `message`, why it
  is not the one Settings named: an unusable Settings path, or protontricks
  without the App ID or off the app's own compatdata prefix, where winetricks
  runs instead; when no tool can run, `message` is the check's refusal text
  (YAN-2844, YAN-2845). With
  `offline_mode` on, `start_install` returns `Unavailable`
  (`offline mode is enabled`) before any job; install-game, update,
  run-executable, check and repair are ungated.
- **Logs.** Each run logs to the per-user private directory resolved by
  `crosshook_core::runtime_files` (Flatpak
  `$XDG_RUNTIME_DIR/app/dev.crosshook.CrossHook/logs`, native
  `$XDG_RUNTIME_DIR/crosshook/logs`, fallback `$XDG_STATE_HOME/crosshook/logs`,
  never `/tmp`), opened and verified once at bootstrap and pruned there (7 days,
  newest 200). `LogDir::create_log_file` creates the file relative to that directory
  handle (mode `0600`, `O_EXCL|O_NOFOLLOW`); child stdio is attached to clones
  of the returned handle (prefix-deps output goes through the lossy pipe tee and
  is sanitized before it reaches subscribers), never reopened by path. An
  unusable directory fails job starts with the error text
  `no private log directory available`; bootstrap continues. When the
  directory is deleted while the app runs, the next log creation fails with
  `ENOENT`, re-resolves the directory once through the same resolution as
  bootstrap (`runtime_files::launch_log_dir`, or `<data_dir>/logs` for explicit
  roots), swaps the shared handle under its lock and retries; a failed
  re-resolve fails that start with the same text. Path-based reopens (helper scripts, `attach_log_stdio`, the capture
  file) check only the final file (`O_NOFOLLOW`, regular, owned), so they rely
  on the verified directory not being replaced; a group-writable state root
  weakens that. The live tail uses
  `log_tail::follow_file`, pinned to that handle's device and inode.

## Jobs

`App::jobs()` returns the app's `JobRegistry` (also constructible standalone
with `JobRegistry::new(JobRegistryConfig { event_capacity, retention })` or
`Default`, which spawns on the ambient runtime). Job tokens are children of the
app shutdown token, so app shutdown cancels every job. `App::shutdown(timeout)`
cancels the app shutdown token (every job and every `App::spawn` task), then
waits on `wait_idle()` up to `timeout` and returns whether every job finished;
`App::DEFAULT_SHUTDOWN_TIMEOUT` is `DEFAULT_KILL_GRACE` plus `DRAIN_GRACE`
plus `SWEEP_GRACE` plus one second (9 s), so cancelled process groups are
reaped and their prefixes swept before exit.
Quitting while a job runs can delay the exit by up to that bound; a job that
ignores cancel (such as a restore already running) is left behind when it
elapses. `src-tauri` calls it on
`RunEvent::Exit`, after the `[ui]` flush. The startup scans,
umu refresh and background portal requests run as jobs scheduled by
`App::bootstrap` (`startup-scans`, `startup-umu-refresh`,
`startup-background-portal`) and the untracked `prefix-journal-recovery`
job. Proton installs also run through this registry as `protonup-install`
jobs, and the process services as `install-game`, `update-game`,
`run-executable`, `prefix-deps-install`, `prefix-version-repair` and
`prefix-version-recovery` jobs.

| API                                      | Behavior                                                                                                                                                                                     |
| ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `start(JobSpec, \|ctx\| async { .. })`   | Checks the optional `JobKey` (`Conflict`, nothing spawned), creates the bounded channel and the handle's receiver, records the job, then spawns. Returns `JobHandle { id, cancel, events }`. |
| `JobContext`                             | `id()`, `cancel_token()`, `cancelled()`, `log(lines)`, `log_batch`, `progress(JobProgress)`; never blocks; no-op once the job finished, so `Finished` stays last.                            |
| `JobEvents::recv()`                      | `JobEvent { job_id, kind }` with `Log(LogBatch)`, `Progress`, then one `Finished(Outcome)`; `None` afterwards. Lag yields `Log(LogBatch::Dropped { n })`.                                    |
| `subscribe(&JobId)`                      | Live receiver while running; a one-shot `Finished` replay once finished and unreaped; `NotFound` otherwise.                                                                                  |
| `cancel(&JobId)` / `reap` / `outcome`    | Scoped to one job; unknown, foreign, reaped, or evicted ids are `NotFound`. `reap` of a running job is `Conflict`.                                                                           |
| `supervise_child(child, &cancel, grace)` | Child must lead its group (`process_group(0)`, else `InvalidInput`); cancel: `killpg(SIGTERM)`, `SIGKILL` at `grace` if any member lives. Returns `ChildExit::{Natural,Terminated,Killed}`.  |
| `supervise_child_with_kill(..)`          | As `supervise_child`, plus a `kill` token: firing it (before or during the grace) `SIGKILL`s the group at once and yields `ChildExit::Killed`.                                               |
| `is_key_held(&JobKey)`                   | Whether a running job holds the key; released before its `Finished` is published.                                                                                                            |
| `wait_idle()`                            | Resolves once no job is running (jobs started while it waits included).                                                                                                                      |
| `TakeOnceResults<T>`                     | Take-once owner of a job's success value (`claim`, `settle`, `take`, `waiter`); keeps the newest 16 untaken results.                                                                         |

`Outcome` is `Succeeded`, `Failed(AppError)`, or `Cancelled`; job closures
may return `Outcome` or `Result<(), AppError>` (a `Cancelled` error maps to
`Outcome::Cancelled`). On finish the key is released and the outcome stored
before `Finished` is published, so a caller can restart the key immediately. A
panicking job finishes as `Failed` (`Internal`, payload never surfaced); a job
dropped by runtime shutdown finishes as `Cancelled`. Finished outcomes are
retained up to `retention` (default 64, oldest evicted) until reaped.

`TakeOnceResults<T>` is the shared owner of a job's success value for callers
that take it exactly once (the community sync and the Lutris import batch;
the storage scan keeps its own slot). Before the job starts, `claim()` opens
its `ResultClaim`; the job body hands a successful value to
`settle(id, value, &claim)`, which stores it unless the claim was abandoned
and returns the job's `Outcome` (`Failed` only when the slot map is poisoned;
the cancellation policy stays with the caller). `take(&jobs, id)` hands a
value out once, for as long as it is kept, even after the registry reaped or
evicted the job (`None` for a job that stored none, `NotFound` otherwise). A
service's awaitable convenience wraps the claim in a `ResultWaiter`
(`waiter(jobs, id, claim)`): `wait(events)` waits for `Finished`, takes the
value (`take_after_finish`) and reaps the job on every path; dropping it never
cancels the job, it only abandons the claim (a job completing afterwards
stores nothing), discards any stored value and arranges the reap once the job
finishes. The fixed result-slot error text is per owner. Only the newest
`DEFAULT_RESULT_RETENTION` (16) untaken results are kept (`with_retention`
changes the bound): storing a newer value drops the oldest untaken one, so the
latest results keep their take-once guarantee while the map stays bounded.

`supervise_child` checks group leadership on entry and `SIGKILL`s the group if
its future is dropped (task abort, shutdown) before a final result; a natural
exit leaves surviving members alone, and zombie-only groups count as gone.
Under Flatpak, a host command spawned via `flatpak-spawn --host` makes the
local child the proxy, so the signals reach only the proxy. The host process
dies with it only when spawned with `--watch-bus`, so supervised host commands
must be built with `crosshook_core::platform::host_command_lifecycle` or
`crosshook_core::platform::host_command_with_env_and_directory_lifecycle`. The
other public `host_command*` builders omit `--watch-bus`, so cancelling a job
that uses them leaves the host process running.

`jobs` also hosts the process helpers the services share:
`LogDir::create_log_file(…)` (the shared `LogDir` holds the verified
`PrivateDir` that `crosshook_core::runtime_files` opens at bootstrap and
re-resolves once when it was deleted; the resolver refuses a symlinked,
non-directory or foreign-owned directory and tightens a group/world-accessible
one of ours to `0700`; the file `<prefix>-<slug>-<millis>.log` is created
relative to that handle with mode `0600` and `O_EXCL|O_NOFOLLOW`, and the call
returns the path plus the open handle used to attach job child stdio and
pin live tails, including those started by `LaunchService`),
`slugify_target`, `processes_using_prefix` (`/proc/*/environ` scan, no
signals), `kill_processes_using_prefix` (one pass, between throwaway-prefix
removal retries) and `sweep_prefix_until_clear(prefix, grace)` (kill and
rescan until clear; returns `PrefixSweep::{Clear, Incomplete { survivors }}`,
used after every process-job cancel or stop and before a
throwaway prefix is deleted). The scan matches only the values of `WINEPREFIX`
and `STEAM_COMPAT_DATA_PATH`, compared as canonical paths: the prefix itself
or a compat-data root whose `pfx` is the prefix (symlinked aliases match;
siblings, relative values and variables such as `HOME` never do). The sweep
`SIGKILL`s those pids locally with `nix::sys::signal::kill` and never
signals CrossHook's own pid or any of its ancestors. Under Flatpak the
sandbox sees only its own `/proc` and cannot address host pids, while the
jobs' Wine processes run on the host, so both sweeps run there instead: the
POSIX `sh` script `jobs/process/host_sweep/sweep.sh` is started through the
gateway (`host_std_command_lifecycle("sh")`, i.e. `flatpak-spawn --host
--watch-bus`) with the prefix (in host form, through
`normalize_flatpak_host_path`) and a pass count. It applies the same matching
on the host `/proc`, rescans every 50 ms (bounded by passes and wall-clock
seconds), and prints one `killed <pid>` line per process killed and then a
verdict (`clear` or `survivors <n>`). It never signals itself, its ancestors,
or any process carrying `FLATPAK_ID` (a sandboxed process: CrossHook itself
or another Flatpak app). CrossHook's host-side launcher chain (`flatpak run`,
`bwrap`) is not protected by pid; it is spared because it does not carry the
job's prefix. The script fails with `error <reason>` instead of a verdict
when a host tool it needs is missing or it cannot read environ blocks. A host
sweep that cannot start, exits non-zero or without a verdict, or outlives the
grace plus 1 s (it is then killed, and `--watch-bus` ends the host side) is
`Incomplete { survivors: 0 }`, so callers fail closed; the 1 s fits the slack
in the app's shutdown bound. ShellCheck lints the script (`lint.sh`, CI).
Startup recovery's in-use probe uses the same scan but fails
closed under Flatpak (the prefix counts as in use). Log files are created
with `create_new` plus a `-N` uniqueness suffix, so two same-millisecond
runs never share or truncate one log, and a symlink planted at a log name
is skipped, never followed.

`log_tail::follow` opens the log once with `O_NOFOLLOW | O_NONBLOCK`,
accepts only a regular file and never reopens the path: when the file is
renamed, removed or replaced, the tail reads what remains of the original
file and ends. `log_tail::follow_file(path, &file, …)` additionally pins the
tail to the device and inode of the handle the log was created with, so a
file swapped in at the path is never read.

## Storage boundary

- **TOML settings:** `settings.toml` (`SettingsService`)
  and `recent.toml` (`RecentFilesService`). Formats are unchanged except the
  new `[ui]` table (layout and display preferences), unknown keys are
  preserved (including unknown keys inside `[ui]`), and writes are atomic.
  The Library view mode (`settings_set_library_view_mode`) is saved
  immediately through `SettingsService::update`. No migration.
- **SQLite metadata:** `ProfileWriter` writes existing rows only (no new
  tables, schema unchanged): `profiles` (sync state and `is_favorite`),
  `profile_name_history`, `config_revisions`,
  `profile_launch_preset_metadata`, and deletes the cached `health_snapshots`
  row on write. Diagnostics reads metadata status only.
  `LaunchService` writes existing `launch_operations` rows (start and
  finish, with the diagnostic JSON), version snapshots and known-good tags,
  fail-open on a degraded store. `PrefixDepsService` uses the existing
  `prefix_dependency_state` and `prefix_version_restore_journal` (v27)
  tables unchanged; its only addition is the read-only
  `list_prefix_version_restores()` query (no schema change, no migration).
- **Community and discovery:** subscribed taps and external sources live in
  `settings.toml` (written with `SettingsStore::update`, unknown keys kept);
  tap clones live in the tap workspaces; the index, offline state, external
  search cache and ProtonDB cache use existing SQLite tables (no schema
  change). Sync results are runtime-only and are taken once by job id.
- **Profile TOML:** `<profiles>/<name>.toml` through `ProfileStore`, format
  unchanged and byte-identical to the pre-service commands.
- **User-requested export:** the diagnostics `.tar.gz`, written to the chosen
  directory (system temp by default). It includes the kept crash logs as
  `app/crash-*.log` (none when there are no crashes).
- **Crash logs:** `crash_log::CrashLogDir` writes the native UI's panic
  reports to `crashes/` next to `crosshook.log` (`0700`, files `0600`,
  `O_EXCL`/`O_NOFOLLOW`, the 10 newest kept) plus an `unacknowledged` marker
  that Dismiss deletes. Operational log files like launch logs: no TOML, no
  SQLite, no migration; users can view and delete them in the folder.
- **Runtime-only:** the empty `instance.lock` on `$XDG_RUNTIME_DIR` (tmpfs),
  the `dev.crosshook.CrossHook` bus name, the activation relay and the frozen
  `degraded.instance_unguarded` flag; the Background portal grant and its protection state;
  job state, handles, and retained job outcomes; launch sessions, their
  event streams and `session_id`s (never persisted); the startup report,
  its step log and job results (served by `get_startup_report`, never
  persisted); the process services' owner slots (`JobOwner` → active job and
  kill token), the per-prefix recovery ledger behind `last_recovery`, and
  `in_progress` (whether a job holds the prefix key).
- **Ephemeral files:** launch, install, update, run-executable and prefix-deps
  logs and the Flatpak gamescope PID capture file in the per-user private log
  directory (`$XDG_RUNTIME_DIR/.../logs`, fallback `$XDG_STATE_HOME/crosshook/logs`;
  mode `0600`; jobs write through the creation handle, while launch sessions,
  helper scripts and the piped-output tee reopen the path for append with
  `O_NOFOLLOW` and regular-file and owner checks; pruned after 7 days or beyond
  the newest 200, runtime-dir logs cleared at logout); throwaway `_run-adhoc/<slug>-<suffix>` prefixes, deleted by
  their run.

Offline mode gates only community `sync`, external trainer search (see
_Community, Lutris, discovery and ProtonDB_), Proton installs and prefix
dependency installs. Save failures surface as `AppErrorKind::Io`.
A missing portal resolves to `Unavailable`/`NotApplicable` and launches
continue. Users view and edit settings and recent files through the settings
UI; the diagnostics archive is a regular file the user chose to create.

## External links

`external_links::validate(url) -> Result<Url, LinkError>` is the allow-list for every link the
native UI opens (M1-22): `https` only, no user name or password, the default port, ASCII only,
and a domain host equal to `protondb.com` or `steamgriddb.com` (`ALLOWED_HOSTS`) or a subdomain of
one, or exactly `github.com`, `wiki.cachyos.org` or `wiki.winehq.org` (`EXACT_HOSTS`, the built-in
readiness catalog's documentation hosts: no subdomain, so `gist.github.com` and `api.github.com`
are refused; any path on the exact host is opened, the tradeoff of a host-level list). IP hosts,
lookalikes (`protondb.com.evil.tld`), IDN homographs (refused as non-ASCII), control characters
and whitespace (which URL parsing would silently strip) and links over 2048 bytes are refused.
Callers open the returned, re-serialized `Url`, never the raw input. `LinkError` messages never
echo the link. Classic keeps its Tauri capability list as defense in depth.

## Dependencies

`crosshook-core`, `url` (`external_links`), `tokio` (rt-multi-thread, sync, time, macros, process),
`tokio-util` (rt), `futures-core`, `nix` (fs, inotify, poll, process, signal, time, user), `zbus`
(6, `default-rt`, never `tokio`; the same version and backend as `crosshook-core`, see ADR-0002 § Negative), `uuid` (v4), `thiserror`, `serde` (derive),
`serde_json`, `toml`, `tracing`, and `static_assertions`. Dev: `tempfile`,
`tar`, `flate2`, `tokio` (test-util, macros, rt, io-util).
`scripts/check-app-deps.sh` guards against UI-toolkit leakage and a `tokio`-backed zbus.
