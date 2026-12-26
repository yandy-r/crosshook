# Flatpak Packaging and CI Notes

This directory contains the committed Flatpak packaging assets for CrossHook:

- `dev.crosshook.CrossHook.yml`
- `dev.crosshook.CrossHook.desktop`
- `dev.crosshook.CrossHook.NativePreview.desktop`
- `dev.crosshook.CrossHook.metainfo.xml`
- `crosshook-native-shim.sh` (installed as `/app/bin/crosshook-native`; see [Binary layout](#binary-layout))

The manifest also consumes generated icon inputs staged by
[`scripts/build-flatpak.sh`](../../scripts/build-flatpak.sh):

- `assets/icon-128.png`
- `assets/icon-256.png`
- `assets/icon-512.png`

Those PNGs are generated from SVG sources by
[`scripts/generate-assets.sh`](../../scripts/generate-assets.sh). They remain
Flatpak packaging inputs for local builds and CI release staging.

The current runtime target is GNOME `50` (`org.gnome.Platform//50` and `org.gnome.Sdk//50`).

Releases publish a Flatpak bundle to GitHub Releases. Once the owner enables it, they also go
to CrossHook's signed Flatpak repository, which gives automatic updates and a beta channel (see
[Flatpak repository](#flatpak-repository-stable-and-beta)). The local Flatpak helper builds the
production Tauri release binary (staged as `crosshook-classic`) and the GNOME SDK-built native
binary, stages the Flatpak inputs and the `crosshook-native` shim,
and produces an installable bundle.

```bash
./scripts/build-flatpak.sh --rebuild --strict
flatpak install --user --reinstall ~/.local/share/crosshook/artifacts/CrossHook_amd64.flatpak
flatpak run dev.crosshook.CrossHook
```

For a one-command local update flow, use:

```bash
./scripts/build-flatpak.sh --rebuild --install --strict
flatpak run dev.crosshook.CrossHook
```

## Binary layout

The manifest's `command:` is the native UI. `/app/bin` holds:

| Binary              | What it is                                                                                             |
| ------------------- | ------------------------------------------------------------------------------------------------------ |
| `crosshook-ui`      | The native UI, built in the GNOME SDK. `flatpak run dev.crosshook.CrossHook` starts it.                |
| `crosshook-classic` | Classic (Tauri). The cargo target is still `crosshook-native`; staging renames it.                     |
| `crosshook-native`  | [`crosshook-native-shim.sh`](crosshook-native-shim.sh), a POSIX `sh` shim that `exec`s `crosshook-ui`. |
| `crosshook`         | The CLI: `flatpak run --command=crosshook dev.crosshook.CrossHook --help`.                             |

`crosshook-native` was the command before the native UI became the default. Flatpak writes
`--command=crosshook-native` into the exported desktop entry's `Exec`, and from there it reaches
Steam non-Steam shortcuts, pinned launchers and user scripts. The shim keeps all of them working
with no user action: it forwards argv unchanged (none, or whatever Steam or a launcher appends)
and, because it `exec`s, the exit status and signals too. `crosshook-ui` logs and ignores every
argument it does not use, Classic's `--route` included, so appended arguments never stop it
from starting. Only its own flags act: `-h`/`--help` prints usage, and `--renderer` without a
value is a usage error. `scripts/tests/crosshook-native-shim/test.sh` checks the shim in CI.

The game launchers CrossHook exports are standalone scripts that start Proton or umu directly,
never a CrossHook binary, so the layout does not affect them.

### Starting Classic

If the native UI does not start on a system, Classic is still installed:

```bash
flatpak run --command=crosshook-classic dev.crosshook.CrossHook
```

To make the existing launchers and Steam shortcuts (everything that runs `crosshook-native`)
start Classic, set the shim's escape hatch; any other value, or none, starts the native UI:

```bash
flatpak override --user --env=CROSSHOOK_SHIM_TARGET=classic dev.crosshook.CrossHook
# Back to the native UI
flatpak override --user --unset-env=CROSSHOOK_SHIM_TARGET dev.crosshook.CrossHook
```

`flatpak run dev.crosshook.CrossHook` and `--command=crosshook-ui` always start the native UI.
With the override set on an X11 session, the main menu entry's `StartupWMClass`
(`dev.crosshook.CrossHook`) no longer matches Classic's window class (`CrossHook`), so the window
may show its own taskbar icon; Wayland is unaffected.

## Desktop identity

The native UI uses `dev.crosshook.CrossHook` as its Wayland app ID and as both parts of its X11
`WM_CLASS` (gpui sets both from the app ID). Classic's X11 window class is `CrossHook`. The
shared instance lock permits one CrossHook interface at a time.

| Desktop entry                                   | Starts                                        | `StartupWMClass`          |
| ----------------------------------------------- | --------------------------------------------- | ------------------------- |
| `dev.crosshook.CrossHook.desktop`               | `crosshook-native`, the shim (native)         | `dev.crosshook.CrossHook` |
| `dev.crosshook.CrossHook.NativePreview.desktop` | `crosshook-ui`                                | `dev.crosshook.CrossHook` |
| `dev.crosshook.CrossHook.Classic.desktop`       | `crosshook-classic` (entry not installed yet) | `CrossHook`               |

The main entry keeps `Exec=crosshook-native` so its menu launches honour
`CROSSHOOK_SHIM_TARGET`. On Wayland every CrossHook window groups under the main entry's icon
through the shared app ID; on X11 the native window matches through `StartupWMClass`.

Validate the launcher templates locally with
`desktop-file-validate packaging/flatpak/*.desktop`. Pull request CI checks
every tracked desktop entry, including the launcher export fixtures.

## Build and run Native Preview

Install the Platform and SDK for the manifest's GNOME branch and the Rust extension for its Freedesktop base. GNOME 50 uses the `25.08` extension. Use Flatpak 1.16 or later for the manifest's input-device permission and flatpak-builder 1.4.8 or later for the bundled CLI check. The build also requires host `objdump` (binutils).

```sh
flatpak install --user flathub org.gnome.Platform//50 org.gnome.Sdk//50 \
  org.freedesktop.Sdk.Extension.rust-stable//25.08
./scripts/build-flatpak.sh --rebuild --strict --install
flatpak run --command=crosshook-ui dev.crosshook.CrossHook
flatpak run --command=crosshook dev.crosshook.CrossHook --help
```

Every bundle includes the native UI alongside Classic. The preview uses the manifest's GNOME branch, the native GNU target, and the SDK's Rust compiler. Cargo uses a separate SDK cache and can download locked dependencies on the first build. The SDK build optimizes for size, packs ELF relocations on x86_64, and retains the workspace's LTO and stripping settings.

Run `./scripts/build-native-preview-binary.sh` to build and stage `DIST_DIR/crosshook-ui-gnome-sdk` and the CLI, `DIST_DIR/crosshook-gnome-sdk`. The distinct filenames keep them separate from the host-built `DIST_DIR/crosshook-ui` and `crosshook`. The bundle installs the SDK artifacts as `/app/bin/crosshook-ui` and `/app/bin/crosshook`. The script runs `crosshook --version` inside the SDK, then compares each staged ELF's imported glibc symbol versions with the Platform's reported glibc version. A failed check aborts staging and leaves both earlier artifacts in place. Each checkout (the main one or a worktree) builds in its own SDK target directory, `CARGO_TARGET_DIR/gnome-sdk/<branch>/<arch>/checkouts/<key>/target`, where the key is a hash of the checkout path and `checkout-path` next to it names the checkout. So a build from another worktree cannot replace this checkout's binaries before they are staged. A lock serializes concurrent runs from one checkout, and staging stops unless Cargo's dep-info shows each binary was built from this checkout's sources. A first build in a new worktree compiles from scratch. Delete the directory of a removed worktree to reclaim its space, and the old shared `gnome-sdk/<branch>/<arch>/target` directory, which is no longer used. `./scripts/build-flatpak.sh` also runs `crosshook --version` in the finished build, before it writes the bundle.

To check another binary against your installed Platform:

```sh
./scripts/check-flatpak-glibc.sh ./crosshook-ui-host \
  "$(flatpak run --command=getconf org.gnome.Platform//50 GNU_LIBC_VERSION)"
```

### Rust workspace

The GNOME SDK build uses Rust 1.98.1, gpui-pre 0.3.14 and GPUI Kit 0.11.0.
The host workspace uses Rust 1.100.0, gpui-pre 0.3.15 and GPUI Kit 0.12.0.
The [workspace staging helper](native/workspace.py) applies the SDK's pins
and [lockfile](native/Cargo.lock) using symlinks to the checkout's source.
It needs Python 3.11 or later. CI builds the host workspace and the strict
Flatpak bundle, and `./scripts/check-rust-deps.sh` audits both lockfiles.

When a dependency shared by the two workspaces changes, update both locks:

```sh
sdk_workspace=$(mktemp -d)
python3 packaging/flatpak/native/workspace.py "$sdk_workspace"
cargo update --manifest-path "$sdk_workspace/src/crosshook-native/Cargo.toml" -p "$crate" --precise "$version"
cp "$sdk_workspace/src/crosshook-native/Cargo.lock" packaging/flatpak/native/Cargo.lock
rm -rf -- "$sdk_workspace"
./scripts/check-rust-deps.sh
```

`scripts/prepare-release.sh` updates both locks when it changes the CrossHook
version. When Flathub ships Rust 1.100 or later for the supported SDK, build and
verify the bundle with the host manifest and lockfile, then remove the staging
helper, SDK lockfile and temporary `crosshook_gpui_legacy` branches. Remove the
second lockfile from dependency checks and release prep. Keep the GNOME SDK
build, glibc verification and strict CI packaging check.

### Controller access

Flatpak 1.15.6 and later expose `/dev/input` through `--device=input`, subject
to host device permissions. On an older host or when device access is denied,
add the Native Preview launcher to Steam as a non-Steam game, enable Steam
Input, and choose a controller layout that sends keyboard keys. Map movement
to the arrow keys and actions to Enter and Escape.

### Accessibility access

Native Preview uses `--talk-name=org.a11y.Bus` to read `org.a11y.Status.IsEnabled` on the session bus. Flatpak supplies the separate AT-SPI connection through `AT_SPI_BUS_ADDRESS`, which Classic's GTK accessibility support also uses.

The author of [AccessKit #817](https://github.com/AccessKit/accesskit/pull/817) verified the named grant and closed the proposed automatic activation change. Revisit the grant if a future gpui pin can activate without the status service. [YAN-2672](https://linear.app/itcn/issue/YAN-2672) tracks the [Orca checklist](../../docs/internal/native-parity/a11y-orca.md) and the Native Preview tree check on GNOME Wayland.

## CI Build Flow (Phase 2)

Release automation is defined in `.github/workflows/release.yml`. Tags pushed to GitHub
`origin` trigger the workflow; `./scripts/prepare-release.sh --push` pushes the release branch and
tag to `origin`.

- `build-release-binary` first runs `scripts/check-release-versions.sh`, which fails on a tag
  outside `vX.Y.Z` / `vX.Y.Z-alpha.N` and unless all 8 Cargo manifests (the workspace and every
  member, `version.workspace = true` included) declare the tag's version
- `build-flatpak` builds Native Preview and the CLI inside the GNOME SDK, uploads the complete
  staging inputs, and builds the bundle with `flatpak/flatpak-github-actions/flatpak-builder@v6`
- CI validates metadata before building:
  - `desktop-file-validate packaging/flatpak/dev.crosshook.CrossHook{,.NativePreview}.desktop`
  - `appstreamcli validate packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml`
- The publish job renders the release notes with `scripts/render-release-notes.sh`, validates
  them with `scripts/validate-release-notes.sh`, and attaches the Flatpak bundle to the GitHub
  Release

### Final and pre-release tags

- A final tag (`vX.Y.Z`) publishes its `CHANGELOG.md` section and is marked as the latest
  release.
- A pre-release tag (`vX.Y.Z-alpha.N`, `-beta.N`, `-rc.N`) publishes as a GitHub **pre-release**
  that is never "latest" (`prerelease: contains(github.ref_name, '-')`, `make_latest` inverted).
  Its notes come from the commits since the previous release tag, rendered with git-cliff;
  `CHANGELOG.md` is not touched, because `.git-cliff.toml` ignores these tags and rolls their
  commits into the next stable section.
- `scripts/prepare-release.sh` cuts both kinds: it syncs the 8 manifests, adds the AppStream
  `<release>` entry (`type="development"` for a pre-release, `type="stable"` for a final release,
  written by `scripts/appstream-releases.py` from the same notes), validates, commits and tags.
- `scripts/tests/release-pipeline/run.sh` runs the whole pipeline on a scratch repository in CI
  (`./scripts/lint.sh --release` runs it locally; it needs `git-cliff` and `appstreamcli`).

The `<releases>` list of `dev.crosshook.CrossHook.metainfo.xml` follows the order
`appstreamcli validate` enforces, which is AppStream's version comparison: `0.7.0-alpha.1` sorts
as _newer_ than `0.7.0` (only `~` marks a pre-release), so the development entries of a version
sit above its final entry. Software centres hide `development` entries from users on a stable
version.

## GNOME Runtime Upgrade Path

When a new stable GNOME runtime is adopted, update all runtime-coupled locations in the same PR.

### Local prerequisites (clean machine)

The committed manifest [`dev.crosshook.CrossHook.yml`](dev.crosshook.CrossHook.yml) sets `runtime-version` (currently `50`). The local helper [`scripts/build-flatpak.sh`](../../scripts/build-flatpak.sh) defaults `CROSSHOOK_FLATPAK_RUNTIME_VERSION` to the same value (`50` unless overridden), and CI uses the matching `ghcr.io/flathub-infra/flatpak-github-actions:gnome-50` image. Install matching `org.gnome.Platform` and `org.gnome.Sdk` for that version before building.

**Packages / tools**

- **Required:** Flatpak 1.15.6 or newer and `flatpak-builder` (most distros pull `ostree` as a dependency of the Flatpak stack).
- **Required when generated icons are missing:** `rsvg-convert` (often in `librsvg2-bin` / `librsvg2-tools` / `librsvg`) so `scripts/generate-assets.sh` can produce `assets/icon-128.png`, `assets/icon-256.png`, and `assets/icon-512.png`.
- **Required for `./scripts/build-flatpak.sh --strict`:** `desktop-file-validate` (often in `desktop-file-utils`) and `appstreamcli` (often in `appstream` / `appstream-cli`, name varies by distro) and `python3`. The build validates the metainfo offline (`--no-net`) and checks its web and screenshot URLs with [`scripts/check-appstream-urls.py`](../../scripts/check-appstream-urls.py): a missing file fails the build, while a temporary outage of the host (HTTP 5xx, 429, timeouts) is retried and then only warned about.

**Flathub and GNOME runtime/SDK**

Ensure the Flathub remote exists and install the Platform and Sdk that match the manifest (replace `50` if you bump the runtime):

```bash
flatpak remote-add --user --if-not-exists flathub https://flathub.org/repo/flathub.flatpakrepo
flatpak install --user flathub org.gnome.Platform//50 org.gnome.Sdk//50 \
  org.freedesktop.Sdk.Extension.rust-stable//25.08
```

Alternatively, `npm run flatpak:setup` installs the native Tauri build dependencies (including GTK/WebKit development libraries), Flatpak tools, icon tools, and metadata validators for the detected Linux distribution, then builds and installs the bundle. It adds Flathub if missing and installs `org.gnome.Platform` and `org.gnome.Sdk` at version `${CROSSHOOK_FLATPAK_RUNTIME_VERSION:-50}` for the build architecture. Use `npm run flatpak:setup -- --yes` to accept package-manager prompts automatically. `./scripts/build-flatpak.sh --install-deps` performs the same dependency setup without installing the resulting application.

**Smoke test**

After a successful `./scripts/build-flatpak.sh --strict`, install and run the bundle using the commands in step 5 below.

1. **Manifest runtime**  
   Update `runtime-version` in `packaging/flatpak/dev.crosshook.CrossHook.yml`.
   Update the Rust extension branch in local setup and CI if the Freedesktop base changes.
2. **CI container image**  
   Update the release workflow container image tag (`ghcr.io/flathub-infra/flatpak-github-actions:gnome-<major>`) in `.github/workflows/release.yml`.
3. **Local build script default**  
   Keep `CROSSHOOK_FLATPAK_RUNTIME_VERSION` default in `scripts/build-flatpak.sh` aligned with the manifest.
4. **Revalidate packaging metadata**  
   Run:
   - `desktop-file-validate packaging/flatpak/dev.crosshook.CrossHook.desktop`
   - `appstreamcli validate packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml`
5. **Smoke test the upgraded runtime**  
   Build and install locally:
   - `./scripts/build-flatpak.sh --strict`
   - `flatpak install --user --reinstall <bundle-path>`
   - `flatpak run dev.crosshook.CrossHook`

## Runtime Drift Note

Older tracking text referenced GNOME runtime `48`. The source of truth is now runtime `50` in the committed manifest and CI container tag.

## Shared mode (advanced users)

By default, the Flatpak build uses **per-app data isolation** (data lives under
`~/.var/app/dev.crosshook.CrossHook/{config,cache,data}/`). On first launch, CrossHook
imports existing legacy AppImage-era host data from `~/.config/crosshook/` and
`~/.local/share/crosshook/` into the sandbox one-way. This preserves existing user
profiles and metadata during the move to Flatpak-only releases; it is not ongoing
dual-distribution support. See
[ADR-0004](../../docs/architecture/adr-0004-flatpak-per-app-isolation.md) for
details.

If you prefer the Flatpak to keep using the host XDG data directory instead of
the default per-app sandbox directory, opt in persistently:

```bash
flatpak override --user --env=CROSSHOOK_FLATPAK_HOST_XDG=1 dev.crosshook.CrossHook
```

This is **not** how Flathub-distributed installs behave by default, and it is
**not** documented on Flathub. Use at your own risk.

To revert to the default isolated mode:

```bash
flatpak override --user --unset-env=CROSSHOOK_FLATPAK_HOST_XDG dev.crosshook.CrossHook
```

## Flatpak repository (stable and beta)

CrossHook publishes to a GPG-signed Flatpak (OSTree) repository on GitHub Pages at
`https://yandy-r.github.io/crosshook` (set in [`ostree-repo.conf`](ostree-repo.conf)). It has two
branches of `dev.crosshook.CrossHook`:

- `stable`: every `vX.Y.Z` release;
- `beta`: pre-releases (`vX.Y.Z-alpha.N`, `-beta.N`, `-rc.N`).

Both branches share one data directory, `~/.var/app/dev.crosshook.CrossHook`, so switching or
rolling back keeps profiles and settings. A beta may migrate data forward; going back to stable
relies on CrossHook's forward-compatibility guards for the metadata schema and settings.

> The repository is not live until the owner finishes the
> [setup checklist](#owner-setup-checklist). Until then, install from the bundles on GitHub
> Releases.

### Installing

```bash
flatpak remote-add --if-not-exists crosshook https://yandy-r.github.io/crosshook/crosshook.flatpakrepo
flatpak install crosshook dev.crosshook.CrossHook//stable
```

Or open one of the per-branch install files in a software center:
`https://yandy-r.github.io/crosshook/crosshook-stable.flatpakref` or `crosshook-beta.flatpakref`.
The GNOME 50 runtime comes from Flathub: the `.flatpakref` files offer to add it (`RuntimeRepo`);
with `remote-add`, add Flathub first if it is missing
(`flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo`).
`flatpak update` then keeps CrossHook current. Updates are verified against the
CrossHook signing key that `crosshook.flatpakrepo` installs; an update that is unsigned, signed
by another key or tampered with is refused.

Offline, the installed version keeps working; `flatpak update` resumes when you are back online.

### Switching between stable and beta

Both branches can be installed side by side; `make-current` picks the one that `flatpak run`
and the desktop entry start:

```bash
flatpak install crosshook dev.crosshook.CrossHook//beta
flatpak make-current dev.crosshook.CrossHook beta

# Back to stable
flatpak make-current dev.crosshook.CrossHook stable
flatpak uninstall dev.crosshook.CrossHook//beta   # optional; never add --delete-data
```

### Migrating from a bundle install

Bundles from releases before the repository existed are installed on branch `master` and never
update. Move to the repository without losing data:

```bash
flatpak remote-add --if-not-exists crosshook https://yandy-r.github.io/crosshook/crosshook.flatpakrepo
flatpak install crosshook dev.crosshook.CrossHook//stable
flatpak make-current dev.crosshook.CrossHook stable
flatpak uninstall dev.crosshook.CrossHook//master
```

Add `--user` to every command if the bundle was installed with `--user`. `flatpak uninstall`
without `--delete-data` keeps `~/.var/app/dev.crosshook.CrossHook` (profiles, settings,
metadata database), and the new install uses the same directory. Check the result with
`flatpak list --app --columns=application,branch,origin`.

### Bundles

Bundles stay on GitHub Releases. Once the repository is live, each release's bundle is replaced
with one built with `--repo-url` and `--gpg-keys`: installing it adds a `crosshook-origin` remote
for the bundle's branch, so `flatpak update` keeps it current from the repository.

## Maintaining the Flatpak repository

Code: [`scripts/flatpak-repo.sh`](../../scripts/flatpak-repo.sh) (publishing),
[`.github/workflows/flatpak-repo.yml`](../../.github/workflows/flatpak-repo.yml) (CI),
[`ostree-repo.conf`](ostree-repo.conf) (URL, branches, prune depth, size budget), and the
templates [`crosshook.flatpakrepo.in`](crosshook.flatpakrepo.in) and
[`crosshook.flatpakref.in`](crosshook.flatpakref.in). The public key is committed as
`packaging/flatpak/crosshook.gpg` (binary `gpg --export`); the descriptors are rendered from it at
publish time, so the key lives in one file.

### Hosting

The site is deployed with GitHub Pages' **GitHub Actions** source (`actions/deploy-pages`) from
this repository: no `gh-pages` branch and no companion repository.

| Option                                    | Git storage per publish                                          | Clone impact                   | Extra credentials                                  |
| ----------------------------------------- | ---------------------------------------------------------------- | ------------------------------ | -------------------------------------------------- |
| `gh-pages` branch in this repo            | about 12 MB (new objects + regenerated deltas), never pruned     | every `git clone` downloads it | none                                               |
| Companion repo (`crosshook-flatpak-repo`) | same, isolated; needs periodic orphan force-pushes to stay small | none                           | a deploy key or PAT with write access in `release` |
| **Pages from an Actions artifact**        | **none: each deploy replaces the site**                          | **none**                       | **none (`pages: write` on the deploy job only)**   |

Measured by the rehearsal with the six newest release bundles (about 8 MB each, 45 MB in all):
nine `stable` publishes pruned to the six commits that prune depth 5 keeps, plus three `beta`
commits, with static deltas, take 38 MiB (34 MiB objects, 4 MiB deltas); the first six releases
alone, before pruning, took 59 MiB. At steady state (six commits per branch, 12 in all) the site
stays around 40–120 MiB, and below 400 MiB even if the app grows threefold: well inside the 1 GB
Pages limit. `SIZE_BUDGET_MB` (900) fails a publish before the limit, and a warning is logged
above 80%. Pages also has a soft 100 GB/month bandwidth limit
(roughly 12,000 fresh installs a month at today's size).

Each deploy replaces the whole Pages site of this repository, so the site serves only the
Flatpak repository (with a small `index.html`). A different host or a custom domain only changes
`SITE_URL`. It is baked into every user's
remote and every repo-linked bundle, so after the first publish move only with a redirect
(`flatpak build-update-repo --redirect-url`).

### How a publish works

The workflow runs after each successful **Release** run (tag push), or by hand (`workflow_dispatch`
from `main` with a tag). It is skipped unless the repository variable
`CROSSHOOK_FLATPAK_REPO_ENABLED` is `true`, and never runs on pull requests.

1. **resolve** maps the tag to a branch (`vX.Y.Z` to `stable`, `vX.Y.Z-*` to `beta`; a manual
   branch choice must agree), and checks that the tag's commit is on `main` and that the Release
   run built it.
2. **build** (no secrets) runs `flatpak-builder` on the release's staged Flatpak inputs and uploads
   the finished build directory. The inputs are the Release run's `flatpak-staging-assets`
   artifact, kept for 7 days, so a manual publish must run within 7 days of its Release run.
3. **sign** (protected `release` environment, the only job that sees the key) runs
   `scripts/flatpak-repo.sh publish`: it mirrors the live repository and verifies every commit and
   the summary against the committed public key, adds the new key's signature to every kept commit
   when keys change, refuses a version that is not newer than the branch's current one (unless
   `allow_downgrade`), runs `flatpak build-export --gpg-sign`, then
   `flatpak build-update-repo --generate-static-deltas --prune --prune-depth=5 --gpg-sign`, builds
   the repo-linked bundle, renders the descriptors, re-verifies the new site's commit and summary signatures with the public key
   alone and enforces the size budget.
4. **deploy** publishes the site to Pages (`github-pages` environment).
5. **verify-live** waits (up to 20 minutes) until the Pages CDN serves the new branch head and
   summary.
6. **attach-bundle** replaces the release's bundle with the repo-linked one.

Publishes are serialized (`concurrency: flatpak-repo`); each one rebuilds the site from the live
one, so the live repository is the only state. Because a run holds the lock until `verify-live`
sees its own publish, the next publish never mirrors a stale CDN copy. Runs that will not publish
use their own concurrency group, so they cannot evict a queued publish. GitHub keeps only one
_pending_ run per group, though: if a third release is tagged while one publish runs and another
waits, the waiting one is cancelled. Re-run it by hand (`workflow_dispatch` with its tag) after
the newer one finishes; the downgrade guard then needs `allow_downgrade` only if the cancelled
version is older on the same branch. A `.flatpakref` is
published for each branch that has a commit. The first publish needs `history: bootstrap`; it
is refused once a repository is live, and an ordinary publish is refused when none is.

Rehearse locally (Docker; a throwaway key that never leaves the container's work directory):

```bash
scripts/tests/flatpak-repo/run.sh            # downloads the six newest release bundles
scripts/tests/flatpak-repo/run.sh --bundles DIR
```

It publishes real release bundles to `stable` and `beta` over loopback HTTP, then checks the
signed install, branch switching, updates, the repo-linked bundle, bundle migration, rejection of
tampered objects and deltas, unsigned and other-key commits, downgrades, key rotation, revocation
and `--reset`, and reports the repository size.

The `main`-only checks live in the workflow file, which anyone who can push a branch can edit and
dispatch. The security boundary is the `release` environment (required reviewer, `main` only),
the `github-pages` environment's branch policy, and tag protection; the checklist below sets them.

### Signing key

Generate the key **offline** (an air-gapped machine or a live USB session), with a passphrase:

```bash
export GNUPGHOME="$(mktemp -d)"
gpg --quick-gen-key 'CrossHook Flatpak repository' rsa4096 sign 3y
FPR="$(gpg --with-colons --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }')"
gpg --export "$FPR" > crosshook.gpg                                   # commit as packaging/flatpak/crosshook.gpg
gpg --armor --export-secret-keys "$FPR" > crosshook-secret.asc        # GitHub secret, then destroy
cp "$GNUPGHOME/openpgp-revocs.d/$FPR.rev" crosshook-revocation.rev   # keep offline
```

Keep an offline backup of `$GNUPGHOME` and the revocation certificate (encrypted, two places).
The CI secrets are `CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY` (the armored secret key) and
`CROSSHOOK_FLATPAK_GPG_PASSPHRASE`, both in the protected `release` environment. The publisher
refuses a `crosshook.gpg` that contains secret key material, a secret that does not match the
committed public key, and a wrong passphrase.

### Rotating the key

Rotate before the key expires (extending the expiry offline with `gpg --quick-set-expire` and
re-exporting `crosshook.gpg` also works):

1. Generate the new key offline as above, **with the same passphrase**.
2. Commit `crosshook.gpg` with both public keys (`gpg --export OLD NEW`), and set
   `CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY` to both secret keys
   (`gpg --armor --export-secret-keys OLD NEW`). The next publish signs with both and adds the new
   key's signature to every kept commit; the new `.flatpakrepo` carries both keys.
3. Announce the new fingerprint in the release notes. Existing users import it once:
   `curl -fsSLo crosshook.gpg https://yandy-r.github.io/crosshook/crosshook.gpg && flatpak remote-modify --gpg-import=crosshook.gpg crosshook`
   (check the fingerprint with `gpg --show-keys crosshook.gpg`).
4. After at least one release cycle, commit `crosshook.gpg` and the secret with the new key only.
   Users who never imported the new key stop getting updates until they do.

### Revoking a compromised key

1. Generate a replacement key offline.
2. Import the old key's revocation certificate (remove the leading `:` from its `-----BEGIN`
   line), then commit `crosshook.gpg` holding the replacement key and the revoked old key
   (`gpg --export NEW OLD`), and set the secret to the replacement key only.
3. Run the workflow by hand with `history: reset`: it discards the live history (signed by the
   revoked key, so possibly tampered with) and publishes the current release as a new history.
   An ordinary publish is refused because the history no longer verifies.
4. Tell users to import the new keyring (the command in step 3 of rotation). It adds the
   replacement key and the revocation, after which anything signed only by the revoked key is
   refused. The reset run also replaces the current release's bundle with one carrying the new key.

### Owner setup checklist

1. Generate the signing key offline and commit `packaging/flatpak/crosshook.gpg`
   ([Signing key](#signing-key)).
2. Create the `release` environment (Settings → Environments): required reviewer, deployment
   branches limited to `main`, secrets `CROSSHOOK_FLATPAK_GPG_PRIVATE_KEY` and
   `CROSSHOOK_FLATPAK_GPG_PASSPHRASE`.
3. Settings → Pages → Source: **GitHub Actions**. Limit the `github-pages` environment to `main`.
4. Protect release tags: a tag ruleset for `v*` that restricts creation, update and deletion to
   maintainers.
5. Make sure the metadata schema and settings forward-compatibility guards (M1-10, M1-11) have
   shipped before the first `beta` publish.
6. Set the repository variable `CROSSHOOK_FLATPAK_REPO_ENABLED=true`.
7. Run **Flatpak repo** by hand on `main` with the latest stable tag and `history: bootstrap`;
   later releases publish automatically.
8. On a clean VM and a Steam Deck: install from `crosshook.flatpakrepo`, update, switch branches,
   and migrate a bundle install (sections above).
