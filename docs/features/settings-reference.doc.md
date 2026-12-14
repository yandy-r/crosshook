# Settings reference

CrossHook stores user settings as TOML in `settings.toml`. This page documents
where the file lives, how to edit it by hand, and every key of the `[ui]`
table (layout and display preferences).

## File location

- **Flatpak (current release), live config:**
  `~/.var/app/dev.crosshook.CrossHook/config/crosshook/settings.toml`
- **Legacy/AppImage:** `~/.config/crosshook/settings.toml` (imported into the
  Flatpak sandbox on first launch; not the live path after migration).

## Editing rules

- Edit the file **while CrossHook is closed**. The application writes settings
  on change and on exit, so edits made while it is running can be overwritten.
- Unknown keys are preserved verbatim, including unknown keys inside `[ui]`,
  so newer or older builds do not lose each other's settings.
- Loading `[ui]` never fails: a key with the wrong type or an invalid value
  is reset to its default, and a number outside its range is clamped. Each
  fix-up logs one warning naming the key and the reason (never the value).
- Saves are atomic (temporary file plus rename).

## [ui]

The `[ui]` table holds layout and display preferences shared by the Classic
(Tauri/WebKit) UI and the upcoming native UI.

| Key                     | Type or values                                    | Default             | Range               | Used by                                                 |
| ----------------------- | ------------------------------------------------- | ------------------- | ------------------- | ------------------------------------------------------- |
| `library_view_mode`     | `grid`, `list`                                    | `grid` when absent  | –                   | Classic Library toggle; native UI library               |
| `window_width`          | integer (logical pixels)                          | absent = centred    | 800–16384           | Native shell                                            |
| `window_height`         | integer (logical pixels)                          | absent = centred    | 600–16384           | Native shell                                            |
| `ui_scale`              | float                                             | `1.0`               | 0.75–2.0            | Native UI; covers gamescope at scale 1.0 and docked TVs |
| `density`               | `compact`, `comfortable`, `spacious`              | `comfortable`       | –                   | Native UI spacing                                       |
| `renderer`              | `auto`, `vulkan`, `gl`, `lavapipe`, `llvmpipe-gl` | `auto`              | –                   | Native UI renderer; see the notes below                 |
| `gpu_device`            | PCI device id, e.g. `"0x2d18"`                    | absent = gpui picks | `0x` + 4 hex digits | Native UI adapter preference (GPU renderers only)       |
| `controller_mode`       | `auto`, `on`, `off`                               | `auto`              | –                   | Native UI controller navigation                         |
| `sidebar_collapsed`     | boolean                                           | `false`             | –                   | Native UI sidebar                                       |
| `inspector_width`       | integer (logical pixels)                          | `320`               | 240–640             | Native UI inspector pane                                |
| `console_drawer_height` | integer (logical pixels)                          | `280`               | 120–800             | Native UI console drawer                                |
| `palette_recent`        | array of command ids                              | `[]`                | at most 10 ids      | Native UI command palette; move-to-front, deduplicated  |
| `panes`                 | table of `<pane_id> = { size, collapsed }`        | absent = no panes   | size 1–16384        | Native UI resizable split panes; see the notes below    |

Notes:

- `library_view_mode`, `window_width` and `window_height` are optional: an
  absent key means “not set” and is not written back until a value exists.
  The window size is saved on resize end by the native shell, not by Classic:
  300 ms after the last resize step, and at once on quit. Only a plain
  windowed size is saved, so maximising or going fullscreen keeps the size
  the window returns to. The next launch opens centred at the saved size,
  shrunk to fit a smaller display but never below the window's 960x600
  minimum.
- `renderer` steers the Vulkan and EGL loaders (gpui ignores `WGPU_BACKEND`):
  `vulkan` changes nothing, `gl` hides every Vulkan driver, `lavapipe` and
  `llvmpipe-gl` select Mesa's CPU drivers (`lavapipe` also makes OpenGL
  software, or hides it, so a GPU's OpenGL driver cannot take over). If a CPU
  renderer still opens on a GPU, a toast says software rendering is not in
  effect. `--renderer` and the
  `CROSSHOOK_RENDERER` environment variable override it, and a loader variable
  you export yourself (`VK_DRIVER_FILES`, `VK_ICD_FILENAMES`,
  `__EGL_VENDOR_LIBRARY_FILENAMES`, `LIBGL_ALWAYS_SOFTWARE`, `ZED_DEVICE_ID`)
  wins over the setting. An invalid or unavailable value logs a warning and
  means `auto`. When no window can be opened, the native UI relaunches itself
  on lavapipe, then llvmpipe-GL, and exits with status 3 if neither works. The
  earlier spellings `wgpu` and `tiny-skia` are read as `vulkan` and
  `llvmpipe-gl`, and `software` as `lavapipe`.
- With `auto`, the native UI falls back on its own when it finds a problem:
  one renderer level down (GPU Vulkan → OpenGL → lavapipe → llvmpipe-GL) after
  a start that stopped within 10 seconds of opening its window, and away from
  NVIDIA when the Flatpak `org.freedesktop.Platform.GL.nvidia-<version>`
  extension is missing or does not match the driver. A fallback lasts until
  you log out, a toast says why, and Settings → Appearance shows the active
  renderer and the reason. Any renderer you choose yourself is never
  overridden. The crash marker lives in `$XDG_RUNTIME_DIR` only (cleared at
  logout); no setting is added. An older CrossHook that does not know a value resets it to
  `auto` when it next saves settings.
- `gpu_device` is normalized to lowercase (`0X2D18` → `0x2d18`); an invalid
  value is dropped with a warning.
