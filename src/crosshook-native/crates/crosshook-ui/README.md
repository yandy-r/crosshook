# crosshook-ui

CrossHook's native UI binary on gpui (`gpui-pre` and GPUI Kit), per
[ADR-0006](../../../../docs/architecture/adr-0006-native-ui-framework.md).

## Layout

Paths are relative to `src/`.

| Module               | Role                                                                                                                              |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `main.rs`            | Calls `crosshook_ui::run`.                                                                                                        |
| `lib.rs`             | Entry point: command line → `bridge::start` → `app::run`; exit statuses.                                                          |
| `app.rs`             | gpui event loop: fonts and theme, main window (1280x800, min 960x600), fallback hook, shutdown after the loop.                    |
| `bridge/`            | The **only** module that calls `crosshook-app` or `crosshook-core`, and the only place blocking I/O runs (tokio).                 |
| `input/`             | Controller input (YAN-839): the bridge reader's pad events as navigation intents on the gpui side. See below.                     |
| `platform/`          | Toolkit glue with no app calls: CLI, renderer decisions, GPUI Kit theme mapping, `log` → `tracing` bridge.                        |
| `shell/`             | The navigation shell (root view): routes, layout, sidebar, header, inspector, console, history. See below.                        |
| `screens/`           | The ported pages and overlays (Library, Hero Detail, Profiles, Launch, Install, Settings, Onboarding, …); each owns a view-model. |
| `widgets/`           | Banner widgets shared by surfaces (YAN-904): readiness nags and the platform status strip. See below.                             |
| `media/`             | Cover art (M1-21): decoded textures in a size-bounded LRU, dominant colours and the loading placeholder. No I/O.                  |
| `theme/`             | Native backdrop substitutions and cached art processing.                                                                          |
| `format.rs`          | Display formatting: relative times, byte sizes and locale-aware dates.                                                            |
| `crash.rs`, `crash/` | The panic hook and crash report; the report is written through the bridge's sink. See below.                                      |
| `crash_notice.rs`    | The restart notice for a crash from an earlier run.                                                                               |
| `bench/`             | Benchmark-only Library, console and health probes on the native renderer.                                                         |
| `testing/`           | Fixtures and input helpers for tests (`test-support` feature).                                                                    |
| `a11y_support.rs`    | Reads the recorded accessibility tree in tests (unit tests and `test-support`).                                                   |
| `../vendor/`         | `gpui_tokio` from zed@f126950 (Apache-2.0, see `vendor/gpui_tokio/NOTICE.md`).                                                    |

The `core_calls_stay_in_bridge` test fails if `crosshook_app` or
`crosshook_core` appears outside `src/bridge/`. Once gpui runs, app work goes
to tokio: `shutdown_app` (window close and the fallback relaunch) starts with
`runtime::assert_off_ui_thread()`, which panics on gpui's foreground thread.
By design, `bridge::start` and `Started::finish` run on the main thread before
and after the event loop, and `mark_event_loop_begin` records an in-memory
trace mark (a no-op unless the test-only `bootstrap-trace` feature is on).
New core calls go through tokio and start with the same assertion.

## Async bridge (M1-20)

Views never name an app or core type; they use the bridge's UI-owned API.
All of it is runtime-only state (nothing is persisted).

| Piece                                       | What it does                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `call(cx, work, apply)`                     | Awaits `work` on the foreground thread and applies the result to the view. The work itself runs on tokio: `Session::run` wraps `App::spawn`.                                                                                                                                                                                       |
| `Keyed<K, Task<()>>`                        | gpui's `Subscription::run_with`: `sync`/`ensure` keep one task per stable id, so re-syncing on every update never starts a duplicate stream; dropping an id cancels its task.                                                                                                                                                      |
| `job_subscription`                          | Run a `JobStream` or `SessionStream` into the view. Handle-first (M1-04): the stream is subscribed when the job or launch starts; `Session::job_stream(id)` re-attaches.                                                                                                                                                           |
| `app_events`                                | The one bus subscription per view, mapped to `UiEvent`. `UiEvent::Resync` (bus lag) means refetch everything shown.                                                                                                                                                                                                                |
| `Session::startup_snapshot`                 | Reads the live startup report off-thread. Read on mount, re-read when `UiEvent::refreshes_startup_report()`; no sleep-delayed startup events. The onboarding first run is its first consumer (read once, never re-read).                                                                                                           |
| `dispatch` + `EffectRunner`                 | Reduce one view-model intent (timed), notify, run each effect off-thread, feed the answer back as an intent.                                                                                                                                                                                                                       |
| `LibraryEffects` / `AppLibrary`             | Library effects over a `LibraryPort`. The favorite toggle is optimistic: the card flips in the same update and reverts when the save fails.                                                                                                                                                                                        |
| `CollectionsPort` / `AppCollections`        | Collection membership for the Library card menu's Add to collection (YAN-2722): read on every open (no cached copy, so no change event), add / remove, create.                                                                                                                                                                     |
| `ProtonManagerEffects` / `AppProtonManager` | Proton Manager effects over a `ProtonManagerPort` (YAN-826): providers, roots, catalog, installs. An install sends the port's own catalog entry for the row; its progress feed is parked in `ProgressFeeds` and run with `progress_subscription` (coalesced, no polling). Cancel is owner-scoped (`NotFound` = nothing to cancel). |
| `OnboardingEffects` / `AppOnboarding`       | Onboarding wizard effects over an `OnboardingPort` (YAN-870): the cached host snapshot, the `host-readiness` probe, `dismiss_onboarding`. `onboarding_host` builds the shell's `OnboardingHost` (editor runner, clipboard, allow-listed links, Deck flag, the first-run read).                                                     |
| `stall::time_update`                        | Debug builds warn when an update takes over 4 ms; this crate's tests fail over 16 ms.                                                                                                                                                                                                                                              |

Receiving from a channel (job, session and bus streams) is wake-on-event and
may run on the foreground thread; anything that can block goes through
`Session::run`. No bridge subscription uses a tick or interval.

Idle check on E1 (YAN-2679, 2026-12-02, release build, 500 profiles, NVIDIA Vulkan): over 60 s
idle, `perf stat` counted 6,581–6,703 context switches and 105–129 ms of `cpu-clock` with the bus
subscriptions, against 6,578–6,695 and 129–133 ms in a control build without them; `pidstat`
showed 0.20–0.25 % CPU either way. The bridge adds nothing measurable. About 100 of those
switches per second come from one NVIDIA driver thread (`libnvidia-eglcore`, a 10 ms
`pthread_cond_timedwait`) that does not exist on RADV. Numbers, commands and raw output:
[`docs/internal/bench/native/E1-hyprland/bridge-idle/`](../../../../docs/internal/bench/native/E1-hyprland/bridge-idle/README.md).

