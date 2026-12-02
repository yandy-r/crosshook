# Screen-reader checkpoint for v0.7.0-alpha.2 (M2-14)

[YAN-867](https://linear.app/itcn/issue/YAN-867) is the accessibility entry gate for **crosshook v0.7.0-alpha.2**. This note records the first run (2026-12-01): Orca on GNOME Wayland over the M2 screens of `crosshook-ui`, a keyboard-only pass, and what is still missing. It also records the [re-check after #882](#re-check-after-882-2026-12-02) (2026-12-02). **The gate does not pass yet**: one High issue is open ([YAN-2803](https://linear.app/itcn/issue/YAN-2803), the console log), the CI role and name audit does not exist, and the KDE, Deck and full keyboard passes are still to do.

## Environment

- E1, Arch Linux, host glibc 2.44, 2026-12-01.
- GNOME Shell 51.1 and Mutter 51.1 from the Arch repositories, run headless (`--virtual-monitor 1360x900`) in a private D-Bus session beside the Hyprland desktop. Orca 51.1, AT-SPI 2.62.1, `xdg-desktop-portal` 1.22.1 with `xdg-desktop-portal-gnome` 51.0.
- `crosshook-ui` from the Flatpak bundle built at `258ebc91` (`./scripts/build-flatpak.sh --native-preview --rebuild --strict --install`, into a separate `FLATPAK_USER_DIR`), on `org.gnome.Platform//50`. `gpui-pre` 0.3.14.
- The profile editor is not mounted in the shipped app yet ([YAN-2782](https://linear.app/itcn/issue/YAN-2782)), so it was checked through its gallery entry point, `crosshook-ui --gallery=profile-editor:<profile>`, on a host build of the same commit.
- Two profiles were seeded: `hades-ii` (`proton_run`, missing Proton) and `native-tool` (`native`, `/usr/bin/true`).
- Keys were sent through Mutter's RemoteDesktop API, so Orca and the app saw normal keyboard input. Orca's speech came from its debug log and node state from AT-SPI. The gallery checklist results are in [`a11y-orca.md`](a11y-orca.md).

## Results

| Area           | Check                                       | Result  | Notes                                                                                                                                                                                                                                                                  |
| -------------- | ------------------------------------------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Shell          | Window and sidebar                          | Pass    | "CrossHook"; every page tab by name ("Library page tab" … "Settings page tab"); "Collapse sidebar button".                                                                                                                                                             |
| Shell          | Skip link                                   | Pass    | First Tab stop: "Skip to main content link".                                                                                                                                                                                                                           |
| Shell          | Route change announced through the heading  | Fail    | Enter on a page tab changes the page and its `heading` is in the tree, but nothing is spoken. High: [YAN-2784](https://linear.app/itcn/issue/YAN-2784) ([#845](https://github.com/yandy-r/crosshook/issues/845)).                                                      |
| Shell          | Controller legend                           | Not run | Needs a controller session (Deck).                                                                                                                                                                                                                                     |
| Library        | Search                                      | Partial | Named "Search games", but the field is spoken twice and each typed character is echoed twice (nested `entry`). Medium: [YAN-2785](https://linear.app/itcn/issue/YAN-2785) ([#846](https://github.com/yandy-r/crosshook/issues/846)).                                   |
| Library        | Sort, filter and view chips                 | Pass    | Toggle buttons with their state: "Recent toggle button pressed", "Favorites toggle button not pressed", "Grid view toggle button pressed".                                                                                                                             |
| Library        | Cards (grid and list)                       | Fail    | Only "Games" is spoken: the grid has no item nodes, so games cannot be identified or acted on. High: [YAN-2783](https://linear.app/itcn/issue/YAN-2783) ([#844](https://github.com/yandy-r/crosshook/issues/844)).                                                     |
| Library        | Context menu                                | Partial | Menu key opens it with focus on the first item; items are spoken ("Launch", "Open details", "Favorite", "Rename"). The menu itself is named "Menu". Low: [YAN-2788](https://linear.app/itcn/issue/YAN-2788) ([#849](https://github.com/yandy-r/crosshook/issues/849)). |
| Library        | Inspector                                   | Pass    | "Launch Hades II", "Edit profile", "Add favorite"/"Remove favorite" buttons; "Inspector width slider".                                                                                                                                                                 |
| Library        | Context rail chart text alternative         | Not run | The context rail appears only on ultrawide layouts.                                                                                                                                                                                                                    |
| Profile editor | Sections and field labels                   | Partial | Toolbar "Profile actions" with named buttons; tabs Identity, Runtime, Trainer, Media; fields labelled (Profile Name, Game Name, Game Path). The tab list is unnamed (YAN-2788) and every field has the duplicate entry (YAN-2785).                                     |
| Profile editor | Autosave chip live region                   | Pass    | Editing Game Name: "Saving profile...", then "Profile saved", polite, focus kept.                                                                                                                                                                                      |
| Profile editor | Error announcements                         | Not run | No validation error could be triggered from the fields available in this build.                                                                                                                                                                                        |
| Profile editor | Delete modal                                | Partial | `alert 'Delete Profile'`, modal, description spoken, Cancel focused first, Tab trapped. Escape returns focus to the Identity tab, not Delete. Medium: [YAN-2787](https://linear.app/itcn/issue/YAN-2787) ([#848](https://github.com/yandy-r/crosshook/issues/848)).    |
| Profile editor | Rename modal (from the Library)             | Pass    | "Rename Profile dialog", modal, "New Name entry hades-ii", Tab trapped between the entry and Cancel (Rename disabled until the name changes). After Rename: "Renamed to ‘hades-2’" (polite), focus back on the grid, Undo offered.                                     |
| Profile editor | Duplicate modal                             | Not run |                                                                                                                                                                                                                                                                        |
| Launch         | Pipeline status announcements               | Partial | Launching is announced politely ("Game: Running. …"), but the whole pipeline summary is also spoken at startup and when opening a game's details. Low: [YAN-2789](https://linear.app/itcn/issue/YAN-2789) ([#850](https://github.com/yandy-r/crosshook/issues/850)).   |
| Launch         | Warnings list, dependency gate modal        | Not run | The fixture with a missing Proton launched without showing the gate; a fixture that triggers it is needed.                                                                                                                                                             |
| Launch         | Console                                     | Not run | The console status bar ("Game exited (0)") is not in the accessibility tree; the drawer was not opened. Its log view has the flat-review gap from the gallery ([YAN-2786](https://linear.app/itcn/issue/YAN-2786)).                                                    |
| Launch         | Diagnostic and preview modals, trainer tail | Not run |                                                                                                                                                                                                                                                                        |

## Keyboard-only pass

Run on the same GNOME session with keys only:

| Flow     | Result  | Notes                                                                                                                               |
| -------- | ------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Create   | Blocked | "Add game" and "Import from Steam" are disabled ("not ported yet") and skipped by Tab.                                              |
| Edit     | Blocked | "Edit profile" opens the game's Profiles tab, which still shows a placeholder ([YAN-2782](https://linear.app/itcn/issue/YAN-2782)). |
| Rename   | Pass    | Grid, Menu key, Rename, type the new name, Tab to Rename, Enter. The profile file was renamed.                                      |
| Favorite | Pass    | Menu key, Favorite. The inspector then offers "Remove favorite"; nothing is announced.                                              |
| Launch   | Pass    | Menu key, Launch on "Native Tool": the run succeeded and Recent launches shows it.                                                  |

## Live-region policy

What was observed matches the policy: autosave and launch progress are polite, the gallery's assertive message is spoken, and the log is not a live region. The full mapping from Classic's `aria-live` sites to native announcements is not written yet.

## Re-check after #882 (2026-12-02)

[#882](https://github.com/yandy-r/crosshook/pull/882) fixed YAN-2783 to YAN-2789. This run repeats its Orca re-check steps on the same GNOME setup, with Orca's speech taken from its debug log. Text evidence: [`a11y-orca/e1-gnome-2026-12-02.txt`](a11y-orca/e1-gnome-2026-12-02.txt).

- **Build:** a host release build of `crosshook-ui` at `6f0123a3` (`main`), as #882's steps ask, not the Flatpak bundle. The 2026-12-01 gallery runs gave the same results in and out of the sandbox.
- **Profile editor:** it is now mounted in Hero Detail's Profiles tab (YAN-2782), so it was checked in the app itself, not the gallery.
- **Display:** run 1 used a 1360x900 virtual monitor. Run 2 used 1920x1200, because the console is a drawer only at 1440 px and wider; below that it is the status bar.
- **Harness artefact:** in this nested session Orca processes every injected key press twice. Key echo therefore repeats each typed letter, while `text-changed:insert` fires once. The "each typed character is echoed twice" part of YAN-2785 was this artefact. The duplicate entry node was real.

| #882 step | Issue    | Result  | What Orca said                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------- | -------- | ------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1         | YAN-2783 | Pass    | Grid: "Hades II, not selected", then Right "Native Tool" and Left "Hades II" (`selected` in AT-SPI). List: "Games List with 2 items", then Down/Up speak each game. Down on a one-row grid leaves the grid for the "Name" sort chip.                                                                                                                                                                                                           |
| 2         | YAN-2783 | Pass    | Each item has the buttons "Favorite <game>", "View details for <game>", "Launch <game>" and "Edit <game>"; Orca reads the first two when the item gets focus.                                                                                                                                                                                                                                                                                  |
| 3         | YAN-2784 | Pass    | Settings tab, Enter: "Settings", focus stays on the tab. Library: "Library". Enter on a card: "Hades II". Escape: "Library", focus back on the card.                                                                                                                                                                                                                                                                                           |
| 4         | YAN-2785 | Partial | The editor's fields are one entry each, spoken once ("Game Name entry Hades II"). The Library search still nests `entry 'Search games'` around `entry 'Search games...'` and is spoken twice: it builds its own `Focusable`. Medium: [YAN-2804](https://linear.app/itcn/issue/YAN-2804) ([#898](https://github.com/yandy-r/crosshook/issues/898)).                                                                                             |
| 5         | YAN-2786 | Fail    | Log rows now have real bounds, but the window root still reports (-1, -1, -1, -1). Orca intersects every node with it, treats all as off-screen, and flat review says only "CrossHook" (the gpui gap, [YAN-906](https://linear.app/itcn/issue/YAN-906)). The focused log ("Game output") also says nothing on Down/Up/End. High: [YAN-2803](https://linear.app/itcn/issue/YAN-2803) ([#900](https://github.com/yandy-r/crosshook/issues/900)). |
| 6         | YAN-2787 | Fail    | In Hero's Profiles tab, Escape or Cancel on "alert Delete Profile" moves focus to "Go back button", not Delete. #882's fix targets the editor's own toolbar. Medium: [YAN-2805](https://linear.app/itcn/issue/YAN-2805) ([#899](https://github.com/yandy-r/crosshook/issues/899)).                                                                                                                                                             |
| 7         | YAN-2788 | Pass    | Menu key: "Hades II actions menu", "Launch". The editor's tab list is `page tab list 'Profile sections'`.                                                                                                                                                                                                                                                                                                                                      |
| 8         | YAN-2789 | Pass    | Nothing spoken at cold start or when opening a game. Launch Game: "Game: Running. Trainer: Not configured. Launch: Not configured.", then "Launch: Running."; on exit, "Trainer: Not configured. Launch: Not configured." (only steps that are not ready are listed). No log lines spoken.                                                                                                                                                     |

New findings in this run:

- **Launch focus:** pressing Launch Game moves focus to the header's "Go back" button. Medium: [YAN-2806](https://linear.app/itcn/issue/YAN-2806) ([#901](https://github.com/yandy-r/crosshook/issues/901)).
- **Names and states:** Hero's tab list has no name, and the console's level filter radios all read "not selected" while All is active. Low: [YAN-2807](https://linear.app/itcn/issue/YAN-2807) ([#902](https://github.com/yandy-r/crosshook/issues/902)).

Checklist rows that change:

- **Shell › Route change** and **Library › Cards:** now Pass.
- **Library › Context menu:** now Pass.
- **Library › Search:** still Partial ([YAN-2804](https://linear.app/itcn/issue/YAN-2804)).
- **Profile editor › Sections and field labels:** now Pass.
- **Profile editor › Delete modal:** still Partial ([YAN-2805](https://linear.app/itcn/issue/YAN-2805)).
- **Launch › Pipeline status announcements:** now Pass.
- **Launch › Console:** now Fail ([YAN-2803](https://linear.app/itcn/issue/YAN-2803)): it is focusable and does not flood announcements, but Orca cannot read its lines.

## Still to do for YAN-867

- Fix [YAN-2803](https://linear.app/itcn/issue/YAN-2803) (High) and the Medium and Low follow-ups above, then rerun the Library search, Delete modal and Console rows.
- The automated role and name audit in CI does not exist. `crosshook-widgets`' recorder (`a11y::snapshot`) is public behind `test-support` since #882, but no audit walks every M2 screen in `lint.yml` yet.
- Needs Yandy: Orca on KDE Plasma, and the controller pass on the Deck ([YAN-2493](https://linear.app/itcn/issue/YAN-2493)).
- The rows marked Not run (Duplicate modal, error announcements, warnings and dependency gate, diagnostic and preview modals, trainer tail, context rail).
- The keyboard-only create flow, once Add game lands.
- The Classic `aria-live` mapping.

## Persistence

None. Accessibility trees and announcements are runtime-only.
