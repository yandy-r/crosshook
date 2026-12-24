# crosshook-cli

The `crosshook` command: a thin shell over `crosshook-core` (profiles, Steam
discovery, status, diagnostics) and `crosshook-app` (launches).

## Settings file

`--config PATH` loads the named TOML file for `launch`, `profile`,
`diagnostics export` and `status`. The file must exist and contain valid
settings. If it leaves `profiles_directory` empty, the CLI uses
`$XDG_CONFIG_HOME/crosshook/profiles` (or `~/.config/crosshook/profiles`).
A relative `profiles_directory` is resolved from the working directory.
If you previously passed a profiles directory as `--config`, set
`profiles_directory` in a settings file and pass that file instead.

## `crosshook launch`

Loads a profile, builds the game request and starts it through
`crosshook_app::services::launch::LaunchService`, the pipeline the GUI uses.
The CLI adds no launch logic of its own:

- `launch.rs` builds the request, handles `--dry-run` and starts the session.
- `session_presenter.rs` prints the session's events.

The service is built with `LaunchService::for_cli`, not `App::bootstrap`: the
bootstrap takes the single-instance lock, so a CLI launch could not run while
the GUI is open, and it would run the GUI's migrations and startup jobs.

Like a GUI launch, a CLI launch records launch history, the version snapshot
and the known-good tag, collects launch warnings, runs the profile's launch
hooks and gets the gamescope watchdog. The command returns once the session's
post-exit work is done, which includes the output of any process that still
holds the launch's output pipes. `crosshook launch` starts only the game,
even when the profile includes a trainer.

For `steam_applaunch`, the CLI waits for the game to exit, runs
`post_exit_hooks` once and then returns. It waits even without hooks.
Steam launches the game separately, so the exit code and diagnostics still
describe `steam-launch-helper.sh`. The CLI watches the game's executable name
every two seconds. Three consecutive misses confirm exit, so another process
with the same name can keep the command open.

If the game never appears, the CLI runs the hooks and returns ten minutes
after a successful helper exit, or one minute after a signal ends the helper.
A nonzero helper exit code triggers the hooks immediately.

| Stream | Content                                                           |
| ------ | ----------------------------------------------------------------- |
| stdout | The launch log, line by line                                      |
| stderr | `warning: …` advisories, skipped-output notices, exit diagnostics |
| log    | `cli-<profile>-<ms>.log` in the private per-user log directory    |

| Exit code      | Meaning                                                                                    |
| -------------- | ------------------------------------------------------------------------------------------ |
| 0              | The launched process exited successfully                                                   |
| its exit code  | The launched process exited unsuccessfully                                                 |
| `128 + signal` | A signal ended the launched process                                                        |
| 1              | General error (settings, missing profile name)                                             |
| 3              | Profile not found                                                                          |
| 4              | The launch could not start, its output could not be written, or its exit status is unknown |

A launched process may itself exit with 1, 3 or 4; the stderr line
`launch process exited with status …` is printed for every unsuccessful process.
A gamescope compositor that the watchdog ends after the game exited counts as a
success, as it does in the launch history.

### Differences from v0.6.1 and earlier

- The launched process's status is the exit code. Every unsuccessful process
  used to exit with 4.
- `proton_run` and native output is captured in the log, printed and analyzed.
  It used to be discarded.
- Start failures name the step that failed (`failed to build …`,
  `failed to launch …`).
- A stdout reader that falls far behind skips log batches with a notice instead
  of slowing the tail.
- Launch hooks run, launch warnings are printed to stderr, and history and
  version snapshots are recorded.
- A helper from `--scripts-dir` must pass the full runtime-helper trust check
  (owned by you or root; neither it, its directory nor its sibling helpers
  writable by others). Only its owner used to be checked.
- Paths under the home directory are shown as `~` in diagnostics.

### Limits

- History, snapshots and tags are keyed by profile name and recorded only when
  the profile comes from the directory selected by the installed settings.
  Snapshots and tags also need a profile the GUI has already registered.
- A CLI ended by a signal (Ctrl-C) skips the post-exit work. If the child has
  already exited, its history row may already be complete. The next GUI
  start marks any unfinished row abandoned.
