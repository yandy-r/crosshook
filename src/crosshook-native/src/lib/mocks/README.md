# Mock Registry — Contributor Guide

This directory implements the browser-mode IPC mock layer used by the `dev:browser`
Vite dev mode (`--mode webdev`). It intercepts every `callCommand()` call that would
otherwise hit a real Tauri backend, and returns synthetic in-memory responses.

---

## Architecture

```
lib/mocks/
├── index.ts          — orchestrator: builds and exports the handler Map
├── store.ts          — singleton in-memory state (settings, profiles, …)
├── eventBus.ts       — typed emitMockEvent for handlers (backend event names only)
├── unmocked-events.txt — backend events the mocks never emit, each with a reason
├── handlers/
│   ├── settings.ts   — settings_* and recent_files_* commands
│   ├── startup.ts    — get_startup_report (auto-load, onboarding, job states)
│   ├── profile.ts    — profile_* lifecycle + mutations + config history
│   ├── launch.ts     — launch_*, preview/validate, gamescope session probe
│   ├── launchSessions.ts — mock session registry: list_running_sessions,
│   │                      launch_reset_sessions, launch-session-changed events
│   │                      (game sessions outlive helper completion and end on
│   │                      reset; trainer sessions end at completion)
│   ├── install.ts    — install_game (result only; the backend emits no install events)
│   ├── update.ts     — update_game, cancel_update, update-log + update-complete events
│   ├── health.ts     — batch_validate_profiles, version status, snapshot cache
│   ├── onboarding.ts — readiness check, trainer guidance
│   ├── proton.ts     — Proton install discovery and migrations
│   ├── protonup.ts   — ProtonUp catalog + install (no real download)
│   ├── protondb.ts   — ProtonDB lookup + suggestions + dismissal tracking
│   ├── community.ts  — community profile index, taps, sync, import/export
│   ├── launcher.ts   — desktop launcher export, delete, rename, preview
│   ├── library.ts       — cover art fetch, Steam metadata auto-populate
│   ├── lutris.ts        — Lutris import preview + profile import
│   ├── steam-library.ts — Steam library scan + bulk profile import
│   ├── collections.ts   — collection_* CRUD, defaults, TOML import/export
│   ├── mods.ts          — profile mod list, detection, coexistence analysis
│   ├── umu_database.ts  — umu coverage check + lookup cache reset
│   ├── run_executable.ts — run_executable, cancel/stop, run-executable-log +
│   │                      run-executable-complete events (keyed by run_id)
│   ├── prefix_deps.ts   — winetricks detection, dependency check/install
│   │                      (prefix-dep-log + prefix-dep-complete events),
│   │                      prefix Windows-version repair status/repair
│   └── system.ts        — discovery, prefix storage, diagnostics,
│                          optimization
└── README.md
```

