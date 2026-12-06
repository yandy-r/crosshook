# crosshook-view-model

Pure, toolkit-agnostic view state and reducers for CrossHook screens. A
screen's view-model owns its state and turns each intent (a user action or a
service result) into a new state plus a list of effects: plain data that
describes service calls. The UI bridge (iced, gpui, or a test) executes the
effects and feeds each result back as another intent. The same view-model
drives every toolkit, and its tests need no UI, runtime or disk.

Contents: the `ViewModel` trait, `Form<T>` (dirty/touched tracking and a
submit state machine), the `ServiceError` mirror of `crosshook_app::AppError`,
two worked screens (`library`, `settings`), the launch view-models
(`launch`: dependency gate, pipeline and its detail panel, options sub-tabs),
the Hero Detail model (`hero`), the profile autosave state machine
(`profile::autosave`),
the profile editor (`profile::editor`), its pure backdrop contrast
(`profile::backdrop`), the onboarding wizard (`onboarding`), and the `testing` harness.

## Rules

A view-model is a function of its state and the intents it receives. It never:

| Banned                          | Why                                                                                             |
| ------------------------------- | ----------------------------------------------------------------------------------------------- |
| tokio / async runtime           | The bridge owns concurrency. A runtime here would tie reducers to one executor.                 |
| File, network or process I/O    | Service calls are effects; the bridge runs them through `crosshook-app`.                        |
| UI toolkit types                | One view-model serves iced, gpui and tests.                                                     |
| Clocks (`SystemTime`/`Instant`) | Time arrives as intent data, so reductions are deterministic and replayable.                    |
| Environment reads               | Same reason. Error messages arrive already sanitized; re-sanitizing would read `$HOME`.         |
| Logging (`tracing`, `log`)      | No side effects. Report state through selectors; the bridge logs. No logging dependency exists. |

Enforcement:

- `lib.rs`: `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, and
  `#![deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)]`.
- Crate-local `clippy.toml` bans **concrete items**, by category: `std::fs`
  functions and `File`/`OpenOptions`/`DirBuilder`; the filesystem methods of
  `Path` (existence, metadata, symlink and directory reads); process control
  (`Command`, `Child`, `exit`, `abort`); threads (`sleep`, `spawn`, `scope`,
  `Builder`); environment and working-directory reads and writes
  (`std::env` variables, arguments, current and temp directory); clocks
  (`now` and `elapsed` on `SystemTime`/`Instant`); console I/O
  (`std::io::{stdin, stdout, stderr}`); TCP, UDP and Unix sockets; and a few
  tokio items. Clippy does not match module paths or globs (`std::fs`,
  `tokio::*`): an entry that does not resolve to a concrete item only prints a
  warning, which `-D warnings` does not make fatal, so every entry names an
  item and the CI clippy step fails on that warning. The tokio entries are
  inert while tokio is not a dependency.
- `scripts/check-app-deps.sh` is the real tokio guard: it fails when the
  crate's default tree (normal, build and dev edges) contains a UI toolkit
  crate (`tauri`, `wry`, `webkit2gtk`, `gtk`, `glib`, `iced`, `gpui`, `winit`
  and families) or an async runtime (`tokio`, `mio`, `async-std`, `smol`,
  `async-executor`, `futures-executor` and their families). CI runs it with
  `--selftest` in the `rust` job of `.github/workflows/lint.yml`.

## `ViewModel` contract

```rust,ignore
pub trait ViewModel {
    type Intent;
    type Effect;
    fn reduce(&mut self, intent: Self::Intent) -> Vec<Self::Effect>;
}
```

- `reduce` applies one intent and returns the effects to run, **in order**.
  An empty `Vec` does not allocate.
- Service results come back as intents (`ProfilesLoaded(Result<..>)`,
  `SaveFinished { id, result }`), never as callbacks.
- Effects are data (`Debug + Clone + PartialEq + Eq`), never closures or
  futures, so tests compare them exactly.
- State fields are private; the view reads selectors. Derived lists are
  cached inside `reduce`, so selectors are cheap enough to call every frame.

Bridge sketch (no bridge exists yet; screens are ported in M2). In iced,
`update` reduces the intent and batches one task per effect:

```rust,ignore
fn update(&mut self, message: Message) -> Task<Message> {
    let Message::Library(intent) = message;
    Task::batch(self.library.reduce(intent).into_iter().map(|effect| match effect {
        LibraryEffect::LoadProfiles => Task::perform(load_cards(self.app.clone()), |result| {
            Message::Library(LibraryIntent::ProfilesLoaded(result))
        }),
        LibraryEffect::SetFavorite { name, favorite } => { /* ProfileWriter, then FavoriteSaved { name, favorite, result } */ }
        LibraryEffect::RequestRunningSessions { token } => { /* snapshot, then RunningSnapshot { token, .. } */ }
    }))
}
```

In gpui the bridge calls `entity.update(cx, |vm, cx| vm.reduce(intent))` and
`cx.spawn`s one task per returned effect; each task updates the entity with
the result intent. Service calls map `AppError` into `ServiceError` (`From`,
`app` feature) before building the result intent.

## `Form<T>`

A screen describes its fields with `FormModel` and owns a `Form<T>`:

- `type Field`: one enum variant per field (`Copy + Ord`, so error and
  touched maps are deterministic). `FIELDS` lists them in display order.
- `field_id(Field) -> &'static str`: the backend id, exactly as
  `AppErrorKind::Validation { field }` reports it. The only place the string
  appears; ids must be unique (debug-asserted in `Form::new`).
- `field_changed(&self, other, field)`: per-field change detection. Dirty is
  **derived** (value vs baseline), so editing a field back to its original
  value makes it pristine again. Touched state and errors are stored.
- `validate()`: client-side syntactic checks, no I/O. Messages are
  `&'static str`, so user input never ends up in error text.

The form never emits effects. The screen calls `begin_submit()`, turns the
returned `(SubmitId, snapshot)` into its own save effect, and feeds the
result back through `finish_submit(id, result)`.

### Submit state machine

| From                         | Event                               | To                 |
| ---------------------------- | ----------------------------------- | ------------------ |
| `Idle`/`Succeeded`/`Failed`  | `begin_submit`, client-valid        | `Submitting(id)`   |
| `Idle`/`Succeeded`/`Failed`  | `begin_submit`, client-invalid      | `Failed`           |
| `Submitting(_)`              | `begin_submit`                      | unchanged (`None`) |
| `Submitting(id)`             | `finish_submit(id, Ok)`             | `Succeeded`        |
| `Submitting(id)`             | `finish_submit(id, Err(Cancelled))` | `Idle`             |
| `Submitting(id)`             | `finish_submit(id, Err(_))`         | `Failed`           |
| `Submitting(x)` or any other | `finish_submit(y != x, _)`          | unchanged          |
| `Succeeded`/`Failed`         | `edit`                              | `Idle`             |

- A client-invalid submit returns `None`, records the field errors and
  touches every field.
- Success makes the **submitted snapshot** the new baseline. Edits made while
  submitting are kept and stay dirty after the save.
- `edit` outside `Submitting` clears the edited field's error and the form
  error; other fields' errors stay.
- `SubmitId`s increase per form and survive `reset`, so a result of an attempt
  started before an external reload stays stale.
- `can_submit()` is `true` when nothing is in flight and some field is dirty.

### Error mapping

`apply_errors` (also used by `finish_submit`) maps one `ServiceError` and ends
any in-flight attempt:

