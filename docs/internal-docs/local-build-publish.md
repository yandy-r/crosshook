# Local Build And Publish

This document captures the local build and publish workflow for CrossHook Native
(Rust + Tauri v2 + React/TypeScript). Flatpak is the supported distribution
artifact; the Tauri release binary is an internal packaging input.

## Prerequisites

- Rust toolchain (stable)
- Node.js 24.22.1+ and npm (CI pins 24.22.1; Node.js 20 is end of life)
- Linux build dependencies: GTK3, WebKit2GTK 4.1, libsoup3, OpenSSL, patchelf
- Flatpak packaging tools: `flatpak`, `flatpak-builder`, `desktop-file-utils`,
  `appstreamcli`, and `rsvg-convert`

Install release-binary prerequisites:

```bash
./scripts/install-native-build-deps.sh --yes
```

Install Flatpak packaging prerequisites and the GNOME runtime:

```bash
./scripts/build-flatpak.sh --install-deps
```

## Development

Start the Tauri dev server with hot-reload:

```bash
./scripts/dev-native.sh
```

For browser-only frontend work, run:

```bash
./scripts/dev-native.sh --browser
```

Browser dev mode uses local IPC mocks. Production bundle validation rejects mock
code before release assets are staged.

## Release Binary

Build the production Classic binary used by Flatpak packaging and the host native UI binary:

```bash
./scripts/build-release-binary.sh
```

The helper embeds the production frontend in `DIST_DIR/crosshook-native` and
stages the host native UI as `DIST_DIR/crosshook-ui`. It also stages the
runtime helper scripts (`steam-launch-helper.sh`,
`steam-host-trainer-runner.sh` and the `steam-helper-common.sh` library they
source) into `DIST_DIR` next to the binaries, mode
0755, and fails if one is missing or fails the runtime helper trust check.
Pass `--only-tauri` for Classic or `--only-native` for the native UI. By
default, outputs go to XDG locations.
Use `./scripts/build-release-binary.sh --print-paths` to inspect the resolved
`DIST_DIR` and `CARGO_TARGET_DIR`.

Common overrides:

| Goal                   | Example                                                                                 |
| ---------------------- | --------------------------------------------------------------------------------------- |
| Repo-local output      | `DIST_DIR="$PWD/dist" ./scripts/build-release-binary.sh`                                |
| Workspace cargo target | `CARGO_TARGET_DIR="$PWD/src/crosshook-native/target" ./scripts/build-release-binary.sh` |
| Ephemeral output       | `CROSSHOOK_BUILD_EPHEMERAL=1 ./scripts/build-release-binary.sh`                         |
| Inspect resolved paths | `./scripts/build-release-binary.sh --print-paths`                                       |

## Flatpak Build

Build the local Flatpak bundle from a fresh release binary:

```bash
./scripts/build-flatpak.sh --rebuild --strict
```

`--strict` fails on desktop-file or AppStream metadata validation errors. Without
`--strict`, local metadata validator failures are warnings; CI treats them as
release blockers.

Flatpak icon inputs are generated from SVG sources by `./scripts/generate-assets.sh`
and staged from:

- `assets/icon-128.png`
- `assets/icon-256.png`
- `assets/icon-512.png`

The Flatpak helper stages the release binary, runtime helpers, icons, desktop
file, AppStream metadata, and manifest before running `flatpak-builder` and
`flatpak build-bundle`.

Install and run a local bundle:

```bash
./scripts/build-flatpak.sh --rebuild --strict --install
flatpak run dev.crosshook.CrossHook
```

## Validation

Run the checks relevant to your change:

```bash
./scripts/lint.sh
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-core
(cd src/crosshook-native && npm run typecheck)
./scripts/build-release-binary.sh
./scripts/build-flatpak.sh --rebuild --strict
```

Use the Flatpak build for packaging changes. Use `build-release-binary.sh --only-tauri`
to verify the Classic binary that Flatpak consumes.

## CI/CD

The release workflow `.github/workflows/release.yml` runs on `v*` tag push to GitHub `origin`.

The workflow:

1. Sets up Node.js 24.22.1 and Rust stable
2. Installs release-binary and Flatpak packaging prerequisites
3. Runs `cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-core`
4. Builds the release binary with `./scripts/build-release-binary.sh`
5. Validates the production bundle mock-code sentinel
6. Stages Flatpak inputs and validates desktop/AppStream metadata
7. Builds and publishes the Flatpak release asset
8. Publishes release notes rendered from `CHANGELOG.md`

The publish job uses `softprops/action-gh-release@v2`.

Tagged releases publish a single Flatpak bundle named
`CrossHook_<version>_amd64.flatpak`.

## Prepare A Release

Use the repo-local release prep script to generate `CHANGELOG.md`, commit it,
create the annotated release tag, and optionally push in the correct order. The same
script cuts a pre-release (`vX.Y.Z-alpha.N`, `-beta.N`, `-rc.N`), which publishes as a GitHub
pre-release and leaves `CHANGELOG.md` alone.

Prerequisites:

- `git-cliff` installed locally, for example with `cargo install git-cliff --locked`
- `python3` (writes the AppStream `<release>` entry)
- A clean git worktree

Examples:

```bash
./scripts/prepare-release.sh --version 0.2.0
./scripts/prepare-release.sh --tag v0.2.0 --push
./scripts/prepare-release.sh --tag v0.7.0-alpha.1 --push
```

The script sequence is:

1. Update the version in the 8 native Cargo manifests (the workspace and every member; a
   member with `version.workspace = true` inherits it) and check that all 8 resolve to it
   (`scripts/check-release-versions.sh`, also run by the workflow before the build)
2. Prepare the notes:
   - `vX.Y.Z`: regenerate `CHANGELOG.md` from git history using `.git-cliff.toml`. Pre-release
     tags are ignored there, so this section also carries the pre-release commits.
   - A pre-release: render the notes with git-cliff from the commits since the previous release
     tag (`scripts/render-release-notes.sh`); `CHANGELOG.md` stays as it is.
3. Add the `<release>` entry to `packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml` with
   `scripts/appstream-releases.py` (`type="stable"` or `type="development"`), placed in the
   order `appstreamcli validate` requires
4. Validate the notes and the metainfo entry with `./scripts/validate-release-notes.sh`. A
   failed run restores every file it rewrote, so the tree is clean for the next attempt.
5. Commit the release metadata update as `chore(release): prepare vX.Y.Z`
6. Create the annotated tag `vX.Y.Z`
7. If `--push` is used, push the branch to `origin` first, then push the tag to `origin`
   (override with `--release-remotes` or `--release-remote`)

For release publishing, `CHANGELOG.md` is the single source of truth of the final releases. The
workflow uses `scripts/render-release-notes.sh` to extract the tagged section (or to render a
pre-release's notes from the previous tag to the new one) and publish it as the release notes
body. `scripts/tests/release-pipeline/run.sh` replays the whole flow on a scratch repository.
