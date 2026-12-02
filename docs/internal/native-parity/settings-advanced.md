# Advanced Settings native parity

- **Native** — Settings → Advanced, at desktop and Deck widths
- **Tracking** — [YAN-893](https://linear.app/itcn/issue/YAN-893) and [GitHub #910](https://github.com/yandy-r/crosshook/issues/910)
- **Classic** — the Library umu refresh controls, the Runner preference, and the profile editor’s Runtime section. Background protection has no Classic display.

| Control | Classic contract | Native contract and coverage |
| --- | --- | --- |
| umu database refresh | `refresh_umu_database` downloads or validates the cached CSV and reports the result. | Both shells and bootstrap share `UmuService::refresh`. Advanced displays the active source, timestamp, and entry count. A pending or running startup refresh and a manual refresh disable the control. App and reducer tests cover deduplication and offline behavior. |
| GAMEID lookup | An opt-in setting for online store and codename resolution. | The existing TOML setting autosaves from Advanced. A focusable tooltip describes the lookup and local cache. |
| Clear the GAMEID lookup cache | `clear_umu_gameid_lookup_cache` deletes the stored lookup entries. | Advanced displays hit, miss, and error counts. The destructive confirmation carries those counts and the service compares them again in the delete transaction. App and GPUI tests cover deletion, Cancel, and stale counts. |
| Profile coverage | `check_umu_coverage` uses the cached CSV and returns found, missing, or unknown. | Users can check one profile or all profiles. The check uses Classic’s ID precedence and counts unknown separately. Missing profiles are listed by name. |
| Background protection | Bootstrap requests the Flatpak Background portal grant. | The app bus invalidates the status on initial completion and retry transitions. The indicator displays pending, granted, denied, unavailable, or not applicable. Fake holder tests check the status labels. |
| Request again | No Classic action. | One retry per process is offered after a failure. The app keeps any granted handle for its lifetime. |

The profile selector, clear confirmation, refresh, and optional retry use the Settings Content focus zone. The destructive confirmation starts on Cancel and supports Escape and keyboard activation. The background indicator exposes a named status, and refresh exposes a named progress indicator.

The resolver preference stays in TOML, GAMEID results stay in SQLite, and the CSV stays at its current location. No migration is required. Protection, coverage results, and in-flight UI state live in memory. Offline mode leaves cached coverage and cache maintenance available. An unavailable or read-only metadata store disables clearing.

On a Flatpak build, deny background permission under GNOME and KDE and verify the status, explanation, and retry. Verify the same screen on a native run shows Not applicable. Measure foreground stalls during a refresh with the native stall tracing enabled. The headless tests cover the app state and keyboard flow independently of the desktop portal.

- Headless confirmation and native status are exercised in [behavior.rs](../../../src/crosshook-native/crates/crosshook-ui/tests/behavior.rs).
- Fake holder rendering is exercised in [the native bridge tests](../../../src/crosshook-native/crates/crosshook-ui/src/bridge/runtime_services.rs).
- Live portal, controller, and latency checks are tracked in [YAN-2809](https://linear.app/itcn/issue/YAN-2809).
