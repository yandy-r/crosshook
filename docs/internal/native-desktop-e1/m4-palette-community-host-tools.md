# M4 desktop checks for the palette, Community, and Host Tools

The checks ran on 2026-12-05 for crosshook v0.7.0-beta.1. The baseline was `a70825e01b95562fbb6a5da2eedc98334ced99eb` on g7 (Omarchy 4.5.0, Arch Linux). `./scripts/build-flatpak.sh --rebuild --strict` built the bundle deployed as Flatpak commit `fa710c6c2e331bcd83ce7cdf4c943fb906209c4ca14b366b72eb38b620836e09`, SHA-256 `5429a851df669b9e60206e8e4b7346c41e7e46086fb632938618ce8b0a1e1c8c`.

Flatpak 1.18.4 ran the installed `crosshook-ui` command on `org.gnome.Platform//50` in a private GNOME Shell 51.1 Wayland session with the GNOME portal backend. The 1920×1080 virtual monitor rendered through Vulkan on the NVIDIA RTX 5070 Laptop GPU. The session used its own HOME, XDG directories, D-Bus, and Flatpak installation. Keyboard and pointer input came through Mutter's RemoteDesktop API. Orca 51.1 provided speech output and AT-SPI recorded focus and dialog state. No tools were installed on the host for this run.

## Palette and notifications