| `ServiceErrorKind`                                      | Shown as                              | State    |
| ------------------------------------------------------- | ------------------------------------- | -------- |
| `Validation { field }`, `field` is a form field id      | that field's error; field touched     | `Failed` |
| `Validation { field }`, unknown id (e.g. `"settings"`)  | form error (banner), message verbatim | `Failed` |
| `NotFound`, `Conflict`, `Unavailable`, `Io`, `Internal` | form error (banner), message verbatim | `Failed` |
| `Cancelled`                                             | nothing; existing errors untouched    | `Idle`   |

Every non-cancelled error replaces the previous field and form errors.
Messages are already sanitized by `crosshook-app`; the crate never calls
`sanitize_message`. The `match` is exhaustive, so a new kind must decide where
it shows.

`show_error` shows an error from a call other than the submit (such as a
load) with the same mapping, but leaves the submit cycle alone: the submit
state, the submitted snapshot and the id are kept, so a save in flight still
finishes with its own result and a second `begin_submit` is still refused.
`Cancelled` shows nothing and changes nothing.

## Library example

`library::LibraryViewModel` ports the React library page (`LibraryPage.tsx`,
`useLibraryProfiles.ts`, `runningSessionsStore.ts`). The pipeline is
**search → filter → sort**; search and filter are independent row predicates
and sort always runs last.

- **Search**: the query is trimmed (`str::trim`) and lowercased; a card
  matches when its lowercase `name` or `game_name` contains it. Empty matches
  all. `str::trim` strips U+0085 and keeps U+FEFF, the reverse of JS `trim`;
  this only matters for queries made entirely of those characters.
- **Filters**: `All`; `Favorites`; `Installed` (Steam App ID non-empty and not
  `"0"`, meaning "has an art app id", not "installed on disk"); and
  `CurrentlyRunning` (exact, case-sensitive name with a live game session).