- `palette_recent` ids must match
  `^[a-z][a-z0-9-]{0,31}(:[a-z0-9][a-z0-9-]{0,31}){0,2}$` (at most 98 bytes);
  invalid entries are dropped with a warning that gives only the count. The
  native command palette ignores IDs it does not recognize. Use **Clear recent**
  in the palette or edit the list in `settings.toml`.
- `[ui.panes.<pane_id>]` saves one resizable split pane: `size` (integer,
  logical pixels along the split axis) and `collapsed` (boolean, default
  `false`). The native UI saves a pane when a resize is committed (drag end
  or a keyboard step), never during a drag, and writes `settings.toml` once
  no further commit has arrived for 300 ms (each commit restarts the wait),
  so a held arrow key costs one write after it is released. All panes changed
  in that time go out in one write. A commit still inside that 300 ms window
  when CrossHook quits or restarts is written before it exits (waiting at
  most one second). A pane with no entry uses its split's
  default size. Pane ids are 1–64 bytes of `a`–`z`, `0`–`9`, `_`, `.` and
  `-`, and at most 64 panes are kept: once 64 are saved, a new pane's size
  applies until exit but is not written (a warning gives only the count), and
  saved panes are never evicted for it. On load an out-of-range `size` is
  clamped; an invalid id, a non-table entry, or a missing or non-integer `size`
  drops that entry; a non-boolean `collapsed` reads as `false`; entries over
  the 64 limit are dropped. Each case logs a warning naming `panes` (and the
  pane id once valid), never the value. Other keys inside an entry are kept
  and written back unchanged (a saved resize changes only `size` and
  `collapsed`), so a newer build's additions survive. The shell's inspector
  and console drawer keep `inspector_width` and `console_drawer_height` and
  are not panes.
  Classic ignores this table, and older CrossHook builds keep it unchanged.

### Example

```toml
[ui]
library_view_mode = "list"
window_width = 1280
window_height = 800
ui_scale = 1.25
density = "compact"
renderer = "auto"
controller_mode = "auto"
sidebar_collapsed = false
inspector_width = 320
console_drawer_height = 280
palette_recent = ["route:library", "route:settings"]

[ui.panes."library.detail"]
size = 360
collapsed = false
```

## Import from the Classic WebKit storage

On launches where `settings.toml` loads successfully and has no
`[ui].library_view_mode`, CrossHook attempts to read the old Classic preference
from the WebKit `localStorage` database (`tauri_localhost_0.localstorage`, key
`crosshook.library.viewMode`):

- **Flatpak:** `~/.var/app/dev.crosshook.CrossHook/data/dev.crosshook.CrossHook/localstorage/`
- **Legacy/AppImage:** `~/.local/share/dev.crosshook.CrossHook/localstorage/`

The current app-id directory is tried first, followed by the legacy
`com.crosshook.native/localstorage/` directory under the same data root.
The read snapshots the database and its `-wal` sidecar, when present, into a
private temporary directory so SQLite can read the newest uncheckpointed WAL
value without modifying or locking the original files. Each source must be a
regular file no larger than 16 MiB. A missing or unreadable database writes
nothing; import is best-effort and never user-facing, and the library uses
`grid` if no value is imported. The attempt is repeated on eligible launches
until `[ui]` stores a view mode. Explicit store roots skip import. After a
successful import, the Library toggle reads and writes
`[ui].library_view_mode` in `settings.toml` and no longer touches `localStorage`.

## Degraded behaviour

If the settings file is not writable, `[ui]` changes still apply in memory for
the rest of the session but are not persisted. When Classic fails to save the
Library view mode, the toggle returns to the last saved mode.

Classic writes `[ui]` changes immediately; nothing is held back for later.
The native UI coalesces layout and palette-recency changes and writes pane
sizes 300 ms after the last change. When it quits (window close, Quit, or
`SIGINT`/`SIGTERM`/`SIGHUP`) it writes whatever is still pending and waits
at most one second for it; a failed write is logged.

Native command palette recency uses its own coalesced writer. If that save
fails, CrossHook logs the error and keeps the recent commands for the rest
of the session.

## Runtime-only state

Toast and banner dismissals (rename toasts, the Flatpak migration toast) are
per-session. Classic keeps them in `sessionStorage` (cleared on restart), while
the native UI keeps them in memory. Neither writes them to `settings.toml`.

## Known limitations

- Builds before 0.6.1 do not preserve unknown tables and drop `[ui]` when
  they save settings. Builds from 0.6.1 until the release that reads it keep
  the table verbatim but unread; `[ui]` itself is new in 0.7.0.
- A `renderer` value written by a newer build (for example a future backend)
  reads as `auto` on an older build, and the unknown value is lost on the
  next save from that older build.
- `window_width` / `window_height` are only written by the native shell on
  resize end; Classic never sets them.
- Pending native UI settings writes (layout, palette recency, pane sizes)
  are saved on a normal quit and on `SIGINT`/`SIGTERM`/`SIGHUP`, within a
  one-second limit. `SIGKILL`, a crash, or a write still running at that limit
  can lose the last change.
- On `SIGINT`/`SIGTERM`/`SIGHUP` (for example at logout) the native UI also
  writes queued Hero launch option, Trainer tab and profile editor edits
  before it quits, waiting at most five seconds. It cannot ask at that point,
  so an edit that conflicts with a newer file on disk, failed to write, needs
  correction or is still writing at the limit is lost; the log says so. A
  window close asks about such edits instead.
- The WebKit import refuses a symlinked database file or `-wal` sidecar.
  Symlinked parent directories (for example `~/.local/share`) are allowed.