[YAN-3073](https://linear.app/itcn/issue/YAN-3073) · [GitHub #1264](https://github.com/yandy-r/crosshook/issues/1264)

- **Keyboard shortcuts, filtering and execution passed.** `Ctrl+K` and `Super+K` focused `Search commands`. Typing `hlth` and pressing Enter opened Health and focused `Re-check All`. Orca announced “Command palette dialog”, “Search commands entry” and “Go to Health”.
- **F2 and layered Escape passed.** With the `Celeste Native` fixture card selected, F2 opened `Rename Profile` and focused `New Name`. Opening the palette above it with `Ctrl+K` or `Super+K` focused `Search commands`. The first Escape returned focus to `New Name` with the rename dialog still open. The second closed Rename and restored the original Library focus. The Ctrl+K run restored focus to the selected fixture card.
- **Migration and speech passed, with a count label fix.** The legacy HOME contained a profile, settings, sentinels in `media` and `launchers`, and sentinels in each of the five skipped subtrees. The sandbox contained both copied TOML files and both included sentinels. None of the skipped sentinels appeared. The baseline toast called one imported configuration directory one imported file. The regression test now checks that the label describes folders. One migration announcement was recorded while startup notices refreshed and navigations ran. The toast did not recur on the next launch. Orca recorded “Imported legacy CrossHook data”. [YAN-3261](https://linear.app/itcn/issue/YAN-3261) · [GitHub #1276](https://github.com/yandy-r/crosshook/issues/1276)
- **Reduced motion passed.** With `WAYLAND_DEBUG=1`, three Ctrl+K/Escape cycles on the idle Library produced 5, 4, and 4 main `wl_surface.commit()` calls on open and 1, 1, and 1 on close with `reduced_motion = "reduced"`. With `"full"`, the same actions produced 11, 12, and 12 on open and 3, 3, and 3 on close. The counts include normal input and window commits.
- **Newer-schema banner passed.** After backing up the disposable `metadata.db`, `sqlite3 metadata.db 'PRAGMA user_version=999; PRAGMA user_version;'` returned `999`. On restart, the Library displayed schema 999, supported schema 30, and a read-only warning. Bootstrap logged `NewerSchema { found: 999, supported: 30 }` and skipped optional metadata writes.
- **Background grant failed on the baseline.** D-Bus recorded `RequestBackground` followed in 7 ms by response `0` with `background=true`. CrossHook stayed Pending for 60 seconds, then displayed Denied. The same immediate grant was observed on restart. [YAN-3253](https://linear.app/itcn/issue/YAN-3253) · [GitHub #1268](https://github.com/yandy-r/crosshook/issues/1268)
- **Pending hardware.** Steam Deck banner dismissal, controller A/B/D-pad/bumpers, and return to the prior zone with a physical controller remain unchecked.

### Recheck with the fixes

The fixed bundle used `c3f1a04d0a18fd4ab77856dd94c144e3232a0c7e`. `./scripts/build-flatpak.sh --skip-build --strict` rebuilt Native Preview and reused the Classic binary built with the Background portal fix. The deployed Flatpak commit was `7fd364b5a4f3e6f32a4bed51b29b9bcc61799b3fc9db077ac7c1b083598bf506`, SHA-256 `dfad30c447cd54c652afafdc3adfde6dc2fdefddd2e46d9cffb0db87a9475ae3`.

- **Background grant passed.** With the GNOME Background interface exposed on the private session bus, the portal returned response `0` and `background=true` in 3.3 ms. The app logged `background portal: grant confirmed; watchdog protection active`. Both Library and Host Tools exposed `Background protection: Granted` through AT-SPI. The regression test `receives_grant_emitted_before_request_reply` timed out before the fix and passed after it under `dbus-run-session`.
- **Migration count label passed.** A fresh sandbox displayed `Configuration folders imported: 1. Data folders imported: 2. Data folders skipped: 5.` The notification test `migration_shows_all_counts_once_and_ignores_empty_reports` failed on the old label and passed after the correction.

## Community

[YAN-3034](https://linear.app/itcn/issue/YAN-3034) · [GitHub #1265](https://github.com/yandy-r/crosshook/issues/1265)

- **Save portal and overwrite passed.** Browse → Export profile → Palette Check sent `FileChooser.SaveFile` with `current_name=palette-check.json`. Saving into the private HOME wrote a 950-byte JSON file. `jq` read `schema_version: 1`, `metadata.game_name: "Celeste Native"` and `profile.launch.method: "native"`. Selecting the same destination again opened “Replace When Saving?” before the portal returned success.
- **Sync and the offline transition passed for a configured local Git tap.** Fresh Browse showed zero subscriptions and disabled Sync taps. The tested build ships no default subscription. A disposable repository on `main` contained two `community-profile.json` fixtures. With Offline Mode off, Sync taps reported “Sync complete” and Browse showed “2 of 2 profiles loaded”. `SELECT COUNT(*) FROM community_profiles;` returned `2`. After setting `offline_mode = true` in the sandbox's settings and re-entering Browse, both rows remained, with “Cached profiles · Results may be stale” and “Sync is disabled in Offline Mode”. Setting it back to `false` and reopening Browse made Sync taps interactive again. A remote default-tap sync was unavailable in this build.
- **Pending hardware.** The Steam Deck controller-only five-step import, B dismissal and reopen at Details, LB/RB containment, and Library visibility after that controller import remain unchecked.

## Host Tools

[YAN-3035](https://linear.app/itcn/issue/YAN-3035) · [GitHub #1016](https://github.com/yandy-r/crosshook/issues/1016)

- **Missing tools and install guidance passed.** The private Flatpak session helper ran with a writable overlay over `/usr/bin`, where `command -v gamescope` and `command -v mangohud` both returned 1. Host Tools showed both inventory cards as Optional missing. Each card's Guidance showed its Arch command. After each Copy command, `wl-paste --no-newline` returned the matching `sudo pacman -S gamescope` or `sudo pacman -S mangohud` string.
- **Refresh after installing Gamescope into the overlay passed.** `install -m 755` copied the existing Arch Gamescope executable into the helper's private `/usr/bin`. The input and restored executable hashes matched. Refresh checks changed Gamescope to Available and removed the “Gamescope is missing” readiness banner. MangoHud stayed missing.
- **Open docs portal passed.** The Gamescope card sent `org.freedesktop.portal.OpenURI.OpenURI` with `https://github.com/ValveSoftware/gamescope`. The private registered HTTP(S) handler logged the same URL. The handler was a recorder for this check.
- **Pending hardware.** Spatial D-pad navigation through cards and capability tiles, A on Guidance/Details/Copy, and B to go back with a physical controller remain unchecked.