- **Sorts**: `Recent` keeps source order (the backend's name byte order);
  `Name` uses `select::name_order`. The TS keys `recentlyLaunched`,
  `lastPlayed` and `playtime` are dead in React and not ported.
- **Comparator**: key is `game_name` when non-empty, else `name`. Compare the
  lowercase key, then the key with ASCII case swapped (lowercase before
  uppercase), then `name` (unique, so the order is total and
  input-order-independent). It matches ICU `localeCompare` for ASCII letters,
  digits and spaces. Known divergences, not fixed (no ICU dependency): ASCII
  punctuation such as `_` sorts after digits (ICU: before); accented letters
  sort after `z` (ICU: next to their base letter). Neither sorts numbers
  numerically (`"Game 10"` before `"Game 2"`).
- **Selectors** (`select` module): `visible_indices` takes the lowercase keys
  from `search_keys(&cards)` (two per card: name, game name). Build them once
  per load, not per frame; a mismatched key slice panics in debug builds.
  `LibraryViewModel` does this itself and caches the visible indices.
- **Favorites** are optimistic: `ToggleFavorite` flips the card and emits
  `SetFavorite { name, favorite }`; the bridge echoes both in
  `FavoriteSaved { name, favorite, result }`. Per profile the view-model keeps
  the confirmed value (`Ok` confirms the echoed `favorite`; `Err` leaves it
  and adds a `LibraryNotice::FavoriteNotSaved` toast), the latest requested value and the number of saves
  in flight. While saves are in flight the card shows the latest request; once
  none are, it shows the confirmed value. A `ProfilesLoaded` taken while saves
  are in flight makes the loaded value the confirmed one of those profiles
  (what a failed save falls back to) but keeps their latest request on the
  cards; other cards take the loaded value. Replies may arrive in any order.
  A favorite-only change (`favorite_toggled`) sends `RefreshFavorites`, which
  re-reads only the favorite names (`LoadFavorites` → `FavoritesLoaded`) with
  the same pending-save rule, never every profile and never health. Without a
  metadata store (`SetFavoritesAvailable(false)`) toggles are ignored and the
  `Favorites` filter falls back to `All`.
- **View mode** (`[ui] library_view_mode`, TOML): `LoadViewMode` reads the
  stored value (`ViewModeLoaded`, ignored once the user picked one; a read
  error keeps `Grid`). `SetViewMode` applies at once and emits `SaveViewMode`
  only when the mode changed; the bridge writes saves in request order, and a
  failed `ViewModeSaved` keeps the mode for the session and adds a
  `LibraryNotice::ViewModeNotSaved`.
- **Selection** (`Select`) is kept by name, so it survives search, filter and
  reloads; `selected()` is `None` once the profile is gone.
- **Collection assignment** (`library::collections`, YAN-2722): pure
  selectors for the card menu's Add to collection. `collection_choices` marks
  the collections a game is in (store order, at most `MAX_COLLECTION_CHOICES`
  rows; each row's `label()` is “Add to …” or “Remove from …”), and
  `check_new_collection_name` trims a new name and refuses an empty one or one
  another collection has (case-sensitive, like the `collections.name` column).
- **Load state**: `load_state()` is `Loading` until the first load answers,
  `Failed` when that first load failed, then `Loaded`; `has_no_profiles()`
  tells the empty library from a search with no matches.
- **Notices** (toasts) are kept as numbered entries, at most
  `NOTICE_HISTORY`; the UI shows `notices_after(last_seen)`, so reading them
  needs no state change.
- **Currently Playing count**: distinct profile names with a live **game**
  session. Trainer and anonymous (unsaved) sessions do not count, and the
  count is not intersected with loaded profiles (React parity). The UI hides
  the badge at 0.
- **Session seq contract** (`RunningProfiles`, matching `crosshook-app`
  `services/launch/sessions.rs` and the `fetchToken` model of
  `runningSessionsStore.ts`): the bridge subscribes to session events first,
  then sends `Start`, which emits the first
  `RequestRunningSessions { token }`. The bridge never requests a snapshot on
  its own and answers each request with
  `RunningSnapshot { token, sessions, seq }` (`running_snapshot` supplies
  `sessions` and `seq`). Each request gets a
  new token and supersedes the previous one; only the reply carrying the
  latest token applies, so an older reply can never replace a newer one.
  Until that reply arrives (before the first snapshot, after `Resync`, after
  overflow), events are buffered, at most 1024; on overflow the buffer is
  dropped and one new request is emitted. The reply replaces the state and
  applies the buffered events with `seq > snapshot.seq`. Once synced, events
  with `seq <= snapshot.seq` are ignored; a duplicate start or an exit for an
  unknown id is a no-op. `Resync` emits a new `RequestRunningSessions`.

```rust
use crosshook_view_model::library::{
    LibraryEffect, LibraryFilter, LibraryIntent, LibrarySort, LibraryViewModel, ProfileCard,
    RunningSession, SessionEvent, SessionId, SessionKind,
};
use crosshook_view_model::ViewModel;

let card = |name: &str, game: &str| ProfileCard {
    name: name.into(),
    game_name: game.into(),
    steam_app_id: String::new(),
    custom_cover_art_path: None,
    custom_portrait_art_path: None,
    is_favorite: false,
    version: None,
};
let mut vm = LibraryViewModel::default();
assert_eq!(vm.reduce(LibraryIntent::Refresh), [LibraryEffect::LoadProfiles]);
vm.reduce(LibraryIntent::ProfilesLoaded(Ok(vec![
    card("beta", "Zeta Quest"),
    card("alpha", ""),
])));
vm.reduce(LibraryIntent::SetSort(LibrarySort::Name));
assert_eq!(vm.visible_names().collect::<Vec<_>>(), ["alpha", "beta"]);

// Optimistic favorite: the card flips now; the bridge persists it and echoes
// the request back with the result.
assert_eq!(
    vm.reduce(LibraryIntent::ToggleFavorite("beta".into())),
    [LibraryEffect::SetFavorite { name: "beta".into(), favorite: true }]
);
vm.reduce(LibraryIntent::SetFilter(LibraryFilter::Favorites));
assert_eq!(vm.visible_names().collect::<Vec<_>>(), ["beta"]);
vm.reduce(LibraryIntent::FavoriteSaved {
    name: "beta".into(),
    favorite: true,
    result: Ok(()),
});

// Subscribed first, then `Start`: events are buffered until the reply to the
// latest request arrives.
assert_eq!(
    vm.reduce(LibraryIntent::Start),
    [LibraryEffect::RequestRunningSessions { token: 1 }]
);
vm.reduce(LibraryIntent::Session(SessionEvent::Started {
    session_id: SessionId::new("s2"),
    profile_name: Some("beta".into()),
    kind: SessionKind::Game,
    seq: 8,
}));
vm.reduce(LibraryIntent::RunningSnapshot {
    token: 1,
    sessions: vec![RunningSession {
        session_id: SessionId::new("s1"),
        profile_name: Some("alpha".into()),
        kind: SessionKind::Game,
    }],
    seq: 7,
});
assert_eq!(vm.currently_playing_count(), 2); // snapshot + buffered seq 8
assert_eq!(
    vm.reduce(LibraryIntent::Session(SessionEvent::Resync)),
    [LibraryEffect::RequestRunningSessions { token: 2 }]
);
```

With the `app` feature, `ProfileCard::from_summary(&summary, is_favorite)`,
`running_snapshot(&RunningSessions)` (the `sessions` and `seq` of
`RunningSnapshot`; the bridge adds the request's `token`) and
`session_event(&AppEvent)` convert `crosshook-app` types. `session_event` is a
function returning `Option` because `AppEvent` is `#[non_exhaustive]`; events
other than session start/exit and `Resync` map to `None`.

## Settings example

`settings::SettingsViewModel` drives a `Form<SettingsFields>` with one field
of each kind:

| Field                | Input                          | Errors from                                                                          |
| -------------------- | ------------------------------ | ------------------------------------------------------------------------------------ |
| `profiles_directory` | text; trimmed, empty = default | backend `Validation { field: "profiles_directory" }` from `SettingsService::load`    |
| `recent_files_limit` | numeric text                   | client check: integer in `1..=100` (`RECENT_FILES_LIMIT_MESSAGE`); core still clamps |
| `log_filter`         | select over `LogFilter`        | none (select; dirty when changed)                                                    |

`Submit` emits `SettingsEffect::Save { id, request }`, where
`SettingsSaveRequest` carries the parsed values; the bridge answers with
`SaveFinished { id, result }`. `Loaded(fields)` resets the form after an
external reload. `LoadFailed(error)` shows a failed load on the form with
`Form::show_error`, so a save in flight is not affected: `SettingsService::load`
reports a profiles directory it cannot resolve as
`Validation { field: "profiles_directory" }`, which lands on that field.
`LogFilter::parse` reads the stored `log_filter` string (trimmed;
the lowercase `as_str` names; empty means `Info`, the backend default). Other
backend values, such as directives like `crosshook=debug`, return `None`: the
example select cannot represent them.

```rust
use crosshook_view_model::settings::{
    LogFilter, SettingsEffect, SettingsField, SettingsFields, SettingsIntent, SettingsViewModel,
    RECENT_FILES_LIMIT_MESSAGE,
};
use crosshook_view_model::{ServiceError, SubmitState, ViewModel};

let mut vm = SettingsViewModel::new(SettingsFields {
    profiles_directory: String::new(),
    recent_files_limit: "10".into(),
    log_filter: LogFilter::Info,
});

// Client check fails: no effect, field error shown.
vm.reduce(SettingsIntent::EditRecentFilesLimit("500".into()));
assert!(vm.reduce(SettingsIntent::Submit).is_empty());
assert_eq!(
    vm.form().error(SettingsField::RecentFilesLimit),
    Some(RECENT_FILES_LIMIT_MESSAGE)
);

// Valid submit: one Save effect with the parsed request.
vm.reduce(SettingsIntent::EditRecentFilesLimit("25".into()));
vm.reduce(SettingsIntent::EditProfilesDirectory("  /games/profiles ".into()));
let effects = vm.reduce(SettingsIntent::Submit);
let SettingsEffect::Save { id, request } = &effects[0];
assert_eq!(request.profiles_directory, "/games/profiles");
assert_eq!(request.recent_files_limit, 25);

// The save succeeds: the submitted values become the new baseline.
vm.reduce(SettingsIntent::SaveFinished { id: *id, result: Ok(()) });
assert_eq!(vm.form().submit_state(), SubmitState::Succeeded);

// A later load cannot resolve the directory: the error lands on that field
// and the submit state is left alone.
vm.reduce(SettingsIntent::LoadFailed(ServiceError::validation(
    "profiles_directory",
    "Directory not found.",
)));
assert_eq!(vm.form().submit_state(), SubmitState::Succeeded);
assert_eq!(
    vm.form().error(SettingsField::ProfilesDirectory),
    Some("Directory not found.")
);
assert_eq!(LogFilter::parse(" debug "), Some(LogFilter::Debug));
assert_eq!(LogFilter::parse("crosshook=debug"), None);
```

## Launch and Hero Detail

Ported once from Classic TypeScript so every native screen shares one tested
copy. Classic keeps its TypeScript; the parity fixtures freeze the behaviour
both must match.

| Module                    | Classic source                                                                                                |
| ------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `launch::state`           | `useLaunchState.ts`                                                                                           |
| `launch::dep_gate`        | `useLaunchDepGate.ts`, `LaunchDepGateModal.tsx`                                                               |
| `launch::pipeline`        | `derivePipelineNodes.ts`                                                                                      |
| `launch::pipeline_detail` | `derivePipelineDetail.ts`, `launchPreviewPresentation.ts`                                                     |
| `launch::validation_map`  | `mapValidationToNode.ts`                                                                                      |
| `hero::model`             | `hero-detail-model.ts`, `AppShell.tsx` tab fallback                                                           |
| `hero::detail`            | `GameDetail.tsx`, `HeroDetailHeader.tsx`, `HeroDetailPanels.tsx`                                              |
| `launch::options`         | `useTabVisibility.ts`, `CustomEnvironmentVariablesSection.tsx`, `OfflineStatusBadge.tsx`, `useLaunchState.ts` |

- **Inputs** are plain data (`launch::preview`): the subset of core
  `LaunchPreview` the derivations read, and `PipelineProfile` (tier-1 profile
  fields). With the `app` feature, `From<&core LaunchPreview>`,
  `PipelineProfile::from_profile`, `GateScope::from_profile` and the
  prefix-dependency conversions build them.
- **Pipeline** (`derive_pipeline`): tier 1 (no preview) checks only that the
  profile paths are set; tier 2 uses the preview, where only **fatal** issues
  mark a node as an error (warnings are not shown yet) and the launch node
  summarizes the nodes before it. A non-idle `LaunchPhase` overlays live
  status; an exited session is `Idle`. Labels are `PipelineNodeId::label`.
- **Dependency gate** (`DepGate`, a `ViewModel`): `RequestLaunch` checks the
  prefix repair status, then the required packages, and returns
  `GateEffect::Launch` when the launch may start. Otherwise it shows a busy
  prefix (retry), a required repair, or missing packages (install, skip or
  cancel; `auto_install` installs without asking). Every service effect
  carries an `OpId`; a new request, `Cancel` or a different profile or prefix
  (`ScopeChanged`) makes older ids stale, so late results never launch.
  Classic quirks kept on purpose: a failed dependency or repair-status lookup
  allows the launch unless this session already saw a repair requirement for
  the prefix (remembered per prefix, also across profile changes);
  `CheckFailed` and `UserSkipped` packages do not block; duplicate required
  packages stay duplicated.
- **Hero Detail** (`hero::model`): Classic shows all six tabs for every
  launch method, with or without a trainer; an unknown requested id opens
  `Overview`. `display_path` shows `Not set` for blank paths and
  `resolve_hero_image` picks custom background, SteamGridDB background,
  SteamGridDB hero, then Steam header image (a loading source shows a
  skeleton). DOM test ids are not ported.
- **Hero Detail screen** (`hero::detail`, `HeroDetailViewModel`): which game
  is open, its active profile, the tab, and the profile / health / store
  metadata loads (each `HeroEffect::Load*` carries a generation; opening,
  switching profile, reloading or closing makes older replies stale). Store
  metadata belongs to the game (the card's App ID, looked up at open in
  parallel), so a profile switch keeps it; a reload of the same profile keeps
  the shown values until the new ones arrive. The tab
  is remembered per game for the session: `TabRequest::Remembered` (Enter,
  click) reopens it, an explicit `TabRequest::Tab` (the card's Launch and Edit
  buttons) wins. `HeroEffect::Launch` (consumed by M2-07) and
  `HeroEffect::OpenInClassic` (the host flushes autosave, then hands off) are
  effects. The summary is read-only; it never writes into the profile
  editor's draft. With the `app` feature, `HeroProfile::from_profile`
  (Prefix/Proton fall back to the Steam paths when blank, where Classic only
  fell back on a missing section) and `From` for health and Steam metadata
  build the inputs. `LibraryViewModel::same_game_profiles` lists the Profiles
  tab's cards; an unnamed game is its own group (Classic grouped every
  unnamed profile together).
- **Bridge contract**: subscribe before starting the install, then give the gate
  the started job ID before delivering the completion. The install can finish
  before the start request returns. Keep one gate per launch panel across
  profile changes (`ScopeChanged`) and drop its pending tasks with it.

### Deviations from Classic and from the YAN-842 wording

- `GateIntent` / `ViewModel::reduce` instead of `GateEvent` / `apply`: the
  crate's `ViewModel` contract fixes the names.
- `RequestLaunch` is ignored while an install or a repair runs (Classic
  started a new check and dropped the running one's result). `Retry` keeps
  the busy modal up until its answer arrives and ignores a second press.
- A busy status after a repair or install shows the busy modal; Classic's
  repair path showed it too, through the modal's `in_progress` check.
- The gate reads `required_packages` and `auto_install` when a result
  arrives, so a same-profile settings change applies to a check in flight
  (Classic captured them when the check started).
- `HeroTab::from_id` accepts only the six ids; Classic's `in` check also
  matched object prototype keys such as `constructor`.
- `str::trim` strips U+0085 and keeps U+FEFF, the reverse of JS `trim`; this
  only matters for paths made of those characters.
- After a successful install the gate re-checks the profile's current
  packages before launching (Classic launched straight away), and never
  auto-installs a second time: packages still missing show the modal. A
  changed package list re-checks an open missing-packages prompt.
- `OpId`s carry a process-unique gate id (a static counter; the only shared
  state in the crate), so a reply meant for an earlier gate never matches a
  new one.

### Launch state machine

`LaunchState` (a `ViewModel`, `launch::state`) tracks one launch panel:
`Idle | Ready → Validating → Blocked{issues} | Starting → Running{game,
trainer} → Exited{code, signal, diagnostic}`. `phase()` projects it onto the
`LaunchPhase` the pipeline overlays; `status_text`/`hint_text` are Classic's
strings word for word.

- **Inputs only**: results of its own effects (`CheckOfflineReadiness`,
  `Validate`, `Start`, `RequestSessionSnapshot`), events of its own sessions'
  streams (`SessionUpdate`: diagnostic, exited) and registry events
  (`SessionEvent`, with the `RunningProfiles` seq/snapshot contract). There
  is no timer and no `check_game_running` / `list_running_profiles` poll.
- **Generations**: every launch and every reset bumps the generation; a
  result for an older generation, or for a step no longer pending, is
  ignored, so a late result never resurrects a reset launch.
- **Game exit** comes from whichever arrives first, the registry exit or the
  stream `Exited`; the other only fills in the exit code or diagnostic. An
  own session that exits before its `Started` result is applied ends the
  launch when the result arrives.
- **Trainer sub-state** lives under `Running` and is linked to the game: the
  game's exit ends both (the registry cancels linked children). A trainer
  launched without a game tracks the profile's game session; if none was
  seen, its exit returns to `Ready`.

Deviations from Classic: `LaunchGame` is ignored while the profile's game
already runs (Classic relied on the disabled button); trainer exits are
tracked (Classic stayed in `SessionActive`), so the trainer can be launched
again; diagnostics match by own session id instead of the helper log path;
`ResetSession` resets locally at once and fires the registry teardown
without waiting for it.

### Console and warnings

`ConsoleModel` (`launch::console`) decides which launch sessions the console
shows: one per tab (Game, Trainer), chosen from the session's kind when it
attaches, so output is separated by session id. Attaching a newer session of
the same kind evicts the older ring (`ConsoleEffect::Evict`); a stream that
ends without an exit is `Lost` (the UI shows an inline row). Only the user's
collapse toggle is persisted (`ConsoleEffect::PersistCollapsed`); a launch
leaves the drawer as the user left it (Classic parity).

`LaunchWarnings` (`launch::warnings`) holds the advisories of the latest
started launch until the user confirms them; a list of an older launch
generation never replaces a newer one, and a profile switch or reset clears
it.

### Command preview and diagnostic report

`launch::command_preview` holds the highlighted command's data (`CommandToken`,
`TokenTone`). The tokens come from core's `highlight_launch_preview`, the one
Rust port of Classic's `commandTokens`; the UI bridge maps them, so there is
no second port here.

`launch::diagnostic::DiagnosticReport` is the post-exit report the modal
shows: matches sorted fatal first, three until expanded (`shown_matches`), and
`copy_text`, the report as pretty JSON for Copy Report. Both are runtime-only.

### Launch options sub-tabs

`launch::options` holds the per-tab state of Hero Detail's Launch options
tab (`launch_subtabs.json` freezes it):

- **Strip** (`LaunchSubTabState`, `visible_launch_tabs`): which sub-tabs a
  method shows, the selected one, and the one-shot offline auto-switch.
- **Environment** (`EnvironmentDraft`, a `ViewModel`): the custom env table.
  Row errors keep Classic's texts and precedence (duplicate key, then `=`,
  NUL, reserved key on the key field, then NUL in the value, then a value
  without a name); `pending_record()` is `Some` only while every row is
  valid, and `reduce` emits `UpdateRecord` after each valid edit (Classic
  `applyRows`). `reseed` keeps the rows while the draft already stands for
  the incoming record and otherwise allocates fresh ids. The reserved-key
  mirror is checked against core's `protondb::is_reserved_env_key` under the
  `app` feature. Autosave is not here: `ProfileAutosave` owns
  `AutosaveSection::Environment`.
- **Offline** (`OfflineTabState`, a `ViewModel`): the readiness check, the
  stored trainer-hash update and the launch-path warnings; `badge()` is
  Classic `badgeStyle` (`OfflineBadge::derive`, 80 / 50 thresholds) and
  `concern()` feeds the strip's auto-switch. Each effect carries the
  `generation` to echo; a profile change bumps it, so stale results are
  dropped. A re-check of the same profile keeps its report on screen, and a
  `Clear` does not cancel a check in flight (Classic).

## Nag registry

`nags` (YAN-904, M3-12) is the one place that decides which readiness nags and
platform banners are active on each surface; screens ask it and never check
the snapshot themselves. Classic oracle: `useOnboarding.ts` and
`components/wizard/WizardReviewSummary.tsx` (umu install guidance, Steam Deck
caveats), `components/pages/HostToolsPage.tsx` (per-tool reminders) and
`useLaunchPrefixDependencyGate.ts` (the gamescope session check).

- **Inputs** (`NagInputs`): the readiness probe (`Readiness`: umu guidance,
  Deck caveats, the missing tools, Steam client and umu-run presence; built by
  `Readiness::from_snapshot` from the wizard's `onboarding::ReadinessSnapshot`,
  so one set of plain types and one conversion from core serve both surfaces,
  with a `GuidanceText` that fits commands and prose to the banner; YAN-2814), the
  platform facts (`PlatformFacts`: Flatpak, Steam Deck, gamescope session,
  `unshare --net`, background protection) and the persisted dismissal keys.
  The service has already removed guidance dismissed in settings or SQLite,
  exactly as it does for Classic; the registry layers the session-only
  dismissals on top and, for tools, the persisted keys too: the service strips
  a dismissed tool's guidance but keeps its row, and a required tool shows
  without guidance, so a 90-day dismissal must survive a restart.
- **Surfaces** (`nags_for`): the Library shows the umu and Steam Deck nags;
  Host tools (YAN-791) every nag; the launch area the umu nag only for a
  `proton_run` profile (umu-run is the preferred Proton launcher), the Deck
  nag and the missing tools that are required or come with install guidance;
  Settings none. Order: umu, Deck, tools.
- **Optimistic dismissals**: `Dismiss` hides the nag in the same reduce and
  returns `Effect::Dismiss`; `Dismissed(id, Ok)` keeps it hidden for the
  session, `Dismissed(id, Err)` brings it back and records the error for the
  view to toast. `NagId::GamescopeSession` is session-only: it hides without
  an effect and is never sent to the service.
- **Refresh**: `Reload` probes (`Effect::Load`, stale ids dropped);
  `RefreshPlatform` re-reads only the gamescope flag and the background
  protection (`PlatformLive`, no host command), before a launch and on
  background-portal events. A failed probe keeps the previous inputs and
  records `load_error`.
- **Reset**: `ResetDismissals` runs only when `can_reset()` (a persisted key,
  or a nag dismissed this session, and no write in flight); success clears the
  session's hidden set and probes again. A persisted `Dismiss` asked for while
  the reset runs hides at once but is queued: its `Effect::Dismiss` starts only
  after the reset answers (success or failure), so the reset never clears it
  and a failed write still comes back with its error (YAN-2827).
- **Retry after a reset**: the service removed the umu and Steam Deck guidance
  for the old dismissals, so the inputs shown after a reset lack them until a
  probe succeeds. `needs_retry()` is `true` while a reset succeeded, every
  probe since failed and none is running; the view offers `Reload` again.
- **Dismissed state for other surfaces**: `is_dismissed(&NagId)` is `true` while
  a nag is hidden this session (a write in flight or queued included) or has a
  persisted key. The wizard's Review stage draws its own umu and Steam Deck
  guidance and hides it with this, so it follows the same dismissals
  (YAN-2814).

```rust
use crosshook_view_model::nags::{Effect, Intent, NagId, NagInputs, NagRegistry, Surface};
use crosshook_view_model::ViewModel;

let mut registry = NagRegistry::default();
let [Effect::Load(id)] = registry.reduce(Intent::Reload)[..] else {
    panic!("a probe request");
};
assert!(registry.nags_for(Surface::Library, None).is_empty());
registry.reduce(Intent::Loaded(id, Ok(NagInputs::default())));
assert!(!registry.can_reset(), "nothing was dismissed");
// A session-only dismissal never reaches the service.
assert!(registry.reduce(Intent::Dismiss(NagId::GamescopeSession)).is_empty());
```

## Profile autosave

`profile::autosave::ProfileAutosave` ports Classic's per-section debounce,
flush, single-flight serialization, self-write suppression, and status chip
merging into one pure state machine:

| Classic source                                                      | Section / behaviour                                               |
| ------------------------------------------------------------------- | ----------------------------------------------------------------- |
| `useHeroProfilesAutosave.ts`, `useProfileCrud.ts`                   | `ProfileDraft` (350 ms, `FullProfile`, single-flight + revision)  |
| `useHeroLaunchHooksAutosave.ts`, `useHeroTrainerAutosave.ts`        | `LaunchHooks` and `Trainer` (350 ms, `FullProfile`)               |
| `useLaunchEnvironmentAutosave.ts`                                   | `Environment` (400 ms blur debounce, `FullProfile`)               |
| `useProfileLaunchAutosave.ts`, `useProfileLaunchAutosaveEffects.ts` | Five dedicated `SectionSaveKind` writers (`350 ms`, method-gated) |
| `useAutoSaveChip.ts`                                                | `combine_statuses` priority order + 3,000 ms `"Saved"` hold       |

- **Grouping**: dedicated launch sections (`LaunchOptimizations`,
  `Gamescope`, `TrainerGamescope`, `MangoHud`, `CommandArguments`) persist via
  `SaveTarget::Section(...)` so `ProfileWriter` keeps the cached health
  snapshot valid. Any due or flushed `FullProfile` edit (`ProfileDraft`,
  `LaunchHooks`, `Trainer`, `Environment`) persists as one atomic
  `SaveTarget::FullProfile` write covering all dirty eligible sections.
- **Bridge contract**: normalize drafts through `crosshook_core::profile::normalize_profile`
  before computing revision hashes, pass an injected monotonic clock
  (`AutosaveInstant`), drive at most one timer per editor matching
  `scheduled_tick()`, echo `SaveRequest.id` in `SaveSucceeded` / `SaveFailed`,
  and forward `ProfilesChanged` / `Resync` via `external_changes_from_app_event`
  (`app` feature; revision hashes and `WriteOrigin` → `SaveId` correlation
  attach only to single-profile changes). Native editor and Hero trainer
  autosave pass `SaveRequest.id` through `ProfileWriter::save_with_origin`;
  dedicated section bridges must likewise use the matching
  `save_*_with_origin` writer method.
  `FullProfile` edits update `latest_draft_revision` and `base_revision`, and
  pending self-write ids suppress `Saved` / `PresetApplied` echoes by
  `ExternalChange.origin_save_id` in either event/reply order, even if saving
  normalized the committed revision. Untagged or differently tagged writes
  during dirty or in-flight work remain external even at the same hash. Once
  local work has settled, a notification matching the current `base_revision`
  remains an identical-content no-op rather than pending-write correlation. Dedicated `Section` writes instead store section
  fingerprints in `section_saved_revs` without clobbering `base_revision`, and
  clear `disk_base_matches` so neither external reverts nor local full-profile
  edits back to the old `base_revision` are suppressed as no-ops; `FullProfile`
  writes cover all sections while in flight and clear stale `section_saved_revs`
  entries upon completion (as do external reloads and conflicts).
  `Conflict` retains any active `in_flight` save and defers `ResolveConflict`
  (`KeepMine` / `ReloadTheirs`) until that write settles; after an external
  rename, `KeepMine` writes to the conflict's target profile name and updates
  `scope.selected_profile` (and `draft_name` if not mid-rename). Same-profile
  `Loaded` arrivals while local edits or an active save exist keep `in_flight`
  single-flight tracking intact and surface `Conflict`, and automatic or flushed
  saves attempted while a reload is pending likewise surface `Conflict`
  (preserving renamed profile targets) instead of writing before the reload
  settles; bridge handlers must echo `AutosaveEffect::Reload::id` in
  `AutosaveEvent::Loaded::reload_id` (`None` for explicit loads) so out-of-order
  or superseded reload replies are rejected.
- **Idle gate**: `Idle`, `Conflict`, and non-retryable or exhausted `Error`
  states never emit `AutosaveEffect::ScheduleTick`.

```rust
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::{
    AutosaveEffect, AutosaveEvent, AutosaveInstant, AutosaveScope, AutosaveSection,
    AutosaveState, ProfileAutosave, RevisionHash,
};

let mut vm = ProfileAutosave::new(
    AutosaveScope::saved("Elden Ring", LaunchMethod::ProtonRun),
    Some(RevisionHash::new("rev-0")),
);
let t0 = AutosaveInstant::from_millis(0);
let effects = vm.apply(
    AutosaveEvent::Edit {
        section: AutosaveSection::ProfileDraft,
        revision: RevisionHash::new("rev-1"),
    },
    t0,
);
assert!(effects.contains(&AutosaveEffect::ScheduleTick(AutosaveInstant::from_millis(350))));

let save_effects = vm.apply(AutosaveEvent::Tick, AutosaveInstant::from_millis(350));
let AutosaveEffect::Save(req) = &save_effects[0] else {
    unreachable!("expected Save");
};
let _ = vm.apply(
    AutosaveEvent::SaveSucceeded {
        id: req.id,
        committed_rev: RevisionHash::new("rev-1"),
    },
    AutosaveInstant::from_millis(360),
);
let _ = vm.apply(AutosaveEvent::Tick, AutosaveInstant::from_millis(3_360));
assert_eq!(vm.state(), &AutosaveState::Idle);
assert_eq!(vm.scheduled_tick(), None);
```

### Deviations from Classic and from the YAN-850 wording

- **`AutosaveInstant` instead of `std::time::Instant`**: `clippy.toml` bans
  `Instant::now` and `Instant::elapsed` across `--all-targets`, so tests could
  not construct `std::time::Instant` values cleanly. `AutosaveInstant` wraps
  monotonic milliseconds with saturating `Duration` arithmetic.
- **`AutosaveIntent` + `ViewModel::reduce` alongside `apply`**: `ProfileAutosave`
  exposes `apply(&mut self, AutosaveEvent, AutosaveInstant) -> Vec<AutosaveEffect>`
  as requested and also implements `ViewModel<Intent = AutosaveIntent>`.
- **`max_wait` and `retry_backoff` defaults**: Classic does not cap continuous
  typing or auto-retry failed writes on a backoff timer. `AutosavePolicy::default`
  enables a 2,000 ms `max_wait` cap and `[1s, 2s, 4s, 8s]` backoff for
  retryable errors (`Io`, `Unavailable`, `Internal`); `AutosavePolicy::classic_parity`
  disables both for parity fixture replay.
- **Independent section deadlines**: Classic's `useProfileLaunchAutosaveEffects`
  shared `[profile]` across all five `useEffect`s, so editing MangoHud reset
  Gamescope's timer. `ProfileAutosave` tracks each section's deadline
  independently while preserving identical save-target grouping.
- **Process-unique `SaveId` mount**: `SaveId` adds an atomic `mount` counter
  alongside `OpId` so replies from an earlier instance never match a new one.

### Parity fixtures

`src/crosshook-native/src/utils/__tests__/exportParityFixtures.test.ts` and
`exportAutosaveParityFixtures.test.ts` run the real TypeScript functions and
Classic hooks on fixed inputs (every Vitest case of these modules plus a state
matrix: idle, validating, blocked, launching, waiting for the trainer, running,
exited, trainer attached, each method, and autosave debounce/grouping/chip
scenarios) and write
`tests/fixtures/ts_parity/{pipeline,pipeline_detail,validation_map,hero,autosave}.json`.
`exportLaunchSubTabsParityFixtures.test.ts` does the same for the launch
options sub-tabs (tab visibility per method, the full offline badge grid, the
environment row validation and the Classic constants) and writes
`launch_subtabs.json`.
The Rust tests (`src/launch/parity_tests.rs`, `src/launch/options/parity_tests.rs`,
`src/hero/model/tests.rs`,
`src/profile/autosave/parity_tests.rs`) load them with `include_str!` and
assert equal output, so CI needs no Node.

- `./scripts/export-ts-parity-fixtures.sh` rewrites the files; then
  `git diff --exit-code` on that directory proves the export is reproducible.
- Plain `npm test` runs the same file in compare mode and fails when the
  TypeScript output no longer matches the committed JSON.
- The dependency gate's Vitest cases are async React-hook scenarios, not
  input/output pairs, so each one is a named intent/effect script in
  `src/launch/dep_gate/tests.rs` (`vitest_*`) instead of a `dep_gate.json`
  fixture. Unmount cases become "a remounted gate ignores results it did not
  request"; subscription races become stale `OpId`s.
- The hero image fixture types carry the TypeScript camelCase names through
  `cfg_attr(test, serde(rename = ..))`, which compiles away outside tests.
- `serde`/`serde_json` are **dev-dependencies** only; the fixture types derive
  `Deserialize` under `cfg(test)`.

## Adding a view-model for a ported screen

1. Read the React oracle (component, hooks, stores) and list its user actions,
   service calls and derived state. Port only what the UI exposes; no dead
   keys.
2. Add `src/<screen>.rs` with tests in `src/<screen>/tests.rs`, and
   `pub mod <screen>;` in `lib.rs`. Document every public item
   (`missing_docs` is denied).
3. Define the input types the screen needs in the crate (as `ProfileCard` and
   `RunningSession` do) instead of using `crosshook-core`/`crosshook-app`
   types, so the default build stays tokio-free.
4. Define `<Screen>Intent` (user actions, plus one variant per service result
   carrying `Result<_, ServiceError>`) and `<Screen>Effect` (service calls as
   data, deriving `Debug, Clone, PartialEq, Eq`). Pass time, ids and any other
   outside input inside intents.
5. Keep state fields private and expose selectors. Cache derived lists inside
   `reduce` when they change, not in the selectors.
6. For editable data, implement `FormModel` with a `Field` enum whose
   `field_id` values match the backend's `AppErrorKind::Validation` ids, and
   drive it with `Form` (`begin_submit` → save effect → `finish_submit`).
7. `impl ViewModel`. Match intents and error kinds exhaustively.
8. Put conversions from `crosshook-app`/`crosshook-core` types in
   `src/<screen>/app.rs` behind `#[cfg(feature = "app")]`. Use exhaustive
   matches (drift guards); for `#[non_exhaustive]` enums, write a function
   that returns `Option`.
9. Test with `testing::Script` and `testing::fixtures`; add proptest
   properties for selector invariants. Run the commands under _Testing_ and
   `./scripts/check-app-deps.sh`.

## Testing

- **`testing::Script`** runs intents one step at a time and asserts each
  step's effects exactly and in order (the panic names the 1-based step):

  ```rust,ignore
  Script::new(LibraryViewModel::default())
      .step(LibraryIntent::Refresh, [LibraryEffect::LoadProfiles])
      .step(LibraryIntent::ProfilesLoaded(Ok(cards)), [])
      .assert_state(|vm| assert_eq!(vm.visible().count(), 2))
      .into_inner();
  ```

- **`testing::fixtures`**: `card("alpha").game_name("Alpha").steam_app_id("123").favorite().build()`,
  `started(id, profile, kind, seq)`, `exited(id, seq)`,
  `running(id, profile, kind)` and `synced(sessions, seq)` (a
  `RunningProfiles` whose first request is answered).
- The `testing` module is compiled for this crate's tests and, with the
  **`testing` feature**, for other crates' tests (for example future
  `crosshook-ui` screen tests). It adds no dependencies.