**Total commands registered**: 152 IPC commands (155 `map.set` entries under
`handlers/`, minus 3 dev-only `_mock_*` helpers) through 22 `register*` calls
in `index.ts`. `./scripts/check-mock-coverage.sh` reports no missing or
orphaned handlers against the Rust `#[tauri::command]` surface, and no
uncovered or orphaned events (see [Keeping mocks in sync with IPC](#keeping-mocks-in-sync-with-ipc)).
`ipc.ts` dynamically imports `./mocks` and calls `registerMocks()` when running in
`webdev` mode. The returned `Map<string, Handler>` is used to dispatch every
`callCommand()` invocation.

---

## Keeping mocks in sync with IPC

Playwright smoke runs against these mocks and is the parity oracle for the
native UI migration, so a stale mock silently invalidates it. Any PR that adds,
changes or removes an IPC command or event updates the mocks in the same PR:

1. **Command** (`#[tauri::command]` in `src-tauri` or `crosshook-core`): add or
   remove the matching `map.set('<command>', …)` handler.
2. **Event**: name it with a `pub const <NAME>_EVENT: &str` in
   `crates/crosshook-app/src/ipc/` (never a string literal in `WireEvent::new`
   or `emit`), add its payload type to `BackendEventPayloads` in
   `src/types/backend-events.ts`, then either emit it from a handler with
   `emitMockEvent` from `../eventBus` or add a line to `unmocked-events.txt`:
   `<event-name> <reason>`.
3. **Payload change**: update the type in `src/types/` that
   `BackendEventPayloads` points at. The typed `emitMockEvent` makes every mock
   emitter with the old shape fail `npm run typecheck`.
4. Run `./scripts/check-mock-coverage.sh` (also `npm run dev:browser:check`),
   `npm run typecheck` and `npm run test:smoke`.

The gate fails on: commands without a mock, mocks without a command, backend
events that are neither emitted by a mock nor allow-listed, mock events the
backend never emits, stale, redundant or reasonless `unmocked-events.txt`
entries, backend events missing from `BackendEventPayloads` (and the reverse),
inline event-name literals in Rust, unresolvable emitter constants, and
handlers importing the untyped `emitMockEvent` from `lib/events`.
`./scripts/check-mock-coverage.sh --self-test` exercises each rule. An
`emitMockEvent` call in a comment or in unreachable code still counts as an
emitter, so delete emitters rather than commenting them out. Tests may
keep using the untyped `emitMockEvent` from `@/lib/events` to send malformed
payloads.

`.github/CODEOWNERS` assigns the mock layer, the gate and the
`generate_handler!` list to one reviewer until the React frontend is removed
(M7), which also removes this gate.

---

## How to Add a New Handler Domain

1. Create `handlers/<domain>.ts`:

```ts
import type { Handler } from '../index';
import { getStore } from '../store';

export function register<Domain>(map: Map<string, Handler>): void {
  map.set('some_command', (_args) => {
    const store = getStore();
    return store.someField;
  });
}
```

2. Import and call it in `index.ts`:

```ts
import { registerDomain } from './handlers/<domain>';

export function registerMocks(): Map<string, Handler> {
  const map = new Map<string, Handler>();
  // …existing registrations…
  registerDomain(map);
  return map;
}
```

3. Add any new state fields to `MockStore` in `store.ts` and seed them in
   `getStore()`.

Error prefix: use `[dev-mock]` in all thrown errors so they are identifiable in
the browser console, e.g.:

```ts
throw new Error('[dev-mock] profile not found: ' + id);
```

---

## The `getStore()` Singleton

`store.ts` exports a lazy singleton that is initialised on first call:

```ts
import { getStore, resetStore } from '../store';

const store = getStore(); // initialises on first access
resetStore(); // wipes state; next getStore() returns a fresh copy
```

**HMR behaviour**: Vite HMR resets the store on any handler edit — you get clean
state on save. This is intentional: mocks are fixtures, not persistent state.
If you need a specific starting state for manual testing, seed it directly in
`getStore()` or add a `?fixture=<name>` switcher.

---

## `profiles-changed` Event Shape

Profile mock handlers emit `profiles-changed` only through
`emitProfilesChanged()` in `handlers/profile-utils.ts`. The payload is the shared
`ProfilesChangedPayload` from `types/profile-events.ts`, which is the same object the
Tauri bridge sends. Do not call `emitMockEvent('profiles-changed', …)` directly, and do
not add a second payload schema. The legacy `{ name, action }` and bare-string forms
are gone. `parseProfilesChanged()` treats them as a conservative resync.

```ts
{ reason: { kind: 'renamed', from: 'Old Name' }, names: ['New Name'] }
```

| Handler(s)                                                                           | `reason.kind`      | `names`             |
| ------------------------------------------------------------------------------------ | ------------------ | ------------------- |
| `profile_save`, section saves, optimizations, command arguments, `_mock_add_profile` | `saved`            | `[profile]`         |
| `protondb_accept_suggestion` (catalog and env var)                                   | `saved`            | `[profile]`         |
| `profile_delete`, `_mock_remove_profile`                                             | `deleted`          | `[removed]`         |
| `profile_duplicate`                                                                  | `duplicated`       | `[copy]`            |
| `profile_rename`                                                                     | `renamed` + `from` | `[new]`             |
| `profile_set_favorite`                                                               | `favorite_toggled` | `[profile]`         |
| `profile_config_rollback`                                                            | `rolled_back`      | `[profile]`         |
| bundled and manual optimization presets                                              | `preset_applied`   | `[profile]`         |
| `lutris_import_profiles`                                                             | `imported`         | imported names only |
| `steam_library_import`                                                               | `imported`         | imported names only |
| `community_import_profile`                                                           | `imported`         | `[profile_name]`    |
| `community_import_catalog_revision`                                                  | `imported`         | `[profile_name]`    |
| `apply_proton_migration`, `apply_batch_migration`                                    | `migrated`         | applied names only  |

These rules mirror the backend:

- An event is emitted only after the mock state mutation succeeds.
- Validation failures, not-found errors, a same-name rename, failed or skipped
  migrations, and Lutris and Steam library imports where nothing was imported emit
  nothing.
- A batch emits exactly one event.
- `names: []` is reserved for the bridge's resync, so mocks never send it.
- `profile_rename` returns a realistic `hadLauncher`. It is `true` for non-native
  profiles that have a trainer path, because those are the profiles that can have
  exported launchers.

---

## Fixture Content Policy

All synthetic data must satisfy these constraints (BR-7):

- **Game names**: fictional or clearly synthetic — e.g. `"Synthetic Quest"`,
  `"Dev Test Game"`. No real game titles.
- **Steam App IDs**: use values ≥ `9999001` to avoid collisions with real Steam
  catalog entries.
- **File paths**: use `/mock/…` prefixes only (e.g. `/mock/games/synthetic-quest/`).
  No real system paths.
- **No real network activity**: mocks must never make HTTP requests or access
  the filesystem.

---

## `?fixture=` URL Switcher

Select a named fixture scenario via the URL query parameter `?fixture=<name>`.
Parsed once at module init in `lib/fixture.ts` (so a reload is required to
change it) and dispatched per-handler. Unknown values fall back to `populated`.

| Value       | Behavior                                                                                       |
| ----------- | ---------------------------------------------------------------------------------------------- |
| `populated` | Default. Returns demo data with seeded profiles, settings, and history.                        |
| `empty`     | Empty arrays / `null` for list/load handlers. Mutations still succeed.                         |
| `error`     | Fallible commands throw `[dev-mock] forced error`. Shell-critical reads still resolve (BR-11). |
| `loading`   | Non-shell-critical handlers return a never-resolving promise so loading UIs stay visible.      |

The chip label reflects the active fixture, e.g. `DEV · empty`.

---

## Orthogonal Debug Toggles (BR-12)

Six orthogonal toggles can be combined freely with each other AND with the
fixture switcher above. Like `?fixture=`, they are parsed once at module init
(in `lib/toggles.ts`) and a reload is required to change them.

| Toggle                    | Effect                                                                                                                |
| ------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `?delay=<ms>`             | Adds `setTimeout(<ms>)` artificial latency before EVERY mock handler runs.                                            |
| `?errors=true`            | Rejects mutating commands with a synthetic `[dev-mock] forced error`. Reads succeed.                                  |
| `?onboarding=show`        | Forces `report.onboarding.show` (and `has_profiles: false`) in the mock `get_startup_report` so the wizard surfaces.  |
| `?autoload=<profile>`     | The mock startup report auto-loads `<profile>` when it exists (URL-encode spaces).                                    |
| `?metadata=newer`         | `metadata_store_status` and the startup report return `newer_schema` for the degraded-DB banner.                      |
| `?metadata=disabled`      | `metadata_store_status` and the startup report return `disabled` (with a mock reason).                                |
| `?steamDeckCaveats=show`  | `check_generalized_readiness` populates `steam_deck_caveats` (when not yet dismissed).                                            |

`?delay` and `?errors` are implemented as a `wrapHandler()` middleware in
`lib/mocks/wrapHandler.ts` that wraps every registered handler exactly once
during `registerMocks()`. `?onboarding=show` and `?autoload=` only affect the
payload of the `get_startup_report` mock handler (`handlers/startup.ts`), and
`?metadata=` feeds both that handler and `metadata_store_status`;
the shell pulls the report on mount, so no event
synthesis is involved. The mock report models a backend whose startup is
already finished: every job is `complete` at t=0 and the mock never emits
`startup-job-finished` or `offline-readiness-scan-complete`, so consumers always
take their "already complete" path in browser dev mode (`profile-health-batch-complete`
and `version-scan-complete` are emitted only by the health and version-check
command mocks). Failed/skipped/late-job
paths are covered by Vitest, not by the mocks.

**`?fixture=empty` opens onboarding by itself.** The mock startup report mirrors
the backend rule `show && !has_profiles`, where `show = !onboarding_completed`.
With default mock settings (`onboarding_completed: false`) the empty fixture
therefore opens the onboarding wizard automatically; before the startup report
it needed `?onboarding=show`. Complete onboarding (or seed
`onboarding_completed: true` in the mock settings) to see the empty library
without the wizard.

**Read detection**: `?errors=true` exempts read commands so the app shell can
render. `wrapHandler.ts` uses an explicit allow-list (`SHELL_CRITICAL_READS`
plus `EXPLICIT_READ_COMMANDS`) and a verb/noun regex heuristic
(`get_`, `list_`, `load_`, `_load`, `_list`, …). Add new shell-critical reads
to `SHELL_CRITICAL_READS` if they boot the app.

**Stacking with fixtures**: a never-resolving promise from `?fixture=loading`
trumps `?delay=<ms>` because the delay lives outside the handler — once the
delay finishes, the inner promise still hangs forever.

### Combination examples

```
http://localhost:5173/?fixture=empty&delay=800
        Empty data + 800ms artificial latency. Chip: DEV · empty · 800ms

http://localhost:5173/?errors=true&delay=200
        Mutation errors + 200ms latency. Chip: DEV · populated · errors · 200ms

http://localhost:5173/?fixture=error&onboarding=show
        Error fixture + onboarding via the startup report. Chip: DEV · error · onboarding

http://localhost:5173/?fixture=empty&errors=true&delay=400&onboarding=show
        All four. Chip: DEV · empty · errors · 400ms · onboarding
```

The dev-mode chip in the lower-right corner shows the active fixture and
toggle fragments separated by `·`. Order is deterministic
(`fixture, errors, delay, onboarding`) so screenshots are stable across
reloads with the same URL.

---

## Do Not Deploy Warning

`vite build --mode webdev` compiles the mock layer into the output bundle. If
that output were uploaded to a web host it would ship mock code as a public
website — this is an intentional foot-gun. The `dev:browser` script is only
meant for local development. Never publish the `webdev` build output.

Production bundle validation must continue to reject mock code. Release CI runs
the mock-code sentinel against the production JavaScript assets emitted by the
Tauri release-binary build before those assets are staged into Flatpak. Keep the
sentinel tied to production bundle contents, not to a specific package artifact.

---

## Cross-References

- `lib/ipc.ts` — dynamic import point; dispatches commands to this registry
- `lib/events.ts` — untyped `emitMockEvent` bus (wrapped by the typed `eventBus.ts`)
- `types/backend-events.ts` — backend event names and payload types
- `lib/runtime.ts` — `isTauri()` guard used in `events.ts`
