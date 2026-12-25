# CrossHook Quickstart

CrossHook is a native Linux desktop application that launches game trainers alongside Steam/Proton games. CrossHook runs directly on your Linux system -- no WINE or Proton required for CrossHook itself. Trainers still run under Proton, targeting the game's compatdata prefix. The same direct Proton path is used by the `Install Game` sub-tab inside the Profile panel when you are setting up a new Windows game, but that flow now opens a review modal so you can confirm the generated profile before saving it.

If you want the deeper Steam-specific workflow details, jump to the [Steam / Proton feature guide](../features/steam-proton-trainer-launch.doc.md).

## Table of Contents

1. [CrossHook Quickstart](#crosshook-quickstart)
   1. [Table of Contents](#table-of-contents)
   2. [Supported Environments](#supported-environments)
   3. [What You Need](#what-you-need)
   4. [Install CrossHook](#install-crosshook)
      1. [Linux Desktop](#linux-desktop)
      2. [Steam Deck](#steam-deck)
   5. [Update CrossHook](#update-crosshook)
      1. [Downgrading to v0.6.1 is untested](#downgrading-to-v061-is-untested)
   6. [Legacy Data Import](#legacy-data-import)
   7. [First Launch](#first-launch)
   8. [Create a Profile](#create-a-profile)
      1. [Import from Steam](#import-from-steam)
   9. [Custom environment variables](#custom-environment-variables)
   10. [Command arguments](#command-arguments)
   11. [Trainer prefix dependencies](#trainer-prefix-dependencies)
   12. [ProtonDB guidance](#protondb-guidance)
   13. [Launch a Game with a Trainer](#launch-a-game-with-a-trainer)
   14. [Dry Run / Preview Mode](#dry-run--preview-mode)
   15. [Launch Modes](#launch-modes)
       1. [Steam App Launch (`steam_applaunch`)](#steam-app-launch-steam_applaunch)
       2. [Proton Run (`proton_run`)](#proton-run-proton_run)
       3. [Native (`native`)](#native-native)
   16. [External Launcher Export](#external-launcher-export)
   17. [Community Profiles](#community-profiles)
   18. [Pinned Profiles](#pinned-profiles)
   19. [Health Dashboard](#health-dashboard)
   20. [Diagnostic Export](#diagnostic-export)
   21. [Using the CLI](#using-the-cli)
       1. [Check system status](#check-system-status)
       2. [Manage profiles](#manage-profiles)
       3. [Steam discovery](#steam-discovery)
       4. [Launch a game](#launch-a-game)
       5. [Generate shell completions](#generate-shell-completions)
       6. [Export diagnostics](#export-diagnostics)
   22. [Troubleshooting](#troubleshooting)
   23. [Related Guides](#related-guides)

## Supported Environments

| Environment   | How CrossHook runs                 | Best use case                                        |
| ------------- | ---------------------------------- | ---------------------------------------------------- |
| Linux Desktop | Install and run the Flatpak bundle | Desktop Linux users with Steam/Proton games          |
| Steam Deck    | Install and run the Flatpak bundle | SteamOS users running trainers alongside Steam games |

## What You Need

- The CrossHook Flatpak bundle from the [GitHub Releases page](https://github.com/yandy-r/crosshook/releases). Current releases publish Flatpak bundles only.
- A game installed through Steam with Proton, or a native Linux game.
- A trainer executable (FLiNG, WeMod standalone, or similar) for the game you want to modify.
- For **Steam App Launch** mode: the game's Steam App ID. CrossHook auto-populates this when it discovers your Steam libraries.
- For **Proton Run** mode: a configured Proton/WINE prefix path and the Proton runner you want to use.

## Install CrossHook

### Linux Desktop

1. Download the latest `.flatpak` bundle from the [GitHub Releases page](https://github.com/yandy-r/crosshook/releases).
2. Install the bundle:

   ```bash
   flatpak install --user --reinstall ./CrossHook_*.flatpak
   ```

3. Run CrossHook:

   ```bash
   flatpak run dev.crosshook.CrossHook
   ```

The Flatpak install also adds CrossHook to your desktop application launcher.

### Steam Deck

1. Switch to Desktop Mode.
2. Download the latest `.flatpak` bundle from the GitHub Releases page using the built-in browser.
3. Open a terminal (Konsole) and install the bundle:

   ```bash
   flatpak install --user --reinstall ~/Downloads/CrossHook_*.flatpak
   ```

4. Run CrossHook from Desktop Mode:

   ```bash
   flatpak run dev.crosshook.CrossHook
   ```

After installation, CrossHook is also available from the application launcher. The user-level Flatpak install survives SteamOS updates.

## Update CrossHook

Download the newer release bundle and reinstall it over the existing user install:

```bash
flatpak install --user --reinstall ./CrossHook_*.flatpak
flatpak run dev.crosshook.CrossHook
```

### Downgrading to v0.6.1 is untested

Going back from a 0.7.0 build (alpha, beta, release candidate or final) to v0.6.1 is not tested and not supported. No test reinstalls v0.6.1 over data that a 0.7.0 build has written. If you downgrade anyway, here is what v0.6.1's code is written to do; none of it has been checked by running it:

- **Metadata database.** 0.7.0 builds upgrade `metadata.db` past schema v28 (v30 today). v0.6.1 supports schema v28 at most, so it opens a newer database read-only and shows a banner saying the data was written by a newer CrossHook. Launch history, health and catalogs stay read-only until you update again.
- **Settings and profiles.** v0.6.1 keeps settings and profile keys it does not know and writes them back when it saves, so keys added in 0.7.0 should survive a save from v0.6.1.

To go back safely, copy your CrossHook config and data directories (see [Legacy Data Import](#legacy-data-import) for the Flatpak paths) before you update to 0.7.0.

## Legacy Data Import

If you used CrossHook during the AppImage era, the Flatpak imports existing host data from the **legacy/AppImage import source** (`~/.config/crosshook/` and `~/.local/share/crosshook/`) into the Flatpak sandbox on first launch. After import, live Flatpak config and metadata live under the sandbox tree (for example `~/.var/app/dev.crosshook.CrossHook/config/crosshook/` and `~/.var/app/dev.crosshook.CrossHook/data/crosshook/`). This is a one-way compatibility bridge for existing users, not ongoing dual-distribution support. Current releases publish Flatpak bundles only.

Wine prefixes stay on the host under `~/.local/share/crosshook/prefixes/` (legacy/AppImage import source and ongoing host location for Flatpak installs) because they can be very large and need to remain reachable by Proton/WINE tooling.

## First Launch

When CrossHook starts for the first time, it automatically discovers your Steam libraries and installed games. This includes:

- All Steam library folders (including secondary drives).
- Installed games and their App IDs from `appmanifest_*.acf` files.
- Available Proton versions (official and custom, such as GE-Proton).
- Compatdata paths for each game.

This auto-populate step means you typically do not need to enter any Steam paths manually. If CrossHook cannot find your Steam installation (for example, a non-standard install location or Flatpak Steam), you can configure the Steam root path in Settings.

## Create a Profile

Profiles save your game, trainer, and launch configuration so you can reuse the same setup with one click.

1. Select a game from the discovered library, or browse for a game executable manually.
2. Browse for the trainer executable you want to use with the game.
3. CrossHook auto-populates the Steam App ID, compatdata path, and Proton version for the selected game.
4. Choose a launch mode (see [Launch modes](#launch-modes) below).
5. Save the profile with a descriptive name.

Profiles are saved as TOML files. **Flatpak (current release):** `~/.var/app/dev.crosshook.CrossHook/config/crosshook/profiles/`. **Legacy/AppImage import source:** `~/.config/crosshook/profiles/` (imported into the sandbox on first Flatpak launch; not the live path after migration). When you use `Install Game`, CrossHook defaults the prefix under `~/.local/share/crosshook/prefixes/<slug>` on the host for both Flatpak and legacy installs (Flatpak does not relocate prefixes into the sandbox). It runs the installer through `proton run`, then opens the generated profile in a review modal. You can adjust the draft there and save it explicitly; once save succeeds, CrossHook opens the Profile tab with that new profile selected. Quitting CrossHook stops a running installer, game update, Run executable, prefix-dependency install, or Repair Prefix. Only one of those can use a given prefix at a time; a different prefix can run at the same time. You can edit saved profiles by hand if needed. A profile looks like this:

```toml
[game]
name = "Elden Ring"
executable_path = "/mnt/games/SteamLibrary/steamapps/common/ELDEN RING/Game/eldenring.exe"

[trainer]
path = "/home/user/trainers/EldenRing_FLiNG.exe"
type = "fling"
loading_mode = "source_directory"

[steam]
enabled = true
app_id = "1245620"
compatdata_path = "/mnt/games/SteamLibrary/steamapps/compatdata/1245620"
proton_path = "/mnt/games/SteamLibrary/steamapps/common/Proton 9.0-4/proton"

[launch]
method = "steam_applaunch"
```

When a profile uses `proton_run` or `steam_applaunch`, the Profile editor shows **Launch Optimizations** and **Command Arguments** in the launch configuration surface. Launch optimizations are curated env/wrapper toggles; command arguments are curated or custom argv tokens for the game executable. For **`proton_run`**, both apply when CrossHook builds `proton run` commands. For **`steam_applaunch`**, CrossHook does not write into Steam — use the **Steam launch options** panel to copy a one-line string (env vars and wrappers before `%command%`, game arguments after `%command%`) into Steam’s per-game Launch Options. Each visible optimization and catalog argument has an info tooltip. Saved profiles autosave both sections after a short debounce; new unsaved profiles show a save-first warning until you save once.

If the profile has a Steam App ID, the Profile editor also shows a **ProtonDB Guidance** card. It displays the exact ProtonDB tier (`platinum`, `gold`, `silver`, `bronze`, `borked`, and any future upstream labels), a freshness indicator, and normalized community suggestions. When CrossHook can safely normalize env-var tweaks, you can copy them or apply them into the profile’s custom env map; raw launch strings stay copy-only.

### Import from Steam

To create profiles for several installed Steam games at once, open the Library page and choose **Import from Steam** (next to **Add game**, or in the empty-library screen). CrossHook scans your Steam libraries and opens a review dialog.

- **What is detected**: installed Windows games from every Steam library folder, with each game's App ID, compatdata path, Proton version, and game executable when one can be identified. Each row shows `Executable detected` or `Executable needs selection`, and `Proton found` or `Proton not found`.
- **What is skipped**: apps that are not importable games are listed under **Skipped** with the reason: Steam tools and runtimes, native Linux games, games that are not fully installed, unreadable manifests, and duplicate installs.
- **Existing profiles are not duplicated**: games that already have a CrossHook profile are shown as `Already imported as <profile>`, cannot be selected, and are never overwritten.
- **Review before importing**: games without a profile are preselected. Use **Select all** and **Clear all**, then choose **Import N games**. A summary reports how many profiles were created, skipped, or failed.
- **Missing executable or Proton**: games with `Executable needs selection` or `Proton not found` are still imported. The gap appears in the profile's health (see [Health Dashboard](#health-dashboard)) until you open the profile and set the executable or Proton version.

If the dialog reports `No installed Steam games were found.`, expand **Diagnostics** to see what CrossHook checked. If no Steam installation was detected at all, set the Steam root path in Settings and try again; otherwise the library may simply contain no installed Windows games.

## Custom environment variables

In the Profile editor and in the **Profile Setup Wizard** (New Profile / Edit in Wizard on the Profiles page), **Custom Environment Variables** lets you add arbitrary `KEY=value` pairs that CrossHook applies when building launches.

**Precedence**

- For **Steam App Launch** and **Proton Run**, effective environment is built as: base/method and optimization-derived variables first, then your custom map. If the same key appears in both **Launch Optimizations** and **Custom Environment Variables**, the **custom** value wins.
- For **Native** launches, CrossHook starts from the host environment and applies your custom map on top (there are no launch optimizations in that mode).

Trainer-only Proton launches receive the same custom map, including through the Flatpak host boundary. Game-only command arguments and curated optimization wrappers remain game-only.

For multi-GPU systems, prefer a stable PCI selector over a numeric index. Verify the adapter with `DRI_PRIME=pci-0000_0a_00_0 glxinfo -B`; append `!` when Vulkan applications should see only that device. Replace the example PCI address with the target adapter reported by `lspci`.

**Steam App Launch:** CrossHook does not write into Steam. Custom variables are included in the **Steam launch options** copy/paste line (after optimization env assignments, before wrappers), consistent with [Dry run / preview mode](#dry-run--preview-mode).

**Reserved keys:** You cannot override runtime-managed variables through custom env. CrossHook leaves out `WINEPREFIX`, `STEAM_COMPAT_DATA_PATH`, `STEAM_COMPAT_CLIENT_INSTALL_PATH`, `LD_PRELOAD`, `PATH`, `HOME` and the other reserved keys (see [Custom environment variables](../features/steam-proton-trainer-launch.doc.md#custom-environment-variables)) and shows a warning, so prefix and Steam paths stay under CrossHook’s control. Exported trainer launchers leave them out too, except a custom `WINEPREFIX`, which they still export.

**Syntax rules:** Keys must be non-empty, must not contain `=`, and neither keys nor values may contain NUL bytes. Duplicate keys are avoided by the editor shape; invalid entries are surfaced in validation.

Standalone launcher export additionally requires shell-compatible names: a letter or underscore followed by letters, digits, or underscores.

**Troubleshooting:** If a variable does not appear to take effect, use dry run and check the environment list — entries sourced from the profile show as **Profile custom**. For Steam games, confirm you pasted an updated launch options line after changing custom vars. For more Steam-specific detail, see the [Steam / Proton feature guide](../features/steam-proton-trainer-launch.doc.md#custom-environment-variables).

## Command arguments

For **`proton_run`** and **`steam_applaunch`** profiles, **Command Arguments** lets you pass argv tokens to the **game** — not the trainer — using curated catalog toggles and ordered custom token rows.

**What they are**

- **Launch optimizations** set environment variables and optional wrappers (MangoHud, gamemode, and similar).
- **Command arguments** set switches such as `-dx11` or `+fps_max 60` that the game reads from its command line.

**Where tokens go**

- **`proton_run`:** CrossHook appends resolved tokens immediately after the game executable in built `proton waitforexitandrun` / `umu-run` commands.
- **`steam_applaunch`:** The **Steam launch options** preview places tokens after `%command%`. CrossHook does not write into Steam; copy the updated line into the game’s Launch Options after you change arguments.

**Persistence and scope**

- Selections are stored in profile TOML under `[launch.command_arguments]` as `enabled_argument_ids` and `custom_args`.
- Trainer launches do not inherit the profile’s game command arguments.
- **`native`** profiles do not support command arguments today.

**Troubleshooting:** Use dry run to confirm argument placement in the effective command or Steam line. For full behavior and TOML examples, see the [Steam / Proton feature guide](../features/steam-proton-trainer-launch.doc.md#command-arguments).

## Trainer prefix dependencies

Use **Trainer → Prefix dependencies** to declare Windows components required by a trainer, such as `dotnet48`, `vcrun2022`, or `corefonts`. After saving, open **Prefix Dependencies** in the profile to check and install missing verbs. CrossHook uses host Winetricks/Protontricks even when the application itself runs inside Flatpak. A dependency install uses the same per-prefix slot as Install Game, a game update, Run executable, and Repair Prefix: quitting CrossHook stops the running one, a second one on that prefix is refused until the first finishes, and a different prefix can run at the same time.

CrossHook resolves the effective physical `pfx`, snapshots its Windows compatibility version, and saves a repair journal before a dependency tool can change it. Aliases of the same prefix therefore share one repair state. CrossHook restores the captured version after either a successful or failed install. If CrossHook, Flatpak, or the computer stops first, the pending repair survives restart and appears as a non-skippable **Repair required** step before the next game or trainer launch from the UI.

Select **Repair Prefix** in the **Prefix Dependencies** panel to retry the repair. Each repair attempt is limited to 90 seconds, needs no network connection, and clears the journal only after CrossHook verifies the restored version. If journal cleanup fails, the prefix remains repair-required even though its version may already be restored. Explicit version verbs such as `win10` or `win11` remain intentional changes and do not create a repair journal. Dependency installation remains disabled while repair status is unknown, and CrossHook refuses to begin when it cannot save the journal. Protontricks requires a positive, nonzero decimal Steam App ID; CrossHook uses Winetricks instead when it is available.

## ProtonDB guidance

The **ProtonDB Guidance** card appears in the Profile editor whenever the profile has a meaningful Steam App ID. CrossHook keeps this feature advisory:

- Exact tiers are shown as ProtonDB reports them; CrossHook does not collapse them into the older `working` / `partial` labels.
- Cached results remain visible when ProtonDB is unavailable. The card marks those results as cached/stale instead of failing the form.
- If the game build changed recently, the card warns that the community guidance may lag the installed build.
- Only normalized env-var suggestions can be applied directly. Unsupported or raw launch strings remain copy-only so CrossHook never injects opaque remote commands into the launch pipeline.

## Launch a Game with a Trainer

CrossHook uses a two-step launch flow for Steam/Proton games:

1. **Launch the game.** Click the launch button. CrossHook starts the game through Steam (or Proton directly, depending on the mode). Wait for the game to reach the in-game menu.
2. **Launch the trainer.** Once the game is running, click the launch button again. CrossHook runs the trainer through Proton with a clean environment. By default it uses the trainer's current directory so stateful bundles keep one shared install, and you can switch a profile to `Copy into prefix` when a trainer needs staged files inside the target prefix.

If you used `Install Game` first, make sure you save the reviewed profile before launching. After a successful save, CrossHook switches you to the Profile tab with that profile selected.

The console view in CrossHook streams the runner output in real-time so you can see exactly what is happening at each step.

## Dry Run / Preview Mode

Before launching, you can preview exactly what commands CrossHook will execute. Use the dry run option to see the full command line, environment variables, and launch sequence without starting any processes. This is useful for debugging launch configurations or verifying that paths are correct. The environment list is merged the same way as a real launch (including [custom environment variables](#custom-environment-variables)), and shows which values come from **Profile custom** versus optimizations. When command arguments are configured, the preview shows them after the game executable for `proton_run` and after `%command%` in the Steam launch-options string for `steam_applaunch`; trainer-only previews omit game arguments, and launch optimizations and the MangoHud config environment, which the trainer does not get.

## Launch Modes

CrossHook supports three launch methods. The right choice depends on how your game is installed and run.

### Steam App Launch (`steam_applaunch`)

The default mode for games installed through Steam.

- CrossHook launches the game using `steam -applaunch <appid>`, which lets Steam handle DRM, the overlay, and the Proton runtime.
- The trainer is then launched separately against the same prefix using Proton directly.
- **Launch Optimizations** and **Command Arguments** are edited in CrossHook; for Steam-owned game launches you copy the generated **Steam launch options** line into Steam (CrossHook does not modify Steam automatically).
- The Trainer section lets you choose `Run from current directory` or `Copy into prefix`. The default source-directory mode is better for stateful trainers such as Aurora.
- Requires: Steam App ID, compatdata path, Proton path, Steam client install path. All of these are auto-populated by CrossHook's Steam discovery.

### Proton Run (`proton_run`)

For launching games and trainers directly through Proton without going through the Steam client.

- CrossHook launches the game (and trainer) using `proton run` against a specified WINE prefix.
- Trainers use the same per-profile loading mode as Steam launches: source-directory by default, optional copy-to-prefix for compatibility cases.
- Useful for non-Steam games that use a standalone Proton/WINE prefix, or when you need full control over the prefix path.
- Requires: a WINE/Proton prefix path and the Proton runner path.
- The `Install Game` flow uses the same direct Proton path, then opens a review modal for the generated profile before save. Saving the modal draft opens the Profile tab with the saved profile selected.
- **Launch Optimizations** and **Command Arguments** apply directly to CrossHook-built game commands in this mode (no Steam copy/paste step).

### Native (`native`)

For Linux-native executables that do not run under Proton or WINE.

- CrossHook launches the game executable directly on the host system.
- Does not support the two-step trainer workflow (trainers are Windows executables and need Proton).
- Useful for running native Linux games alongside other tools.

## External Launcher Export

CrossHook can generate standalone shell scripts and `.desktop` entries so you can launch a trainer without opening CrossHook.

1. Open a saved profile with a Steam-mode configuration.
2. Use the export function to generate launcher files.
3. CrossHook writes the generated files to:
   - `~/.local/share/crosshook/launchers/` (shell scripts)
   - `~/.local/share/applications/` (desktop entries)

The generated script sets the required Proton environment variables and follows the profile's trainer loading mode:

```bash
export STEAM_COMPAT_DATA_PATH='...'
export STEAM_COMPAT_CLIENT_INSTALL_PATH='...'
export WINEPREFIX="$STEAM_COMPAT_DATA_PATH/pfx"
exec "$PROTON" run "$TRAINER_HOST_PATH"
```

It also exports the profile's custom environment variables before Gamescope, UMU, or Proton starts. Because those values may be sensitive, CrossHook writes trainer scripts with owner-only `0700` permissions.

The `.desktop` entry runs the script with `/bin/bash`, making the trainer launchable from your desktop's application menu.

Start the game through Steam first, wait for the in-game menu, then run the exported launcher.

## Community Profiles

CrossHook supports community profile sharing through a taps system, similar to Homebrew taps. A tap is a Git repository containing shared game profiles.

- **Add a tap**: Provide the URL of a Git repository containing CrossHook profiles. CrossHook clones the repository locally.
- **Browse profiles**: View all profiles from your subscribed taps. Each profile includes the game name, trainer type, and recommended configuration.
- **Import a profile**: Copy a community profile into your local profile library. You can then customize it for your system (paths, Proton version, etc.). Importing never replaces an existing profile: if the name is already taken, the copy is saved as `<name>-2`, `<name>-3`, and so on, and the confirmation names the profile that was created.
- **Sync**: Pull the latest updates from all subscribed taps.

Community profiles are a convenient starting point, but you will still need to adjust paths to match your local system.

## Pinned Profiles

Pin your most-used profiles for quick access. Pinned profiles appear as a strip at the top of both the Profiles and Launch pages, letting you switch configurations with a single click. Pin and unpin profiles from the profile action bar.

## Health Dashboard

The Health Dashboard provides an overview of all your profiles' health. It shows:

- Health scores calculated from path validity, configuration completeness, and staleness indicators.
- Sortable metadata columns including last launched, launch count, and profile age.
- Trend analysis showing whether profile health is improving or degrading over time.

Access the Health Dashboard from the main navigation tabs.

## Diagnostic Export

If you run into issues, CrossHook can generate a diagnostic bundle containing system information, application state, and relevant logs. Use this when reporting bugs or troubleshooting launch problems. The export is available from the Settings panel.

Before writing the bundle, CrossHook removes credentials it can recognize: the SteamGridDB API key, usernames and passwords inside URLs (such as community tap URLs), and the values of custom environment variables whose names contain `TOKEN`, `SECRET`, `PASSWORD`, or `PASSWD`, or have `KEY` as a whole `_`-separated word (`API_KEY` and `KEY_FILE` are masked; `HOTKEY` and `SDL_KEYBOARD_GRAB` are not). Launch logs are included only when you own them and their log directory cannot be written by other users. Logs live in a per-user private directory (`$XDG_RUNTIME_DIR/crosshook/logs`, or `$XDG_RUNTIME_DIR/app/dev.crosshook.CrossHook/logs` under Flatpak, falling back to `$XDG_STATE_HOME/crosshook/logs`), and the bundle collects both the app's and the CLI's logs from those directories. Runtime-directory logs are cleared at logout, and old logs are pruned after 7 days or beyond the newest 200.

## Using the CLI

CrossHook includes a CLI binary (`crosshook`) for headless operation, scripting, and automation. The Flatpak bundle ships it; source builds build it too. Releases publish no separate CLI archive. All CLI commands support `--json` for machine-readable output and `--verbose` for diagnostic detail.

With the Flatpak, run the CLI through `flatpak run --command=crosshook`:

```bash
flatpak run --command=crosshook dev.crosshook.CrossHook status
flatpak run --command=crosshook dev.crosshook.CrossHook launch --profile elden-ring
```

A shell alias keeps the examples below short: `alias crosshook='flatpak run --command=crosshook dev.crosshook.CrossHook'`. The Flatpak CLI uses the same profiles, settings and metadata as the Flatpak app, and finds the bundled helper scripts itself, so it needs no `--scripts-dir`. Like the app, the first CLI run imports existing host data into the Flatpak. When you run the app with `CROSSHOOK_FLATPAK_HOST_XDG=1`, set it for the CLI too (`flatpak run --env=CROSSHOOK_FLATPAK_HOST_XDG=1 --command=crosshook …`), so both use the same data.

### Check system status

```bash
crosshook status
crosshook status --json
```

### Manage profiles

```bash
# List all saved profiles
crosshook profile list

# Import a legacy .profile file (named after the file; refuses to overwrite an existing profile of that name)
crosshook profile import --legacy-path ~/.config/crosshook-old/elden-ring.profile

# Export a profile as a portable community JSON file
crosshook profile export --profile elden-ring
crosshook profile export --profile elden-ring --output /tmp/elden-ring.json
```

### Steam discovery

```bash
# Scan for Steam installations, libraries, and Proton versions
crosshook steam discover

# Auto-populate Steam metadata from a game executable
crosshook steam auto-populate --game-path /mnt/games/SteamLibrary/steamapps/common/ELDEN\ RING/Game/eldenring.exe
```

### Launch a game

```bash
# Launch using a saved profile
crosshook launch --profile elden-ring

# Preview what would be launched without executing
crosshook launch --profile elden-ring --dry-run
crosshook launch --profile elden-ring --dry-run --json
```

For `steam_applaunch` profiles, `crosshook launch` waits for the Steam game to exit and for the profile's post-exit hooks to finish. The exit code still comes from the launch helper. If Steam never starts the game, the command waits up to ten minutes after a successful helper exit before running the hooks and returning.

For `steam_applaunch` profiles, release builds of the CLI outside the Flatpak need `--scripts-dir path/to/src/crosshook-native/runtime-helpers`. Debug builds find the source-tree helpers automatically. The helper scripts must be owned by you or root, and neither they nor their directory may be writable by others.

`crosshook launch` prints the launch output to stdout and warnings and diagnostics to stderr. It exits with the launched process's exit code, or `128 + signal` when a signal ended it; a launch that could not start exits with 4. A profile that does not exist exits with 3 (also for `crosshook profile export`); a profile that cannot be read or parsed exits with 1.

### Generate shell completions

```bash
# Generate completions for your shell (bash, zsh, fish, powershell)
crosshook completions zsh > ~/.zfunc/_crosshook
crosshook completions bash > /etc/bash_completion.d/crosshook
```

### Export diagnostics

```bash
crosshook diagnostics export
crosshook diagnostics export --redact-paths --output ~/crosshook-diag
```

Without `--output`, the bundle is saved in a private folder only you can read: `~/.local/state/crosshook/diagnostics` (`$XDG_STATE_HOME/crosshook/diagnostics`). Each bundle gets a new file name with a random suffix. The command prints the path.

## Troubleshooting

- **CrossHook does not discover my Steam games.** Verify that Steam is installed and that `~/.steam/root` or `~/.local/share/Steam` exists. For Flatpak Steam, CrossHook also checks `~/.var/app/com.valvesoftware.Steam/data/Steam`. If your install is somewhere else, set the Steam root path in Settings.
- **Auto-populate cannot find the Proton version.** CrossHook searches both official Proton installs and custom versions in `~/.steam/root/compatibilitytools.d/`. Make sure the Proton version you want is installed through Steam or placed in the correct directory.
- **The trainer opens but does not affect the game.** Confirm the game has reached the in-game menu before launching the trainer. Some trainers require a specific timing window.
- **Compatdata path does not exist.** The game must be launched through Steam at least once so that Steam creates its compatdata prefix. Launch the game normally from Steam, let it run briefly, then try again.
- **The trainer fails to start under Proton.** Test the same trainer manually with `proton run` outside CrossHook to confirm the Proton version supports that trainer. Some trainers only work with specific Proton or GE-Proton versions.
- **Exported launcher does not work.** Verify that all required fields (trainer path, Steam App ID, compatdata path, Proton path) were populated when you exported. Run the generated `.sh` script manually from a terminal to see error output.
- **Permission errors when attaching to a process.** Advanced features that use `ptrace` may be restricted by your kernel's `yama.ptrace_scope` setting. The primary trainer workflow (Proton run) is unaffected by this.
- **Health scores show "unknown" for a profile.** Launch the game at least once so CrossHook can record operational metadata. Health scores require at least one launch event to calculate.
- **Dry run output differs from actual launch.** The dry run captures the planned command at preview time. If you change profile fields after the preview, the actual launch will use the updated values.

## Related Guides

- [Steam / Proton trainer workflow](../features/steam-proton-trainer-launch.doc.md)
- [Profile duplication](../features/profile-duplication.doc.md)
- [Settings reference](../features/settings-reference.doc.md)
- [README](../../README.md)
