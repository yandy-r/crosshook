# Dependency policy

Rules for adding, upgrading and auditing Rust dependencies in the native
workspace (`src/crosshook-native/`). The machine-checked part lives in
[`src/crosshook-native/deny.toml`](../../src/crosshook-native/deny.toml) and runs
in [`.github/workflows/deps.yml`](../../.github/workflows/deps.yml).

```bash
cargo install --locked cargo-deny@0.20.2   # once
./scripts/check-rust-deps.sh               # host and GNOME SDK lockfiles
```

## What `cargo deny check` enforces

| Check      | Rule                                                                                                                                                                                                                                                                                                                                           |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| advisories | Any RustSec vulnerability, unsound or yanked crate fails. An unmaintained crate fails when a workspace crate depends on it directly. Every `ignore` entry needs a reason and an exit condition.                                                                                                                                                |
| licenses   | Allowed: MIT, Apache-2.0 (also `WITH LLVM-exception`), BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, CC0-1.0, BSL-1.0, OFL-1.1 (fonts). Anything else, MPL-2.0 included, needs a per-crate exception with a comment saying why.                                                                                                          |
| bans       | `gtk`, `gtk-sys`, `gdk`, `gdk-sys`, `glib`, `glib-sys`, `gobject-sys`, `gio`, `gio-sys`, `webkit2gtk`, `webkit2gtk-sys` and `rfd` may only be depended on by the Tauri/Classic stack listed in each entry's `wrappers`. A new path from `crosshook-core`, `crosshook-app`, `crosshook-view-model`, `crosshook-cli` or a native UI crate fails. |
| sources    | crates.io only. Git dependencies must be listed in `allow-git`.                                                                                                                                                                                                                                                                                |

### Audit scope

`[graph] targets` limits every check to Linux: `x86_64-unknown-linux-gnu` (the
released target) and `aarch64-unknown-linux-gnu` (audited ahead of any ARM
build). Crates reached only on other targets (Windows, macOS, wasm32, Android)
are not audited, because CrossHook never builds for them. cargo-deny also treats
custom cfgs such as `cfg(fuzzing)` as false, so fuzzing-only crates are skipped on
Linux too; re-check that when upgrading cargo-deny. Add a triple before shipping
on any other target, including a change to `TARGET_TRIPLE` in
`.github/workflows/release.yml`. Maintainer-approved for YAN-2481. The change made
the `webpki-root-certs` exception unmatched (it is reached through
`rustls-platform-verifier` only on non-Linux targets), so it was removed; a future
Linux path to it fails the licence check instead of passing silently.

The gtk3/glib bans exist because of GitHub #26 (glib 0.18 advisory), which only
closes when `src-tauri` is removed. Until then the bans keep the advisory confined
to the Classic shell. `wrappers` only checks direct parents, so a crate that
reaches glib through an allowed intermediate (for example `pango`) passes
cargo-deny. [`scripts/check-app-deps.sh`](../../scripts/check-app-deps.sh) closes
that gap: it walks the full tree of `crosshook-core`, `crosshook-app`,
`crosshook-view-model` and `crosshook-cli` and rejects the whole gtk3 stack. Add
each new native UI crate to its `CHECKS`. `rfd` is banned outside `tauri-plugin-dialog` because it
links gtk3 directly and Cargo unifies its features, so a native crate cannot use
it without gtk3 while Tauri does. Native file dialogs go through
xdg-desktop-portal (`ashpd`). When `src-tauri` is removed, drop the `wrappers`
entries and turn the bans into plain denies.

Every zbus in the workspace must use its non-Tokio backend and never enable
`tokio`: `default-rt` (zruntime) for zbus 6, which `crosshook-core` and
`crosshook-app` use, and `async-io` for zbus 5, still pulled by `ashpd`,
`accesskit_unix`, `atspi`, `notify-rust` and `oo7`. Cargo unifies zbus features
per binary, and a `tokio`-backed zbus 5 panics in every zbus user that runs on
a non-Tokio thread (native UI toolkits, `ashpd`, `accesskit_unix`).
`scripts/check-app-deps.sh` enforces it per zbus version with all workspace
features enabled (YAN-2475, ADR-0002 § Negative). zbus 6 replaced `zvariant`
(`zbus::Variant`, `zbus::OwnedObjectPath`, ...); no workspace crate depends on
`zvariant` directly, so its unmaintained advisory (RUSTSEC-2026-0370) needs no
`deny.toml` ignore while it is only transitive (`unmaintained = "workspace"`).

## MSRV