Enforcement: `scripts/check-ui-layering.sh` (with `--selftest`) rejects
`crosshook_core::`, `crosshook_app::`, `std::fs`, `std::process` (except
`ExitCode`), `rusqlite` and `reqwest` outside `src/bridge/`, including
multi-line and nested `use std::{...}` groups; `clippy.toml` bans `block_on`,
`std::thread::sleep`, blocking `std::fs` and `Path` stat calls, running or
waiting on processes, and blocking joins or channel receives in the whole
crate (Phase A, the post-loop shutdown and tests carry reasoned `allow`s).

## Navigation shell

`shell/` (M1-19) is the main window's root view. It never calls the app:
`ShellHost` gives it the startup layout, a persistence callback and the page
hosts, which `app.rs` fills from the bridge.

- **Routes.** `Route` has the nine routes; `Route::info()` is the
  registration table (sidebar label, section and icon, banner eyebrow, title,
  summary and art, the focus zones the route draws and its gamepad contract).
  `ShellHost` requires every page's host, so every route draws its page; only
  Hero Detail, the launch flows, onboarding and sidebar collections are
  optional hosts.
- **Banners.** Each page opens with its route's banner (`panels::banner`): only
  the title is in the accessibility tree, as the page's level-1 heading
  (`page.heading`); the eyebrow, summary and `Icon::Art*` illustration are
  decorative.
- **Skip link and prompt legend (YAN-813, `view/assist.rs`).** "Skip to main
  content" is the first Tab stop: an empty sidebar-zone focusable drawn as the
  root's first child (registration follows the element tree), shown as a pill
  painted above the regions only while focused, and never a zone's remembered
  item: it is Tab-only (`Focusable::tab_only`), so arrows, the D-pad,
  Home/End, F6 and the bumpers never land on it. Activating it runs
  `Shell::skip_to_content`. In controller mode a legend strip comes off the
  bottom of the page body and is drawn above the overlays: A/B only while a
  dialog or overlay is open, Y only when the focused control has a context menu
  (gpui's `is_action_available(OpenContextMenu)`), plus LB/RB and LT/RT
  (`crosshook_view_model::navigation::prompts`, `crosshook_widgets::prompts`).
- **Layout.** `LayoutKey` is the width bucket (deck < 1100, narrow, desk ≥ 1440,
  uw ≥ 2200) plus three thresholds: height ≤ 820 (narrow uses the rail
  sidebar), height ≤ 720 (the console is a status bar) and width ≥ 3300 (the
  Library's context rail). `ShellLayout` (sidebar variant 56/68/264 px, console
  mode, inspector, context rail) is rebuilt only when the key, the route's
  inspector or the collapse preference changes; a resize inside a bucket only
  recomputes rectangles (`ShellLayout::regions`), and regions are placed
  absolutely from them. A collapsed sidebar is the rail at every width.
- **Persisted layout.** `[ui].sidebar_collapsed`, `inspector_width` and
  `console_drawer_height` are read in Phase A with the other `[ui]` keys and
  written by `bridge::PrefsWriter` (see _Settings writer_ below). Drags
  persist on release; keyboard resizing (the handles
  are sliders: Left/Right in steps of 16 px) persists each step. A failed write
  is logged and the layout still applies until exit. The inspector and drawer
  shrink to keep the content at least 480 px wide and the drawer at most 60%
  of the column.
- **Window size.** `[ui].window_width`/`window_height` are read in Phase A
  (`Session::saved_window_size`). The main window opens centred at that size,
  fitted to the primary display and never below `MIN_WINDOW`, or at
  `DEFAULT_WINDOW` when nothing was saved (`window_size::opening_size`).
  `window_size::remember` observes the window's bounds and queues each new
  plain windowed size on `PrefsWriter::save_window_size` (maximised and
  fullscreen sizes are not saved); the writer writes it 300 ms after the last
  resize step, and its quit flush writes it at once.
- **Saved panes.** Every other resizable split persists under
  `[ui.panes.<pane_id>] = { size, collapsed }`. Phase A reads the table;
  `Session::pane_prefs(id)` returns a pane's newest size this session
  (`bridge::PaneState`, a UI-owned mirror of the core type) and
  `Session::prefs_writer().save_pane(id, state)` queues a committed change.
  A write changes only `size` and `collapsed` of an existing entry (other
  keys stay) and adds no new pane once 64 are saved (warned; the size applies
  until exit). A failed write is logged and the in-memory size applies until
  exit.
- **Settings writer.** One `bridge::PrefsWriter` task (`Session::prefs_writer`)
  saves every UI setting that persists after the UI thread moves on: the
  shell layout, the window size, palette recency, panes, the last-used
  profile and the Settings page's section patches. Saves merge into one
  pending batch (the newest value of each field wins; panes merge per id).
  The task waits until no save has arrived for 300 ms (each save restarts the
  wait), then writes the whole batch in one settings update (the last-used
  profile follows through its own checked update). Dropping the last writer
  also writes what is pending at once.
- **Quit flush.** `Started::finish` writes what `PrefsWriter` still holds
  (any save still inside its 300 ms window) and waits for it at most 1 s
  (`bridge::ui_flush::UI_FLUSH_TIMEOUT`), concurrently with the bounded job
  shutdown. It runs however the event loop ends: a window close, Quit, or
  `SIGINT`/`SIGTERM`/`SIGHUP` (`bridge::signals` turns them into a normal
  quit from a tokio task; nothing runs in signal context). A failed write is
  logged; a write still running at the limit is abandoned with a warning.
- **Signal flush.** A termination signal skips the window close guard, so
  before it quits the loop `bridge::signals` runs the flushes registered with
  `bridge::flush_on_termination` and waits for them. Each window's close
  guard registers one (`shell/view/close_guard/exit_flush.rs`): it settles
  the Hero's launch options, Trainer tab and profile editor (pending
  autosaves run at once) within the guard's 5 s `WRITE_WAIT` and logs edits
  that could not land (conflict, failed write, invalid rows, timeout). A
  window close during a configuration history write waits for the write and
  then runs the close again.
- **History.** `NavHistory` keeps up to 50 entries back and 50 forward,
  runtime-only. Alt+Left/Alt+Right, mouse buttons 4/5 and the header buttons
  move through it. The gamepad's B is the overlay layer's `DismissOverlayBack` (sent by the
  controller bridge, M1-23): the overlay host closes the top overlay and stops
  it; with none open it reaches the shell, which returns focus to the content
  from the sidebar or inspector and goes back from the content.
- **Focus.** Sidebar entries, the header buttons and the page are focus zones
  (`crosshook_widgets::focus`); F6 cycles them and `SkipToContent` focuses the
  page's main control.
