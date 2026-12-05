# CrossHook CLI real-game verification on g7

[YAN-2698](https://linear.app/itcn/issue/YAN-2698/testcli-verify-crosshook-launch-with-real-games) · [GitHub #1197](https://github.com/yandy-r/crosshook/issues/1197)

## Setup

December 5, 2026, on g7 (E1), Omarchy with Hyprland 0.56.2, AMD RX 9070 XT and NVIDIA RTX 5070 Laptop GPU. Both builds came from source revision `616ea81b`, which declares CrossHook version `0.6.1`. The Linear issue tracks this verification toward `v0.7.0-alpha.2`.

The runs used isolated CrossHook settings and metadata. Direct Proton and umu used copies of Steam's compatdata directories. Steam launches used the installed Steam copy of METAL GEAR SOLID V: THE PHANTOM PAIN (MGSV, app 287700). The trainer configured in the matrix was the FLiNG God of War Ragnarök v1.0 Plus 26 Trainer. The CLI starts the game only.

Proton Experimental `experimental-11.0-20261203b-x86_64`, GE-Proton 11-15, and umu-launcher 1.4.4 with Steam Runtime 4 `4.0.20261110.268882` were used.

The host CLI came from `cargo build --locked --release --manifest-path src/crosshook-native/Cargo.toml -p crosshook-cli -p crosshook-ui`. Host Steam rows passed `--scripts-dir src/crosshook-native/runtime-helpers` because the binary ran from Cargo's target directory. Each invocation used `launch --profile yan2698-<host|flat>-<native|proton|steam>[-trainer]`.

`./scripts/build-flatpak.sh --rebuild --strict` produced bundle SHA-256 `dc6a65e2f2fc1c23df72c32dbb1f4aadb1aed93d00d04748881c36d29bb9ba77` and deployed commit `dae5199e16924d25567695a2f4650ba211e89787b7c4a682a4a44bf91d28acfc`. Flatpak 1.18.4 ran it on `org.gnome.Platform//50`, with a separate installation, launcher home and per-app data tree. The test filesystem grants gave the sandbox access to that tree and the existing Steam client paths. `flatpak run --command=crosshook dev.crosshook.CrossHook` used the bundled CLI and helpers.

## Host matrix

CrossHook CLI `0.6.1` built from `616ea81b`.

| Launch method     | Profile                                        | Observation                                                                                                                                                |
| ----------------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `native`          | GNOME Mines 50.0                               | The Mines window mapped in Hyprland; the CLI exited 0 on close.                                                                                            |
| `native`          | GNOME Mines with trainer configured            | The Mines window mapped; the CLI exited 0 on close and no trainer process was observed.                                                                    |
| `proton_run`      | MGSV with direct Proton                        | The MGSV window mapped in 10.71 s. Proton returned 1 after `SIGTERM` to the game. The CLI propagated the status in 0.11 s.                                 |
| `proton_run`      | MGSV with direct Proton and trainer configured | The MGSV window mapped in 4.28 s and no trainer process was observed. The CLI propagated Proton's exit 1 in 0.21 s after `SIGTERM` to the game.            |
| `steam_applaunch` | MGSV                                           | The MGSV window mapped in 34.87 s. The helper logged `Detected process: mgsvtpp.exe after startup delay`, skipped the trainer and returned 0.              |
| `steam_applaunch` | MGSV with trainer configured                   | The MGSV window mapped in 14.48 s. No trainer process was observed. The helper logged `Game-only mode requested; skipping trainer launch.` and returned 0. |

The Steam runs used the real Steam client. The backed-up MGSV prefix registries were restored and their SHA-256 hashes matched the originals.

## Flatpak matrix

CrossHook Flatpak built from `616ea81b`. The bundled Native Preview opened before the launch rows, and the installed CLI reported `crosshook 0.6.1`. Dry runs selected the expected launch methods and resolved the host X11 display under Hyprland without a socket override. With `CROSSHOOK_FLATPAK_HOST_XDG=1`, `profile list` showed the isolated host profiles.

| Launch method     | Profile                                        | Observation                                                                                                                                                                                                      |
| ----------------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `native`          | GNOME Mines 50.0                               | The Mines window mapped from the sandbox. The CLI exited 0 on close.                                                                                                                                             |
| `native`          | GNOME Mines with trainer configured            | The Mines window mapped, no trainer process was observed, and the CLI exited 0 on close.                                                                                                                         |
| `proton_run`      | MGSV with direct Proton                        | The MGSV window mapped. After `SIGTERM` to the game, Proton returned 1 and the CLI propagated the status in 0.16 s.                                                                                              |
| `proton_run`      | MGSV with direct Proton and trainer configured | The MGSV window mapped and no trainer process was observed. After `SIGTERM` to the game, the CLI propagated Proton's exit 1 in 0.16 s.                                                                           |
| `steam_applaunch` | MGSV                                           | The MGSV window mapped in 7.60 s. The helper detected `mgsvtpp.exe` and returned 0 while the game was still open.                                                                                                |
| `steam_applaunch` | MGSV with trainer configured                   | The MGSV window mapped in 7.19 s. No trainer process was observed. The helper detected `mgsvtpp.exe`, logged `Game-only mode requested; skipping trainer launch.`, and returned 0 while the game was still open. |

## Steam App ID and compatdata re-checks

`crosshook launch --profile yan2698-host-gowr-auto-ge --dry-run --json` selected GE-Proton's `proton waitforexitandrun .../GoWR.exe`. The decision named Steam app 2322010 and `gamefixes-steam/2322010`. It listed `SteamAppId`, `SteamGameId`, and `STEAM_COMPAT_APP_ID` as 2322010. `GAMEID` was absent. The `gowr-direct` preview also listed the three Steam variables as 2322010. The explicit `gowr-umu-ge` preview selected `/usr/bin/umu-run` with `GAMEID=umu-2322010`, and `mgsv-auto` selected umu with `GAMEID=umu-287700`.

| Host CLI profile               | Observed result                                                                                                                                                                                                              |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `yan2698-host-gowr-auto-ge`    | God of War Ragnarök mapped its game window. The Proton log recorded `SteamGameId: 2322010`. Protonfixes logged `Using main stage global protonfix for UNKNOWN (2322010)`. The CLI reported 1 after `SIGTERM` to the game.    |
| `yan2698-host-gowr-direct`     | Valve Proton Experimental started `GoWR.exe` and reached the known `PSPC Error: SDK Initialization` dialog. The Proton log recorded `SteamGameId: 2322010`. The CLI reported 1 after `SIGTERM` to the game, with no exit 53. |
| `yan2698-host-gowr-auto-valve` | umu and Valve Proton Experimental reached the same SDK dialog. The Proton log recorded `SteamGameId: 2322010`. The CLI reported 1 after `SIGTERM` to the game, with no exit 53.                                              |

The God of War Ragnarök copy had no nested `pfx` link or umu state files after these runs. The new top-level files within `pfx` were the Wine service registries `userlocalservice.reg`, `userlocalsystem.reg`, and `usernetworkservice.reg`.

In Native Preview I opened `yan2698-host-gowr-auto-ge` in Launch options and used **Launch Game**, then **Launch Trainer**. The trainer opened its own FLiNG window. The live wrapper command was `<GE-Proton>/proton run <FLiNG trainer.exe>`, and its environment showed `SteamAppId=2322010`, `SteamGameId=2322010`, and the copied Wine prefix. The real Steam prefix registry hashes matched before and after the trainer run.

`crosshook launch --profile yan2698-host-mgsv-auto` mapped the MGSV window through umu with Proton Experimental. The CLI propagated Proton's exit 1 in 0.26 s after `SIGTERM` to the game. A before-and-after listing of the copied `compatdata/287700/pfx` matched, including the absence of a `pfx -> .` link and nested umu files. The launch log contained no `Upgrading prefix from None`.

## Process lifecycle

`crosshook launch --profile yan2698-host-gamescope` mapped the MGSV window under Gamescope at 1920×1080. After `SIGTERM` to the game, the CLI exited **0** in 0.41 s. The run's Gamescope and `winedevice.exe` processes were gone at CLI exit. No `mangoapp` process was observed.

`crosshook launch --profile yan2698-host-witcher` started The Witcher 3's `REDprelauncher.exe` at 8.46 s, then `REDlauncher.exe` at 8.70 s. The original launcher process had exited by the next sample. The CLI stayed running while the REDlauncher window was open and exited 0 at 107.70 s, within 1.6 s of the last sample that saw the window. The REDlauncher stayed on its **Starting** state after Play and did not open `witcher3.exe` during this run. The December 2 run recorded in Linear reached `witcher3.exe` and exited 0 after Wine shut down.

## CLI and GUI coexistence

Classic was open on `yan2698-host-gui-version`, with an empty History tab, while `crosshook launch --profile yan2698-host-gui-version --scripts-dir src/crosshook-native/runtime-helpers` opened MGSV. The CLI returned 0 while the game was still running. After reopening the profile and visiting History in the same Classic process, Recent launches listed **Succeeded** for the `steam_applaunch` run. The original view had stayed empty.

The shared metadata database recorded `steam_applaunch / succeeded / 0` and a new version snapshot for app 287700, build 24176213, with a trainer hash. Native Preview showed **Current game build 24176213** and **Recorded game build 24176213** in Trainer → Version. Its status was **Untracked**.