`rust-version` in the host's `[workspace.package]` is the host MSRV and matches the toolchain
pinned in [`rust-toolchain.toml`](../../rust-toolchain.toml). Bump them in one PR,
together with every pinned `toolchain:` in `.github/workflows/` (`lint.yml`,
`deps.yml`). Workflows that ask for `stable` pick up
`rust-toolchain.toml` instead. The MSRV must
stay at or above the MSRV of the pinned UI toolkit revision. The temporary
[GNOME SDK workspace](../../packaging/flatpak/README.md#rust-workspace) has its own
MSRV and lockfile because it builds with the Flathub Rust extension.

## Adding a dependency

Before adding a crate, the PR description answers:

1. **Why:** what it does that the standard library or an existing dependency
   cannot. Check `cargo tree` for something already in the graph first.
2. **Cost:** how many new crates it adds (`cargo tree -e normal` before and after),
   its license, and whether it is maintained (recent releases, open RustSec
   advisories).
3. **Placement:** which crate takes it. `crosshook-view-model` takes no tokio, I/O
   or UI toolkit (`scripts/check-app-deps.sh`), and `crosshook-app` takes no UI
   toolkit.

`cargo deny check` must pass. A new license or source exception goes into
`deny.toml` in the same PR, with a reason.

## UI toolkit pins

gpui (`gpui-pre`) and GPUI Kit come from crates.io with exact `=` pins on every
family member. Host pins are in `[workspace.dependencies]` and the GNOME SDK
overrides only the toolkit, the matching AccessKit consumer and the MSRV.
[ADR-0006](../architecture/adr-0006-native-ui-framework.md#pinned-versions-and-upgrade-policy)
owns the pins and the upgrade policy:

- Move the lockfile only with `cargo update -p <crate> --precise <version>`.
- Bump at most once per milestone, in a dedicated `build(deps): …` PR that re-runs
  the M0-06 smoke matrix and `cargo deny`, and re-syncs the vendored `gpui_tokio`.
- A release never moves to new toolkit pins without a bench run on them.
- `allow-git` stays empty unless ADR-0006's exit plan moves to a git pin; that PR
  adds the upstream URL.

## Transitive version caps

A transitive crate with an upstream regression is held back with a version range on a
direct (dev-)dependency, which caps it in the one workspace lockfile for every crate
(Classic and the CLI included), not with `[patch.crates-io]` or a git source. Each cap
names its issue and ships with a test that fails on the bad release, so lifting the
cap is a version bump plus a green test.

| Crate      | Cap             | Declared in                         | Why                                                                                                                                                                   | Test                                       |
| ---------- | --------------- | ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------ |
| `blocking` | `>=1.6.2, <1.7` | `crosshook-ui` `[dev-dependencies]` | 1.7.0 keeps idle pool threads alive, each waking every 500 ms (YAN-2836, GitHub #961, upstream smol-rs/blocking#83). Lift once a release with the upstream fix ships. | `crosshook-ui/tests/idle_blocking_pool.rs` |

## Patched crates

A crate that needs a code fix upstream has not shipped is vendored under `third-party/` and
replaced through `[patch.crates-io]` in `src/crosshook-native/Cargo.toml`. This is for code
changes only. A version problem gets a cap (above) instead. Each patch keeps the upstream
release's version and licence. Its `README` names the upstream source, the tracking issue,
what changed and when to remove the patch.

| Crate                                    | Directory                  | Why                                                                                                                                                                      |
| ---------------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `cosmic-text` 0.19.0 (MIT or Apache-2.0) | `third-party/cosmic-text/` | Takes the nearest weight of a script-fallback family before any other family, so SemiBold CJK draws in Noto Sans CJK, not Noto Serif CJK (YAN-3085, GitHub #1120).       |
| `gilrs`, `gilrs-core`                    | `third-party/gilrs/`       | Linux readiness and device reconciliation for the controller reader (GitHub #1066).                                                                                      |
| `xim-ctext` 0.3.0 (MIT)                  | `third-party/xim-ctext/`   | Decodes all COMPOUND_TEXT an XIM server sends; upstream's error made zed-xim panic on ibus Korean, Chinese and accented-Latin preedit under X11 (YAN-876, GitHub #1073). |

## Bundled assets

`cargo deny` checks crate licences only. Third-party files embedded in a binary
(icons, fonts) follow the same allow-list in `deny.toml` and are recorded in
three places: the asset's source directory README, a licence text in
`packaging/licenses/` (installed by the Flatpak to
`/app/share/licenses/dev.crosshook.CrossHook/`), and the parity map that lists them.

| Asset                                                      | Licence                                | Recorded in                                                                |
| ---------------------------------------------------------- | -------------------------------------- | -------------------------------------------------------------------------- |
| Lucide 1.43.0 icons (`crosshook-widgets/assets/icons/`)    | ISC, and MIT for Feather-derived icons | `packaging/licenses/Lucide-ISC.txt`                                        |
| Kenney Input Prompts 1.5A controller glyphs (same folder)  | CC0-1.0                                | `packaging/licenses/Kenney-Input-Prompts-CC0.txt`                          |
| Inter 4.1, subset (`crosshook-widgets/assets/fonts/`)      | OFL-1.1, no Reserved Font Name         | [Font README][embedded-fonts]; `packaging/licenses/Inter-OFL.txt`          |
| JetBrains Mono 2.304, subset (same folder)                 | OFL-1.1, no Reserved Font Name         | [Font README][embedded-fonts]; `packaging/licenses/JetBrains-Mono-OFL.txt` |
| SDL_GameControllerDB `cbdb3678…`, embedded by gilrs 0.11.2 | Zlib                                   | `packaging/licenses/SDL_GameControllerDB-Zlib.txt`                         |

gilrs's build script filters the database for the current target. Record its full
revision and keep the notice verbatim when gilrs is updated.

[embedded-fonts]: ../../src/crosshook-native/crates/crosshook-widgets/assets/fonts/README.md

Lucide SVGs are copied from the pinned `gpui-kit-assets` crate by
`scripts/gen-widget-icons.sh --sync`, so they move with the GPUI Kit pin.
`scripts/gen-widget-icons.sh --check-pin` (Rust lint job) byte-compares every
committed copy with the pin, so a hand-edited SVG fails CI.

## Review cadence

- **Every manifest or lockfile change:** the `deps.yml` workflow runs `cargo deny check`.
- **Weekly:** `deps.yml` runs on a schedule to catch newly published advisories.
  Fix a new advisory with `cargo update -p <crate>` where a compatible fix exists.
  Otherwise add an `ignore` entry with a reason and file a follow-up issue.
- **Yearly (January):** set `unmaintained = "all"` locally, review every
  transitive unmaintained crate, and re-check that each `ignore` and license
  exception is still needed. Exceptions marked pre-staged in `deny.toml` stay
  until the crate they wait for lands.

## gpui adoption audit (YAN-2481)

Historical record of ADR-0006 condition C1, run 2026-11-29. After `crosshook-ui`
lands, CI's `cargo deny` on the real graph supersedes it.

**Graph.** An isolated copy of `spike/gpui` at `6c822ca7` (the branch itself was
not changed), checked against this `deny.toml` with cargo-deny 0.20.2 and Rust
1.95.0. The spike crate no longer exists on `main`; to reproduce, check out
`6c822ca7` and in its `crates/crosshook-ui-spike-gpui/Cargo.toml` change every
`=0.3.8` to `=0.3.14` and every `=0.7.1` to `=0.11.0`, and change `lru = "0.16"`
to `lru = "0.19"`. Replace its `src/crosshook-native/deny.toml` with the one
from `main` (the commit's own copy lacks the enum-iterator 0BSD exceptions the
audit used). Then, from `src/crosshook-native/`, run
`cargo update -p gpui-pre -p gpui-kit -p lru` and
`cargo deny --locked check`. Cargo resolves `wgpu` 30.0.1.

| Finding                                 | Edge                                                       | In the Linux graph | Resolution                                             |
| --------------------------------------- | ---------------------------------------------------------- | ------------------ | ------------------------------------------------------ |
| `lru 0.16.4`, RUSTSEC-2026-0253         | direct dependency of the UI crate                          | yes                | `lru` >= 0.18.2 (fixed version); 0.19 verified         |
| `cbindgen 0.28.0`, MPL-2.0              | build dependency of `gpui-pre-apple` (macOS/iOS)           | no                 | Audit scope (Linux targets)                            |
| `dwrote 0.11.5`, MPL-2.0                | `zed-font-kit` on Windows (DirectWrite)                    | no                 | Audit scope (Linux targets)                            |
| `libfuzzer-sys 0.4.13`, NCSA            | `rav1e` under `cfg(fuzzing)` (`image` → `ravif` → `rav1e`) | no                 | Audit scope (custom cfg evaluated false by cargo-deny) |
| `enum-iterator` 2.3.0 + `-derive`, 0BSD | `gpui-component` (GPUI Kit)                                | yes                | Per-crate 0BSD exceptions                              |

**Result.** `advisories ok, bans ok, licenses ok, sources ok`, with no warnings, on
that graph. On `main` the same, plus two `license-exception-not-encountered`
warnings for the pre-staged enum-iterator exceptions; cargo-deny does not fail on
warnings. On the same copy, `cargo build --locked -p crosshook-ui-spike-gpui`
(debug) compiled and linked with the default Linux features (`wayland`, `x11`,
`font-kit`).

**Audited graph vs shipped graph.** The audit adds crates that do not ship: every
feature of the workspace crates (`all-features = true`) and dev-dependencies. It
leaves out crates reached only on non-Linux targets or under custom cfgs. For the
Linux release it is a superset of what ships. The graph was the spike's, not the
final `crosshook-ui` graph (which adds `crosshook-widgets` and the re-vendored
`gpui_tokio`), so the M1-13 PR must re-run `cargo deny --locked check` on its own
graph. The two enum-iterator warnings disappearing there is part of that check.