- **Overlays.** The shell owns the window's `crosshook_widgets::overlay::Overlays`
  (`Shell::overlays`), attaches it to the focus layer and draws it last.
- **Route switch timing.** Each switch logs `route switched` with the time
  until the frame after it was presented.

`cargo test -p crosshook-ui shell` runs the simulator tests; the layout snapshot
at 1280x800, 1440x900, 2560x1440 and 3440x1440 is
`tests/snapshots/shell_layout.txt` (regenerate with `UPDATE_SHELL_SNAPSHOTS=1`
and review the diff).

## Launch flows and console (M2-07)

Hero Detail's Launch button and its Launch options tab drive
`screens::launch::flow::LaunchFlow`, which the shell owns with the console.

- **One launch path.** The flow runs the launch panel's effects through
  `bridge::LaunchPort` (`AppLaunch`): offline readiness, validation, start,
  reset and the registry snapshot, over `crosshook-app`'s `LaunchService`.
  Requests are built with core's `LaunchRequest::from_profile` (the stored
  profile, its resolved method, the default Steam client path or the one
  derived from compatdata, the global umu preference) plus the game-only or
  trainer-only flag. Trainer parity,
  session registration, the gamescope watchdog, the `cancel_linked_children`
  cascade and the history finalizer are therefore the service's, unchanged.
- **Dependency gate.** Before a launch, the view-model `DepGate` checks the
  prefix through `bridge::DepGatePort` (`PrefixDepsService`): repair status,
  dependency status, install, repair. The gate modal (`screens::launch::gate_modal`)
  shows missing packages (Install + Launch, Skip and Launch, Cancel), the
  running install with its newest output lines (the job's own stream, which
  ends with the completion), the repair and the busy prefix. An install that
  cannot start shows a fixed, path-free toast (`Conflict`: another job holds
  the prefix; `Unavailable`: offline or no install tool).
- **Warnings.** The advisories a started launch returns (low disk, offline,
  trainer hash, mod coexistence) are listed under the launch buttons until the
  user confirms them (`LaunchWarnings`); each launch replaces the list.
- **Reset.** Asks for confirmation, then calls `LaunchService::reset_sessions`,
  which cancels only the sessions this process's registry holds for the
  profile. The UI has no kill path.
- **Console.** Each started session's stream is read by one task that feeds
  the console (output, exit) and the panel (diagnostic, exit). The console
  (`screens::console`) keeps one bounded ring per shown session (10,000 lines,
  8 MiB; the latest session per tab, Game or Trainer), so game and trainer
  output are separated by session id. Output is appended once per frame by the
  log view; with no output nothing redraws. Lines are selectable and copied
  only on Ctrl+C or Copy, through the clipboard seam. A stream that ends
  without an exit adds an inline error row; the session keeps running.
- **Dry-run.** The Dry-run button calls `LaunchPort::preview`
  (`LaunchService::preview` on the profile's full request; nothing
  spawns). The result feeds the pipeline detail and opens the
  preview modal (`screens::launch::preview_modal`): the highlighted command
  (the bridge maps core's `highlight_launch_preview` to view-model
  `CommandToken`s), the wrapper chain
  and the environment, each as selectable text, with Copy Command. Copy
  Command copies exactly the "Effective command" block it shows. A
  `steam_applaunch` line is copied as core escaped it (`escape_steam_token`),
  keeping assignment and argument boundaries. For `proton_run` and `native`,
  whose command core joins with plain spaces, control and invisible characters
  become spaces (a paste never runs a second line) and every word with a shell
  metacharacter is single-quoted, so an imported profile's argument cannot
  smuggle `;`, `|` or `$()` into a paste. Drawn
  preview text is stripped of control and invisible characters and bounded,
  in the modal and in the pipeline detail. A failed dry-run shows a fixed,
  path-free toast; a profile reload that drops one in flight says so, and a
  profile switch or closing Hero Detail drops it silently.
- **Diagnostic report.** The `Diagnostic` event of an own, current launch is
  kept by the flow (a new launch, a reset or a profile switch clears it); View
  diagnostic report opens `screens::launch::diagnostic_modal` (summary, exit,
  pattern matches fatal first, Show Details, Copy Report as pretty JSON).
- **Copies.** The preview's command and env, the report and the pipeline
  detail's env groups can hold secrets or user paths: they are copied only on
  an explicit activation or a selection copy, through the clipboard seam
  (`LaunchHost::clipboard`), and never logged. The pipeline detail's toggle and
  Copy buttons are focus stops of the launch section.
- **Drawer.** The height stays `[ui].console_drawer_height`; the collapsed
  state is the M1-43 pane entry `[ui.panes.console]` (its `size` mirrors the
  startup height). A collapsed drawer is drawn as the status bar with a Show
  toggle; a launch leaves it as the user left it and only reports the session
  in the status line. Deck, narrow and short windows always
  use the status bar.

`cargo test -p crosshook-ui --features test-support launch console` runs the
simulator tests (fake launch and dependency services). The throughput scenario
(5,000 lines/s for 10 s, replayed frame by frame) is
`screens::console::tests::a_log_flood_stays_within_the_ring_bound`; run it with
`--nocapture` to print the frame times. The release build runs the same flood in
the headless CI perf gate: the bench scenario `console_throughput` feeds the
production console through a `SessionFeed` and gates its p95 frame time and the
lines and bytes its ring keeps (`bench/console.rs`, `bridge/bench/console_feed.rs`;
see `scripts/bench/README-headless.md`).

## Onboarding wizard (YAN-870, M3-07)

`screens::onboarding::OnboardingWizardView` is a modal of up to five stages that creates a first
profile, with the readiness checks on the review stage. State is
`crosshook_view_model::onboarding::OnboardingWizard`; the draft
lives in a `ProfileEditorView` the wizard owns, so the four editing stages draw the editor's own
sections and nothing is saved until Save Profile.

- **Host contract (`OnboardingHost`).** `runner` runs the wizard's service effects (cached
  snapshot, probe, `dismiss_onboarding`; `bridge::OnboardingEffects`), `editor_runner` the
  editor's, `clipboard` and `links` the Copy command and Open docs seams, `steam_deck` the
  keyboard hint. Build the editor runner with `ProfileEditorEffects::creating_runner`: a new
  profile's save then goes through `ProfileEditorPort::create` (`ProfileWriter::create`, which
  checks the name and writes under one writer lock), refusing a name a saved profile already has
  (the Profiles screen's `runner` keeps upserting behind its overwrite
  review). `open(overlays, seed, on_close, ..)` returns `false` and opens nothing when the wizard
  is open, the overlay stack is full, or the editor is still finishing a save from an earlier
  opening; `on_close` gets the saved name, or `None` when setup was skipped, exactly once.