- **proptest** (dev-dependency, `default-features = false, features = ["std"]`
  to keep the dev tree tokio-free) covers the library in
  `src/library/proptests.rs`: search and filter are sound and complete,
  `Recent` keeps source order and `Name` is a sorted permutation, longer
  queries never show more cards, `Name` order ignores input order, stale events
  never change the running set, and the Currently Playing count matches a
  reference model. Strategies stay in `#[cfg(test)]` files; regressions are
  kept in `proptest-regressions/`.
- Tests in `src/error/tests.rs`, `src/library/app/tests.rs`,
  `src/launch/app/tests.rs`, `src/profile/autosave/app/tests.rs` and
  `src/onboarding/app_tests.rs` need the `app` feature, so run both feature sets:

```bash
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-view-model
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-view-model --all-features
cargo clippy --manifest-path src/crosshook-native/Cargo.toml -p crosshook-view-model --all-features --all-targets -- -D warnings
./scripts/check-app-deps.sh
```

Workspace clippy and tests build default features only; CI adds the
`--all-features` clippy and test steps so the `app` code is linted and tested.

## Storage boundary

- **Runtime-only:** all view-model state (cards, search keys, query, filter,
  sort, visible indices, pending favorite saves, running sessions, the event
  buffer, the dependency gate and its remembered repairs, the console's
  sessions and tab, the launch warnings, profile autosave
  deadlines/in-flight ids/self-write tokens/conflict state, the editor's
  per-slot art import/fetch state and notices, form values, baselines, touched fields, errors and submit ids, the nag registry's hidden and in-flight dismissals and errors). It is
  rebuilt from service results on each start and never persisted.
- **No persistence here:** the crate reads and writes no file, database or
  setting. Persistent changes (favorites, settings) are effects; the bridge
  runs them through `crosshook-app` services, whose storage is described in
  [`crosshook-app/README.md`](../crosshook-app/README.md#storage-boundary).

## Dependencies

- **Default build: none.** Dev: `proptest`, `serde`, `serde_json` (parity
  fixtures). `cargo tree -p crosshook-view-model`
  contains no tokio and no UI toolkit; `check-app-deps.sh` guards that.
- **`app` feature** (off by default): adds optional `crosshook-app` and
  `crosshook-core` and the conversions (`From<&AppError>`/`From<AppError>` for
  `ServiceError`, `ProfileCard::from_summary`, `From` for `SessionId`,
  `SessionKind` and `RunningSession`, `running_snapshot`, `session_event`, and
  the launch conversions listed in § _Launch and Hero Detail_, and the
  onboarding readiness conversions listed in § _Onboarding wizard_).
  It is off because both crates depend on tokio, which would put tokio back in
  the tree. There is no self dev-dependency with features for the same reason.
  A bridge crate (which already depends on `crosshook-app`) enables it.
- **`testing` feature**: exposes `testing` to other crates; no dependencies.
- **Version:** `version.workspace = true`. The crate inherits the workspace version, and
  `scripts/check-release-versions.sh` (run by `scripts/prepare-release.sh` and
  `release.yml`) resolves the inherited value: all 8 manifests must declare the release
  version. The workspace bump covers this crate.

## Profile editor

`profile::editor::ProfileEditor<B>` holds the native profile editor's state:
a `Form<ProfileDraft>` (draft, baseline, per-field dirty/touched/error), the
selected section, and the async helper state (Proton installs, Steam
auto-populate, the file chooser). `B` is the loaded backend profile
(`GameProfile` in the UI); the editor only carries it from the load to the
save effect.

- **Fields.** `ProfileField` lists every editor field with its backend id
  (`"profile"` for the name, `"runtime.steam_app_id"`, otherwise the TOML
  path), section, label, placeholder, help and picker, copied from the Classic
  sections. `EditorSection::fields(method)` gives the fields shown per launch
  method; the Trainer section is hidden for `native`.
- **Validation.** A blank name or game path blocks the save
  (`Profile name is required.`,
  `Game executable path is required before saving a profile.`). The
  `proton_run` Steam App ID shows `App ID must contain digits only` while
  typing but does not block; the backend's `Validation { field }` error lands
  on the field. A failed save selects the first invalid field's section and
  raises `EditorSignal::Focus` plus an assertive `EditorSignal::Announce`.
- **No call per keystroke.** Edits never return effects. Proton discovery
  reruns on load, on Reload, and when the derived Steam root changes on blur.
  The hints below follow the same rule.
- **Saving.** `EditorEffect::Save` carries the trimmed name, the base and the
  draft. With the `app` feature, `apply_draft(base, draft)` writes only the
  fields that differ from the base's own draft, so values the editor does not
  show (or shows differently, like a blank trainer type) are written back
  unchanged; `ProfileWriter::save` normalizes. After a save the editor reloads
  the profile unless it was edited meanwhile.
- **Media.** The three art slots are `ArtKind` (`Cover`, `Portrait`,
  `Background`), mapped to and from `ProfileField` (`ArtKind::field`,
  `ProfileField::art_kind`); `ArtKind::picker` is Classic's art chooser
  (`Select <Slot> Art`, Images `png/jpg/jpeg/webp`) and leaves every other
  field's picker alone. `ImportArt(field)` opens that chooser
  (`EditorEffect::ImportArt`) and an answer with a path goes into the draft
  through the normal edit path (`SetText`), so the dirty/save flow owns
  persistence; `FetchArt(field)` looks the art app id up cache first
  (`EditorEffect::FetchArt`), is allowed offline and without an API key, and
  **never edits the draft** (fetched art is runtime art for the caches). One
  operation per slot; while it runs the slot's field is locked
  (`is_editable`), so a completion cannot overwrite a newer manual edit, and
  Clear is `SetText` with an empty value. Answers are matched by `RequestId`
  and opening another profile clears every slot. Outcomes are fixed,
  path-free `ArtNotice`s (`art_notice`), spoken through `EditorSignal::Announce`;
  `EditorSignal::ArtChanged` follows an import or fetch with a path.
  Selectors: `art_action`, `art_busy`, `art_notice`, `can_import_art`,
  `can_fetch_art` (valid, nonzero art app id) and `art_api_key_hint`.
  `EditorContext` carries `offline_mode` and `has_steamgriddb_api_key`
  (a presence flag; the key itself never crosses).
- **Hints** (`hints`, YAN-2690). Three advisory lookups with the discipline
  of the other helpers: never per keystroke, memoized by what they read,
  stale answers dropped by `RequestId`, and requested when a profile or the
  context loads, on commit-style edits (method, runner, auto-populate apply,
  a picked prefix) and when the field they read loses focus.
  - _umu coverage_: the app id is Classic `resolveUmuAppId` (trimmed
    `runtime.umu_game_id`, else `steam.app_id`, else `runtime.steam_app_id`;
    `umu_game_id` is loaded draft context, not a field) and the runner the
    per-profile override else the context default. `EditorEffect::CheckUmuCoverage`
    is asked once per `(runner, app id)`; `umu_coverage_note` shows only for
    `proton_run` + `umu` + `CsvCoverage::Missing`, with Classic's exact
    tooltip and hint (`UMU_COVERAGE_TOOLTIP`, `UMU_COVERAGE_HINT`). A failed
    check is `Unknown` and hides.
  - _game metadata_: the app id is Classic `resolveArtAppId` (trimmed
    `steam.app_id`, else `runtime.steam_app_id`), kept only as ASCII digits
    (`normalize_app_id`). `EditorEffect::FetchGameMetadata` is asked once per
    app id; loading again for the same id keeps its details on screen
    (`loading_lookup`). `game_metadata_bar` hides `Idle`/`Unavailable` and
    any state without a name, genres or staleness (so a loading lookup shows
    only retained details, never an empty bar) and always shows `Stale` with
    the `Cached` chip (`METADATA_CACHED_LABEL`).
  - _runtime suggestion_: a saved profile with a nonblank game name, under
    the effective Steam root (`effective_steam_client_install_path`: the
    context default, else derived from the Steam prefix path), is asked with
    `EditorEffect::LoadProtonSuggestion`; the bridge matches the name to a
    community profile and its Proton version to the installs. Editing the
    game name or the root resets suggestion, dismissal and error without a
    call; blur asks again. `runtime_suggestion_banner` shows only a
    `Missing` suggestion that was not dismissed, with the exact Classic
    title, body and actions; `InstallSuggestedProton` emits
    `EditorEffect::InstallProtonVersion` when there is a recommended version,
    the editor context reports a writable trusted install root and no
    install is running. The bridge checks roots through ProtonUp. An empty,
    read-only or failed listing disables the action. An install error stays in the
    banner and is announced while the banner is visible; a success dismisses
    it and forces the Proton install list to reload. The dismissed state
    never changes on an answer (a banner dismissed during the install stays
    hidden and silent if it fails, as in Classic), and an install that
    outlives a reset never dismisses a newer suggestion.
  - `hints_in_flight` is the settled condition for hosts: an unknown coverage
    or absent suggestion looks the same pending or settled.
  - The same text-suggestion widget serves the Profile Name
    (`profile_name_suggestions`: `EditorContext::profile_names`, verbatim) and
    the prefix dependency input (`prefix_dependency_suggestions`:
    `KNOWN_PREFIX_DEPENDENCIES`).
    The names load once with the context; a host that keeps one editor
    across openings sends `RefreshContext` to read them again (nothing is
    asked while the first load is in flight, and a failed refresh keeps the
    context already held).
  - With the `app` feature, core's `SteamMetadataLookupResult` and
    `ProtonUpSuggestion` convert into the view-model types one to one.
- **Parity.** `empty_profile()` normalizes to the same profile as Classic's
  `createEmptyProfile()`, and the Steam App ID rule is property-tested against
  core's `validate_steam_app_id`.

### Backdrop contrast

`profile::backdrop::backdrop_contrast(dominant, scrim, body_text, large_text,
high_contrast)` is the pure WCAG check behind the pre-blurred art backdrop;
`backdrop_contrast_with_text_alpha` also composites each text token's real alpha
before measuring it. The art colour comes from the dominant colour while pending
and from the actual pre-blurred texture's conservative darkest/brightest pixel
once ready. The scrim starts at Classic's opacity (`0.84`, opaque in high-contrast
mode) and the composited colour must reach 4.5:1 for the body text and 3:1 for
the large text. When it does not, the opacity rises in four steps to `1.0` and
then the scrim moves in sixteen steps toward black or white, whichever contrasts
better with the body text, stopping as soon as both pass. Ratios use the WCAG
relative luminance (sRGB linearization, Rec. 709 primaries), and the result
reports the ratios of exactly the colour it asks the caller to paint. No I/O,
GPUI or theme types.

```rust
use crosshook_view_model::profile::backdrop::{backdrop_contrast, Rgb};

let grey = |level: u8| Rgb::new(level, level, level);
// Dark theme scrim under white art already passes: nothing changes.
let kept = backdrop_contrast(Rgb::WHITE, grey(18), grey(238), grey(170), false);
assert_eq!((kept.scrim, kept.alpha), (grey(18), 0.84));
assert!(kept.body_ratio >= 4.5 && kept.large_ratio >= 3.0);
// High contrast starts opaque, so the text sits on the scrim itself.
let high = backdrop_contrast(Rgb::WHITE, grey(18), grey(238), grey(170), true);
assert_eq!((high.alpha, high.composite), (1.0, grey(18)));
```

## Onboarding wizard

`onboarding::OnboardingWizard` is the state machine behind the first-run
wizard (YAN-870). It owns the stage, the readiness result and the save flow;
the draft lives in the profile editor, and the stage bodies reuse its
sections (`OnboardingStage::editor_section`). Pure parts, all ports of the
Classic `components/wizard/*` helpers:

- `OnboardingStage`: order, native skip of the trainer both ways, titles,
  `Step N of M` eyebrow (4 steps for `native`, 5 otherwise), footer labels.
- `required_fields(&ProfileDraft, LaunchMethod)`: the review's required rows
  with Classic ids and labels, `first_missing`, `all_satisfied`.
- `apply_seed(&mut ProfileDraft, &ProfileCreateSeed)`: fills a new draft from
  the game the wizard opened from (app id only if 1 to 12 digits).
- `readiness`: plain snapshot types, severity badges, host tool grouping
  (runtime, performance, overlay, compatibility, prefix tools, then A to Z),
  OK/Missing/Optional badges, the summary sentence and the pre-run hint.
- Stage helpers: `OnboardingStage::available(method)` (false for the trainer
  stage of a native launch), `for_section` and `for_field` (the stage that
  draws an editor section or field), and `RequiredField.field`, the editor
  field a review row stands for.

Intents beyond the footer's: `GoToStage { stage, method }` jumps to any
stage the method has (a required-field row, or the editor asking to focus a
field on another stage) and is ignored while a save or dismiss is in flight
and for an unavailable stage; `Abandon` resets to closed without dismissing
onboarding (the host's modal closed under the wizard) and keeps the request
counter, so answers that arrive afterwards are dropped; `NameEdited` clears
the duplicate-name banner and `DraftEdited` clears a save-error banner (the
host sends it once the draft differs from the one the save failed on).

Effects: `LoadCachedSnapshot` and `CheckReadiness` (both emitted on `Open`:
the review shows the cached snapshot while the probe runs), `SaveDraft`,
`DismissOnboarding` and `Close { created }`. A stale probe answer is dropped
by `RequestId` (a superseded probe is not cancelled), and so is a cache read
of an earlier opening (`LoadCachedSnapshot` and `CachedLoaded` carry the
opening's id); a failed probe keeps the snapshot and adds `STALE_NOTE`. `Save` carries `ready` (all required
fields satisfied) and does nothing otherwise. Skip and a successful save both
dismiss onboarding and close, even if the dismiss fails (Classic left Skip
open without a message); there is no completed stage. Catalog text is
untrusted: the `app` conversions (`From` for `CheckSeverity`,
`ReadinessCheck`, `HostToolRow`, `UmuGuidance`, `DeckCaveats` and
`ReadinessSnapshot`, from a live result or the cached snapshot) keep only a
well-formed `https://` docs URL (non-empty host, no userinfo, no whitespace,
control or non-ASCII character), drop an install command with a control,
line-separator, bidi or format character, keep alternatives as prose, and
replace control characters in check messages and remediations with spaces.
Views still render every catalog text through the widgets sanitizer. Nag
dismissals are M3-12's. All state is
runtime-only; `dismiss_onboarding` writes `onboarding_completed` to
`settings.toml` through the bridge.