- **Names stay fresh.** Every `open` asks the editor to read its context again
  (`RefreshContext`), so the duplicate-name guard sees profiles written since the last opening;
  the writer's refusal is the backstop for a name that appears later still.
- **Escape, gamepad B and Skip Setup.** The modal takes them itself: on the first stage they skip
  setup (asking first when the draft holds more than the opening put there), on later stages they
  go back; a backdrop click does nothing. While a save or a dismissal is running they do nothing
  and Skip Setup is disabled: the modal stays open until it ends, so the opener always hears how
  it ended. A close the wizard did not make (the overlay stack closed under it) resets it and
  tells the opener `None`; it cannot cancel a write already running.
- **Focus.** The editor's controls draw through `FocusLayer::with_modal_scope`, so they are
  reachable under the modal's focus trap; the body scrolls in its own handle. The editor's
  focus requests (a missing required row on the review stage) move the wizard to the owning stage
  and go through `FocusLayer::request_focus_and_reveal` once the field is drawn.
- **Banner.** A save error stays until the draft changes (`OnboardingIntent::DraftEdited`) or
  the next Save; the duplicate-name banner clears when the name is edited.
- **Display.** `display::ReadinessDisplay` flattens and bounds every catalog text once, when the
  readiness changes, never per frame. At most 200 checks, tools and caveat items are built (the
  rest are counted in an "N more not shown" line). Copy command is offered only for printable
  ASCII the sanitizer leaves unchanged, and Open docs goes through `platform::links::open_link`
  (the allow-list). Copy is ASCII-only text: lookalike characters never reach the clipboard.

### Entry points

The setup wizard is a modal (`screens::onboarding::OnboardingWizardView`, state in
`crosshook_view_model::onboarding`) that creates a first profile, with readiness checks on its
review stage. The shell owns one wizard (`ShellHost::onboarding`, built by
`bridge::onboarding_host`; `shell/view/onboarding.rs` holds the entry points) and opens it in create
mode from three places:

- **First run.** When the shell is built it asks `OnboardingHost::first_run` once (the production
  host reads `Session::startup_snapshot()`; `OnboardingPrompt::should_open()` is `show &&
!has_profiles`) and opens the wizard when setup is due. The answer arrives on gpui's executor: no
  sleep, no polling, and the first frame is already drawn. The read happens once per app run, and
  `UiEvent::refreshes_startup_report()` events are not consumed for it, so a refresh never re-opens a
  wizard the user skipped. A failed read keeps it closed. Bench runs (`CROSSHOOK_BENCH=1`) leave
  `first_run` unset. Opening the wizard from anywhere ends the first run, so an answer that arrives
  after Add game opened it is ignored (no second modal, the draft is not reset).
- **Library Add game** (the toolbar and the empty library): `LibraryHost::add_game`, filled by the
  shell. A saved profile becomes the Library's selection (`LibraryScreen::select_created`), and a
  search or filter that would hide it is cleared; a skip changes nothing. Import from Steam stays a disabled seam.
- **Settings > General "Run setup wizard"**: `SettingsHost::setup_wizard`, filled by the shell; a
  saved profile takes the user to the Library with it selected. Hidden when the shell has no
  onboarding host.

**With the crash notice.** `app.rs` hands the notice to `Shell::show_startup_notice`, which opens it
at once: the notice never waits for the first-run read. When the answer says setup is due while a
startup notice is open, the wizard waits for the last open notice to close (any way) and then opens,
so the notice is always the top modal. **Add game / Run setup wizard** while the wizard cannot open
show an info toast ("Setup is already running."). The wizard (and its profile editor, whose
constructor loads the editor context) is built on its first open, so shell start makes no service
call for it.

**Dismissal.** Skip (or Escape on the first stage, after a confirmation when something was typed) and
a successful save call `dismiss_onboarding` (`onboarding_completed = true` in `settings.toml`), from
every entry point. Escape and gamepad B go back on later stages. Closing the app
dismisses nothing.

**Storage.** Runtime-only (stage, readiness result, banners, the shell's first-run flag). Persisted
data is the existing `onboarding_completed` and the host readiness snapshot, both written by the
bridge's effects. No command palette entry exists yet (YAN-840).

Tests: `tests/core_loop/onboarding/` (production shell over a fixture app: first run, ordering with a
startup notice, Add game through a real `ProfileWriter` save, Settings, the empty library),
`screens/onboarding/tests/` (the wizard over fakes), `screens/library/tests/add_game.rs`. Parity:
[`docs/internal/native-parity/onboarding.md`](../../../../docs/internal/native-parity/onboarding.md).

## Readiness nags and platform banners (M3-12)

The umu install guidance, the Steam Deck caveats, the per-tool reminders, the
nested-gamescope notice and the platform status come from one place
(YAN-904, #915). The setup wizard's Review stage shares the same board
(`OnboardingWizardView::with_nags`): its umu and Steam Deck sections hide when
the board has them dismissed, and their **Dismiss reminder** buttons
(`umu.dismiss`, `deck.dismiss`) dismiss through it (YAN-2814).

- **Registry** (`crosshook_view_model::nags::NagRegistry`, pure): decides which
  nags are active on each surface from the readiness probe, the platform facts
  and the dismissals (see the view-model README § _Nag registry_). The Library
  shows the umu and Steam Deck nags; the launch area the umu nag only for a
  `proton_run` profile, the Deck nag and the missing tools that are required or
  come with install guidance; Host tools (YAN-791) every nag, once ported.
- **Port and board.** `bridge::NagsPort` (`AppNags` over `OnboardingService`:
  `check_generalized_readiness`, `dismiss_legacy_nag`,
  `dismiss_readiness_nag`, `reset_nag_dismissals`; `HostToolsService::gamescope_session`;
  `platform::{is_flatpak, is_steam_deck}`; `runtime_helpers::is_unshare_net_available`,
  spawned only by the probe; the background-protection holder; the persisted
  dismissal keys) and `screens::NagBoard`, the shell's one entity that runs the
  registry (`Shell::nags`). The board probes when the shell mounts, on a bus
  resync and after a reset (`Effect::Load`, the `host-readiness` job off the UI
  thread); `RefreshPlatform` re-reads only the gamescope flag and the
  background protection (an environment read, no host command) before a launch,
  when the Launch options tab opens and on `BackgroundProtectionChanged` /
  the background-portal startup job (`bridge::nag_intent`). Nothing polls.
- **Dismissals are optimistic.** `Dismiss` hides the nag in the reduce that asks
  for it; the service writes settings and metadata in the background; a failed
  write brings the nag back and the board toasts "Tip not dismissed" (and
  "Tips not restored" for a failed reset). The gamescope notice is
  session-only: it hides without an effect and never reaches the service. A
  failed probe is not toasted (it would nag at every start); Settings › General
  shows `load_error` under its Reset dismissed tips row, with a **Check again**
  button (`settings.general.retry-readiness`) when the failed probe was the one
  after a reset (`NagRegistry::needs_retry`). A dismissal asked for during a
  reset is written after the reset answers (YAN-2827).
- **Untrusted text.** Catalog text (display names, commands, links) is
  untrusted: a probe maps through the wizard's shared conversion
  (`ReadinessSnapshot::from`: `https://` links only, no command with an unsafe
  character), then `Readiness::from_snapshot` with the bridge's `BannerText`,
  which offers a command only when the banner shows it verbatim on one line;
  the banners bound every line (`crosshook_widgets::text`).
- **Widgets** (`widgets/nags/{umu_install,steam_deck_caveats,readiness}.rs`,
  `widgets/platform_banner.rs`): `nag.<key>` status regions (`Role::Status`)
  with Copy install command (the clipboard seam, then an info toast), Open
  documentation (`nag.<key>.docs`, YAN-2813: the kept link through
  `platform::links::open_link`, so the `crosshook-app` allow-list and then the
  OpenURI portal; a fixed, link-free error toast when it is refused or fails;
  drawn only when the board's `NagBoardHost::links` is set) and an
  always-labelled Dismiss, in that Tab order; `platform.status` (`Role::Status`) lists Flatpak or
  native install, Steam client, umu-run, `unshare --net`, Steam Deck and
  gamescope when true, the M3-10 background-protection indicator
  (`screens::background_protection::indicator`, reused) and the probe time;
  `platform.gamescope` (`Role::Alert`) with a session-only
  Dismiss. Every control is a content-zone Tab stop built before the page's
  own controls, so Tab, the D-pad and A reach the banners first.
- **Surfaces.** The shell draws the Library's stack between the instance
  warning and the page card while the grid is shown (`shell::view::nags`; Hero
  Detail's launch area owns its own set, so the two never share a focus id);
  the launch section (`screens::launch::actions`) draws the platform status,
  the gamescope notice and the launch nags above the launch buttons, with the
  umu nag decided on the profile's resolved method once its target loaded
  (`None` before, so a `steam_applaunch` profile never flashes it);
  `LaunchFlow` refreshes the platform facts before a launch and when Hero
  Detail's Launch options tab opens (`hero_tab_changed`, from the shell's hero
  observer, never in render); Settings › General's **Reset dismissed tips**
  row (`settings.general.reset-tips`) calls the service through the board
  (settings timestamps first, then the SQLite rows, so Classic agrees).
- **Platform status and `launch_platform_status`.** That command and its hook
  were removed in #593 as no-caller code. The
  native strip is composed from the live services instead of a resurrected IPC
  command.

`cargo test -p crosshook-ui --features test-support -- nag banner` runs the bridge,
board, shell, Settings, launch-banner and widget tests (`nag` matches `nags`,
`nag_board` and `nags_launch_tests`, `banner` the launch `banners` and
`platform_banner`); `--test nags_gamescope` sets `GAMESCOPE_WAYLAND_DISPLAY` in its
own process.

## Controller input (YAN-839, YAN-845)

The shell maps controller intents to its existing keyboard and overlay actions.
LB/RB cycle focus zones like Shift+F6/F6, and LT/RT cycle routes while the main
surface has focus. Modal scopes and the command palette keep their focus rules.

- **Reader (`bridge/gamepad/`).** One thread owns gilrs and blocks on device readiness
  and the control socket. gilrs keeps its embedded and `SDL_GAMECONTROLLERCONFIG`
  mappings. Its inotify backend watches `/dev/input` in Flatpak, and udev handles native
  Linux. Connection changes refresh the inventory. Window activation and logind's
  `PrepareForSleep(false)` signal request an in-place rescan on the same thread.
  Dropping the control socket wakes and stops the reader.
- **Ownership (`input/gamepad/devices.rs` and `dedupe.rs`).** Each device is
  classified from vendor/product IDs and its OS name. While Steam's virtual pad
  is present, Valve physical pads and physical pads observed mirroring a virtual
  action are suppressed. Identical actions from different pads within 40 ms
  coalesce. A deliberate press or stick movement can take ownership after 300 ms
  of idle time. Removing the active pad releases ownership and the hold while
  preserving the shell's focused control and zone.
- **Repeat (`input/gamepad/state.rs`).** The left stick engages at 0.50 and
  releases at 0.40. A held direction moves immediately, then after 400 ms and
  every 120 ms on generation-guarded one-shot timers. Blur, disconnect and wake
  clear the hold. The input channel holds at most 64 events to preserve press and
  release order under backpressure.
- **Fallback.** The reader logs an info line when there are no accessible
  devices. Keyboard navigation remains available, including in older Flatpaks
  without `--device=input`. The reader waits for events without a timer.
  Backend failure ends the reader. The application filters raw gilrs logs,
  which can include device paths and names.
- **Diagnostics.** The settings export includes `app/gamepads.json` with
  classification, hexadecimal vendor/product IDs, and active/suppressed flags.
  This inventory and controller ownership are runtime-only.

The pinned gilrs 0.11.2 and gilrs-core 0.6.8 sources carry the Linux readiness
and rescan extension documented in [third-party/gilrs/README](../../../../third-party/gilrs/README).
Force feedback stays disabled. The SDL_GameControllerDB notice ships in
`packaging/licenses/SDL_GameControllerDB-Zlib.txt`.

`cargo test -p crosshook-ui --lib --features test-support gamepad` covers the
classification and ownership tables and exercises the real shell using
synthetic events. The physical device matrix is tracked in
[YAN-3079](https://linear.app/itcn/issue/YAN-3079/needs-yandy-verify-steam-input-deduplication-and-hotplug-on-hardware)
with the M5-01 checklist.

## Startup order

1. `crosshook_app::bootstrap::pre_runtime` (Phase A) with the startup
   `EnvPolicy` (`bridge/renderer_policy.rs`): instance lock, Flatpak gate,
   migrations, then the renderer variables and controller-mode resolution,
   before any CrossHook thread exists; the same `settings.toml` read yields
   the display/accessibility options.
2. gpui's platform (`app::platform`), still single-threaded: on Linux its
   constructor removes `XDG_ACTIVATION_TOKEN` and `WAYLAND_SOCKET`.
3. A two-worker tokio runtime, then `App::bootstrap` (Phase B) on it.
4. gpui `Application::run`; the runtime handle goes to `gpui_tokio`. With no
   Wayland or X11 display gpui would start headless; the app exits with
   status 3 instead.

`bridge::Started` only comes from `bridge::start`, and `app::run` consumes it,
so the event loop cannot start before bootstrap. `tests/bootstrap_ordering.rs`
checks the order in a real process: every renderer variable is written in the
env-policy step with one thread, and Phase A and Phase B finish before the
event-loop mark.

When the last window closes, or on `SIGINT`/`SIGTERM`/`SIGHUP`, gpui's loop
quits and `app::run` cancels every job (bounded by
`App::DEFAULT_SHUTDOWN_TIMEOUT`), releases the bus name and stops the runtime.

## Renderer override

gpui renders through wgpu and ignores `WGPU_BACKEND`, so the override steers
the Vulkan and EGL loaders. Precedence: a fallback relaunch, `--renderer`,
`CROSSHOOK_RENDERER`, `[ui].renderer`, then `auto`. A loader variable the user
exported wins over the mapping, except on a fallback relaunch.

| Value         | Variables set                                                                                          |
| ------------- | ------------------------------------------------------------------------------------------------------ |
| `auto`        | none                                                                                                   |
| `vulkan`      | none                                                                                                   |
| `gl`          | `VK_DRIVER_FILES`, `VK_ICD_FILENAMES` = `/dev/null`                                                    |
| `lavapipe`    | `VK_DRIVER_FILES`, `VK_ICD_FILENAMES` = the `lvp_icd` manifest; GL forced to Mesa software (below)     |
| `llvmpipe-gl` | Vulkan hidden, `__EGL_VENDOR_LIBRARY_FILENAMES` = Mesa's `50_mesa.json`, `LIBGL_ALWAYS_SOFTWARE` = `1` |

`software` is accepted as an alias for `lavapipe`. gpui also enumerates GL
adapters and ranks a hardware GL adapter above any CPU one, so `lavapipe` also
sets `LIBGL_ALWAYS_SOFTWARE=1` and `__EGL_VENDOR_LIBRARY_FILENAMES` to Mesa's
manifest, or to `/dev/null` (no GL adapter at all) when Mesa's manifest is
missing; otherwise the GPU's GL driver would win over it (YAN-2851). An
exported `__EGL_VENDOR_LIBRARY_FILENAMES` or `LIBGL_ALWAYS_SOFTWARE` still
wins, except on a fallback relaunch. When a CPU renderer opens on a hardware
adapter anyway, the app logs a warning and shows a "Software rendering is not
in effect" toast naming the exported variables, on every such start (an
explicit request clears the once-per-session marker); the status bar's adapter
(`software=false`) shows what actually runs.

`[ui].gpu_device` (`0x` + four hex digits) sets `ZED_DEVICE_ID` for GPU
renderers. Mesa manifests are looked up under `$XDG_DATA_DIRS`, `/etc` and the
Flatpak GL extension root. An invalid or unavailable value logs a warning and
means `auto`. The chosen renderer, its source, the variables set and the
adapter are logged (`renderer selected`, `window opened`).

**Automatic choice (M5-03).** Phase A probes the GPU environment
(`crosshook_core::platform::GpuEnvironment`: NVIDIA host driver version,
Flatpak GL extensions, Vulkan manifests, adapter variables; file reads only)
before any variable changes, then `platform/renderer/select.rs` decides `auto`.
A renderer the user asked for, or an exported loader variable
(`VK_DRIVER_FILES`, `VK_ICD_FILENAMES`, `__EGL_VENDOR_LIBRARY_FILENAMES`,
`LIBGL_ALWAYS_SOFTWARE`), takes precedence during initial selection. Adapter pickers (`DRI_PRIME`,
`ZED_DEVICE_ID`, `MESA_VK_DEVICE_SELECT`) are honoured and do not stop `auto`.
Otherwise the lowest of these wins on the ladder GPU Vulkan → GPU GL →
lavapipe → llvmpipe-GL: one level below a renderer the previous start crashed
on, the session's earlier fallback, and for a Flatpak NVIDIA GL extension that
is missing or does not match the host driver `auto` (another GPU renders) or
lavapipe (NVIDIA only). Nothing wrong means `auto`, gpui's own adapter order
(the compositor's GPU first, FIFO presentation).

**Crash-loop breaker.** `bridge/renderer_breaker.rs` reads the markers in
Phase A and, once bootstrap succeeded, writes `renderer-starting` (the
renderer tried) before gpui creates a surface, in the private runtime
directory (`$XDG_RUNTIME_DIR/app/dev.crosshook.CrossHook/crosshook/` under
Flatpak, `$XDG_RUNTIME_DIR/crosshook/` otherwise). It is removed 10 s after the
window opened or on a clean exit; a marker found at the next start steps down
one level, and `renderer-fallback` keeps that level (and the level of a
no-window relaunch whose chain started from `auto`) for the rest of the login
session. A forced renderer, and the no-window relaunch of one, neither read
nor write them and clear both. The no-display exit removes the marker. Without a usable runtime
directory the breaker is off with a warning. Debug builds simulate a crash with
`CROSSHOOK_TEST_RENDERER_CRASH=<renderer>` (abort 3 s after the window opened
on that renderer).

**Visible reason.** When `auto` left the preferred path, a no-window retry
succeeded, or `auto` opened on a CPU adapter, a toast explains the renderer
and reason once per login session for the
same fallback (`renderer-notice`) (with the
`flatpak update` / `org.freedesktop.Platform.GL.nvidia-<version>` fix for the
NVIDIA case) and its "Renderer settings" action opens Settings → Appearance,
whose "Active renderer" line shows the same reason. `app/renderer.txt` in the
diagnostics export adds the reason, whether a crash marker triggered the
fallback, gpui's adapter enumeration and the probe; core's `system-info.txt`
has the probe too.

**CPU fallback (ADR-0006 C3).** If `open_window` fails, the app shuts down on
tokio and re-execs itself (same PID) on the next renderer: lavapipe, then
llvmpipe-GL, skipping one whose Mesa driver is missing. The instance lock fd is
close-on-exec and the new image takes it through
`CROSSHOOK_INSTANCE_HANDOFF`. If nothing is left it prints why and exits with
status 3; it never keeps running without a window.

On NVIDIA Wayland, a selected `gl` renderer gets the first attempt. The
known NVIDIA EGL initialization panic during the first window open also
enters this retry. The log records the failure and the adapter that opened
the window. The retry applies to this launch and leaves the renderer
preference intact. [Upstream GPUI report](https://github.com/zed-industries/zed/issues/67846).

The variables stay on the UI process. The plan records the user's value (or
none) of every loader variable it set or removed, and Phase A installs that
record as core's `platform::inherited_env` restore (YAN-2521). Every shared
spawn path (launch, trainer and helper scripts, the install/update/
run-executable/prefix-deps jobs, the prefix-deps check and restore runs, launch
hooks, community git) gives children the user's values back, or removes the variable, unless
the command sets it explicitly, so profile `custom_env_vars` still win. The
fallback relaunch and the restart apply the same restore. Under Flatpak
host children use `flatpak-spawn --clear-env` and never saw these variables.

## Exit statuses

A second launch asks the running instance (Classic or native) to raise its
window over D-Bus and prints the same messages as Classic. The running
native instance raises its window through `bridge/activation.rs` (YAN-1939):
after the main window opens, `app::run` installs a `GpuiActivation` handler
on the bootstrapped app; the relay's blocking pool queues each `Activate`
request and the foreground task answers only after
`Window::activate_window` ran, so exit 0 means the window was raised. The
launcher's activation token cannot be forwarded (gpui exposes no token API;
YAN-2792), so on focus-stealing-prevention compositors the raise may only
mark the window as demanding attention. While neither the instance lock nor
the bus name guards the process, the shell shows the session-dismissible
unguarded-instance warning (`ShellHost::instance_unguarded`).

| Status | Meaning                                                             |
| ------ | ------------------------------------------------------------------- |
| 0      | Normal exit, or another CrossHook was running and raised its window |
| 1      | Bootstrap failed, or the running instance could not be activated    |
| 2      | Invalid command line                                                |
| 3      | No window could be opened (no renderer, or no display)              |
| 101    | Crash (Rust panic); see _Crash reports_                             |

## Crash reports

`crash.rs` installs a panic hook after bootstrap, before the event loop. On
a panic it writes `crash-<utc>.log` to `crashes/` next to the structured log
(`$XDG_DATA_HOME/crosshook/logs/crashes`, under
`~/.var/app/dev.crosshook.CrossHook/` in Flatpak) with the version and git
revision, the pinned toolkit (from `Cargo.lock`), the renderer plan and
adapter, the session type (Wayland, X11, gamescope, Flatpak), the panic
message and location, a forced backtrace, and the last 200 log lines (an
in-memory ring buffer in `crosshook_core::logging`). Home paths are redacted
to `$HOME`, the directory keeps the 10 newest logs (`0700`, files `0600`),
one run writes at most 3 (a caught panic in a loop cannot evict older ones),
and an `unacknowledged` marker makes the next start open an overlay dialog
(`crash_notice.rs`, focused on Dismiss) with **Copy report**, **Open
folder** (OpenURI portal first) and **Dismiss** (deletes the marker unless a
newer crash replaced it). Escape or gamepad B closes it and keeps the marker. When the directory is unwritable the report goes to
stderr; the hook never panics. The file handling lives in
`crosshook_app::crash_log`; `bridge/crash.rs` is the sink.

The diagnostics export includes every kept crash log (`app/crash-*.log`,
also from Classic, empty when there are none); `bridge::export_diagnostics`
adds `app/renderer.txt`, `app/ui.log` and `app/gamepads.json` for the Settings
screen (M3-09).

Debug builds accept `--crash-test`, which panics right after the hook is
installed: `cargo run -p crosshook-ui -- --crash-test`.

## Release profile

The workspace `[profile.release]` uses fat LTO, one codegen unit and stripped
symbols. Classic selects `opt-level = "z"` in `build-release-binary.sh` because
it shares the Flatpak with Native Preview. The GNOME SDK Native build already
selects `z` and additionally enables packed relative relocations on x86_64.
Host Native keeps Cargo's default speed optimization for the headless startup
regression gate. Unwinding stays enabled: app services use `catch_unwind`, and
the crash hook above captures a backtrace.

The same-revision A/B experiment for YAN-2796 at `42847e61` measured:

| Binary / policy     | Default `opt-level = 3` | `opt-level = "z"` | Reduction | Decision                |
| ------------------- | ----------------------: | ----------------: | --------: | ----------------------- |
| `crosshook-native`  |              30.541 MiB |        19.300 MiB |    36.8 % | keep `z`                |
| host `crosshook-ui` |              58.255 MiB |        36.410 MiB |    37.5 % | keep speed optimization |

The corresponding isolated Flatpak installation fell from 64.921 MiB (+34.203
MiB over v0.6.1) to 53.681 MiB (+22.962 MiB), inside alpha.1's +30 MiB gate.
The Flatpak contains Classic and SDK Native, so host Native's profile does not
change that installed-size result. Applying `z` globally made both
`native-headless` warm-start attempts exceed the 10% regression limit, which is
why it is not the final host Native policy. Full measurements, timing fields,
crate breakdown, CI evidence and raw `cargo bloat` output are in
[`docs/internal/perf/native-flatpak-size.md`](../../../../docs/internal/perf/native-flatpak-size.md).

## Theme

At startup `app.rs` registers the embedded fonts, builds the `crosshook_widgets::theme::Theme`
from the options Phase A read with the renderer preference (`bridge/theme_prefs.rs`:
`high_contrast`, `reduced_motion`, `[ui].controller_mode`, `density` and `ui_scale`), sets it as
a gpui global, and points GPUI Kit's theme at the same tokens and fonts (`platform/kit_theme.rs`).
`bridge/appearance.rs` then reads `org.freedesktop.appearance` through the Settings portal and
follows `SettingChanged`: `high_contrast = "auto"` follows the portal's contrast live, while
explicit `on`/`off` remains authoritative. Portal absence or invalid values mean normal contrast
and debug-only logging. Automatic reduced motion is still off until its detector lands.
`[ui].controller_mode` defaults to `auto`, which enables the controller layout and
prompt legend on the first deliberate controller input. The layout remains active
for the session after unplugging a controller. Explicit `on` enables it at
startup. Explicit `off` disables controller navigation and the legend.
Settings applies the choice live. The active device selects Xbox, PlayStation
or Steam Deck prompts. Before a device takes ownership, the host and primary
display select the Deck or Xbox fallback. The root view calls `Theme::sync_viewport`
to apply the shared window-size breakpoints.

`theme/backdrop.rs` records every historical Classic blur occurrence and its native substitute;
art-backed fills use M1-21's byte-weighted LRU populated by `spawn_blocking`, never a live blur
shader. `format.rs` holds the relative-time and byte-size rules and uses `LC_ALL`, `LC_TIME`
and `LANG` (with `en-US` fallback) for chrono-localized dates and times. `theme/backdrop/scrim.rs`
is the one contrast-safe scrim and layer stack over that art, used by the profile editor's section
tabs and the Hero Detail header. The header (`screens/hero/backdrop.rs`) shows what
`resolve_hero_image` picks: the profile's custom background, the automatic background, then the
Steam header art, each asked for only once the one before it is missing. High contrast loads and
draws none, and a game without art keeps the plain header. Portal values, locale and
backdrop textures are runtime-only; the only persisted datum is the existing TOML contrast
preference.

## Focus keys for GPUI Kit widgets

`platform/kit_focus.rs` binds the `crosshook-widgets` focus keys plus one override for GPUI
Kit: Up and Down on a closed `Select` move focus instead of opening the menu (Enter or Space
opens it). Without it, Down opens the menu and also moves focus on, leaving the menu open
behind the next control. `app.rs` calls `kit_focus::bind_keys` once, after `gpui_kit::init`,
because a binding at the same key-context depth wins only when it is bound later.

`examples/focus_kit/` is a form of a Kit `Input` and `Select` in the focus layer. The
`focus_kit` tests drive it headless (typed spaces, opening and picking from the Select, arrows
passing it); the example opens it on a real display and logs every focus change, activation,
menu change and text change.

## File dialogs, links and clipboard (M1-22)

Views use three UI-owned seams in `platform/`, and the bridge supplies the portal side:

- **File dialogs** (`platform/dialogs/`): build a `FileDialogRequest` (open file(s), open
  directory or save; filters, start folder, the recent-files list to update) and call
  `dialogs::choose(bridge::file_dialogs(&session), &overlays, request, on_done, cx)`.
  `bridge/portals.rs` shows the xdg-desktop-portal **FileChooser** through `ashpd` (the same
  crate and version gpui links; no gtk3/glib and no `rfd`, GitHub #26). Every picked path goes
  through core's `resolve_picked_host_path_default`, so a Flatpak document-portal or
  `/run/host` path reaches `on_done` as a host path; a pick that does not resolve shows an
  error toast instead. Profile exchange uses `dialogs::choose_with_access`, which also
  retains the document-portal grant for reading or writing the selected file. The
  host path stays available for export checks and toast text.
  Picks and typed paths are pushed to the request's recent-files list as host paths only once they are handed to `on_done`
  (`recent.toml`, format unchanged).
- **Missing portal:** when the portal is missing or fails, an error toast and a typed-path
  dialog appear. The typed path must be absolute and canonical (no `.`, `..` or repeated slashes, which would dodge the document-portal rules), free of control characters, at most 4096
  bytes and (for files) match a filter; it is then resolved like a pick and checked on the host
  (the file or directory exists; for a save, its folder). Errors are fixed, path-free text.
- **Links** (`platform/links.rs`): `links::open_link(bridge::external_links(&session),
&overlays, url, cx)`. The bridge checks the URL with `crosshook_app::external_links`
  (https on `external_links::ALLOWED_HOSTS` or a subdomain, or exactly one of
  `external_links::EXACT_HOSTS`; see the crosshook-app README, _External links_) before anything
  leaves the process and opens the
  normalized URL through the **OpenURI** portal. gpui's `open_url` / `open_with_system` run
  `xdg-open` first and are banned (`clippy.toml`, `scripts/check-host-gateway.sh`).
- **Parent window** (`bridge/portal_parent.rs`, YAN-2683, YAN-2715): each FileChooser, OpenURI
  and `OpenDirectory` ("Open folder" after a profile export) request carries the focused CrossHook window as its parent, so the dialog opens modal to it
  and stays above it. The handle comes from gpui's public raw window handle through `ashpd`'s
  `raw_handle` support: an `xdg-foreign` export on Wayland (`wayland:<handle>`) or the XID on
  X11 (`x11:<xid>`). `ashpd` cannot withdraw a Wayland export it made on gpui's display, so
  each window is exported once and its handle reused; the export ends with the window. With
  no focused window, a compositor without `xdg-foreign` or no export within 2 s, the request
  goes out without a parent; a window that could not be exported is not tried again. The parent never
  changes which links are allowed.
- **No activation token** (YAN-2704): OpenURI and `OpenDirectory` requests are sent without
  an XDG activation token, by decision. gpui keeps the input serial and its
  `xdg_activation_v1` global private, so a token tied to the click cannot be requested, and
  CrossHook does not wait for gpui to expose one. On compositors with focus-stealing
  prevention (KWin, Mutter) the browser or file manager may open behind CrossHook or only
  demand attention. A token would change focus only: links are still gated by the
  `external_links` allow-list, and folder requests (`OpenDirectory`, mod folders) by their
  filesystem checks (a regular file or directory, opened `O_NOFOLLOW`).
- **Clipboard** (`platform/clipboard.rs`): the public seam for the GPUI desktop adapter in
  `bridge/clipboard.rs`, with `MemoryClipboard` for tests. The Wayland backend uses a keyboard
  or pointer serial for selection ownership. GPUI gives no write acknowledgement, so Trainer
  Version and the launcher preview offer an Enter or click retry when the write is unconfirmed.

Portal handles, requests, clipboard contents and copy feedback are runtime-only.

Outside Flatpak (`cargo run`), `xdg-desktop-portal` and a backend that implements FileChooser
and OpenURI (for example `xdg-desktop-portal-gtk`, `-gnome` or `-kde`) must be installed and
running; without them dialogs fall back to the typed path and links fail with a toast.

The Kit mapping goes through `gpui_component::Theme::update`, the write path that reconciles
Kit's renderable `tokens` (and the Base layer's scrollbar copy) with its `colors` after the
edit, so Kit widgets really fill from the CrossHook tokens; `Theme::global_mut` leaves them
stale. Kit's primary and secondary buttons mirror the native ones (`theme/styles/controls.rs`),
and every Kit foreground paired with a mapped background is chosen by contrast: `readable_on`
picks, between the matching `On*` token and `Bg`, whichever reads best on that colour. Kit's
status buttons are solid, with lighter hover and pressed shades, where the native ones are
tinted: Kit has no text colour that would read on a tint. The mapping is applied at startup and
again when an option changes, never on resize; `kit_theme_tests` proves no mapped token changes
with the window size.

## Commands

```bash
./scripts/dev-native.sh --native                      # from the repo root: cargo run -p crosshook-ui
./scripts/dev-native.sh --native --renderer llvmpipe-gl
cargo run -p crosshook-ui -- --renderer llvmpipe-gl
cargo test -p crosshook-ui
cargo run -p crosshook-ui --example focus_kit                # GPUI Kit widgets in the focus layer
cargo test -p crosshook-ui bridge          # the async bridge
cargo test -p crosshook-ui input           # controller input (synthetic; no device)
./scripts/check-ui-layering.sh              # from the repo root
cargo build --release -p crosshook-ui
```

`./scripts/install-native-build-deps.sh` installs the native UI build dependencies.
`./scripts/build-release-binary.sh --only-native` stages the host-built binary in `DIST_DIR`.

See [Testing a ported native screen](../../../../docs/internal/native-parity/README.md) for the headless behavior harness and the lavapipe snapshot suite.
