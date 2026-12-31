# Contributing to CrossHook

Thanks for your interest in contributing to CrossHook! This guide covers everything you need to get
started -- from reporting bugs to submitting pull requests.

For general questions or discussion, head to
[GitHub Discussions](https://github.com/yandy-r/crosshook/discussions) rather than opening an issue.

## Reporting Issues

All issues must use one of the provided form templates -- blank issues are disabled.

- [Bug Report](https://github.com/yandy-r/crosshook/issues/new?template=bug_report.yml) -- something
  broken or behaving unexpectedly
- [Feature Request](https://github.com/yandy-r/crosshook/issues/new?template=feature_request.yml) --
  a new capability or improvement
- [Compatibility Report](https://github.com/yandy-r/crosshook/issues/new?template=compatibility_report.yml)
  -- game/trainer/platform compatibility findings

Before filing, search [existing issues](https://github.com/yandy-r/crosshook/issues) to avoid
duplicates.

## Development Setup

### Prerequisites

- **Rust** 1.100 or newer (see the workspace's `rust-version`)
- **Node.js** 24.22.1+ and **npm** (Node.js 20 is end of life and does not receive the October 2026 security fixes; 22.23.4 and 26.12.1 are the other patched lines, and CI pins 24.22.1)
- **System libraries**: GTK3, WebKit2GTK 4.1, libsoup3, OpenSSL, patchelf; the native UI also needs xkbcommon, Wayland, Vulkan, fontconfig, XCB and udev development libraries
- **Optional**: [direnv](https://direnv.net/) (an `.envrc` is provided)

Install system dependencies automatically:

```bash
./scripts/install-native-build-deps.sh --yes
```

Supports pacman, apt, dnf, and zypper, for both the Classic and the native UI binaries
(`--only-tauri` or `--only-native` narrows it to one).
Keep supported Rust and Node versions on `PATH` before running the installer.
The installer reuses existing toolchains, and distro packages can lag the required versions.

### Clone and Build

```bash
git clone https://github.com/yandy-r/crosshook.git
cd crosshook
./scripts/install-native-build-deps.sh --yes
./scripts/build-release-binary.sh
```

By default, build outputs go to XDG locations (`./scripts/build-release-binary.sh --print-paths`).
CI uses `./dist`. The script builds the production Tauri binary consumed by Flatpak packaging
(`crosshook-native`) and the native UI (`crosshook-ui`); `--only-tauri` or `--only-native` builds one.
To build a local Flatpak bundle:

```bash
./scripts/build-flatpak.sh --rebuild --strict
```

### Verify release builds in fresh distro containers

Set `RUST_TOOLCHAIN` and `NODE_TOOLCHAIN` to the absolute paths of Linux toolchain
installations for the container's architecture. Each directory should contain
the toolchain's `bin/` and `lib/` directories. Run from the repository root with
the changes committed.

```bash
set -o pipefail
for image in ubuntu:24.04 fedora:43 archlinux:base-devel; do
  git archive HEAD | docker run --rm -i \
    --mount "type=bind,src=$RUST_TOOLCHAIN,dst=/rust,readonly" \
    --mount "type=bind,src=$NODE_TOOLCHAIN,dst=/node,readonly" \
    -e CARGO_BUILD_JOBS=6 -e DEBIAN_FRONTEND=noninteractive \
    "$image" bash -euc '
      export PATH="/rust/bin:/node/bin:$PATH"
      mkdir /src
      tar -xf - -C /src
      cd /src
      if command -v pacman >/dev/null; then
        pacman -Syu --noconfirm --needed
      fi
      ./scripts/install-native-build-deps.sh --yes
      DIST_DIR=/out ./scripts/build-release-binary.sh
      test -x /out/crosshook-native
      test -x /out/crosshook-ui
      file /out/crosshook-native /out/crosshook-ui
    ' || exit 1
done
```

### Development Mode

```bash
./scripts/dev-native.sh
```

Starts the Tauri dev server with hot-reload for both the React frontend and Rust backend. Handles
Wayland/X11 detection automatically.

For the native UI (`crates/crosshook-ui`, gpui) run `./scripts/dev-native.sh --native`, optionally
with `--release` and `--renderer <auto|vulkan|gl|lavapipe|llvmpipe-gl>`; it logs to
`~/.local/share/crosshook/logs/crosshook.log`.

If git hooks are not installed, the first `./scripts/dev-native.sh` run prints a one-line reminder.
Set `CROSSHOOK_SKIP_HOOK_CHECK=1` to silence it.

### Git hooks (recommended)

CI runs the same checks as [`lint.yml`](.github/workflows/lint.yml). Install **Lefthook** so
formatting and lint run on **staged files** before each commit:

```bash
./scripts/setup-dev-hooks.sh
```

The script installs [Lefthook](https://lefthook.dev/install/) if missing (e.g. via `go install`, `npm install -g`, or `pipx`). It is **not** published on crates.io — do not use `cargo install lefthook`.

Verify hooks are installed: `./scripts/setup-dev-hooks.sh --check` (exits non-zero with install
instructions if missing).

### opencode MCP servers (optional)

[`opencode.json`](opencode.json) configures two MCP servers for [opencode](https://opencode.ai):
GitHub's official [`github-mcp-server`](https://github.com/github/github-mcp-server) (run with
Docker) and [`@playwright/mcp`](https://www.npmjs.com/package/@playwright/mcp) (run with `npx`).
Both are pinned; bump the pins by hand.

The GitHub server reads a token from the `GITHUB_PERSONAL_ACCESS_TOKEN` environment variable,
which nothing in the repository sets. Provide it in the shell that starts opencode, for example
from the GitHub CLI:

```bash
GITHUB_PERSONAL_ACCESS_TOKEN="$(gh auth token)" opencode
```

Never write a token into `opencode.json` or any committed file. A local `.opencode/` directory
(per-project opencode agents, commands and plugins) is git-ignored.

### Running Tests

```bash
cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-core
```

For frontend changes, run `npm run typecheck` from `src/crosshook-native/` and verify the UI in
dev mode. Build or packaging changes should also pass `./scripts/build-flatpak.sh --rebuild
--strict`.

## Project Architecture

All source lives under `src/crosshook-native/`:

| Directory                      | Role                                                                                                                                                                                                             |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `crates/crosshook-core/`       | Domain logic: profiles, launch builders, Steam, metadata, settings types, and the prepared commands for install, update, run-executable, and prefix tools                                                        |
| `crates/crosshook-app/`        | Bootstrap, the job registry, and the toolkit-independent services Tauri delegates to. Service list: [`crates/crosshook-app/README.md`](src/crosshook-native/crates/crosshook-app/README.md)                      |
| `crates/crosshook-cli/`        | Thin CLI over core. Launches run through `crosshook-app`'s `LaunchService`                                                                                                                                       |
| `crates/crosshook-view-model/` | Pure view state and reducers (`ViewModel`, `Form<T>`, `testing::Script`). No tokio, I/O or UI toolkit; see [`crates/crosshook-view-model/README.md`](src/crosshook-native/crates/crosshook-view-model/README.md) |
| `src-tauri/`                   | Thin Tauri IPC. Moved commands delegate to `crosshook-app`; other commands call `crosshook-core`                                                                                                                 |
| `src/`                         | React/TypeScript frontend -- components, hooks, contexts, styles                                                                                                                                                 |
| `runtime-helpers/`             | Shell scripts staged into the Flatpak bundle, run under Proton at launch time                                                                                                                                    |
| `scripts/`                     | Dev, build, and release scripts                                                                                                                                                                                  |

**Key rule**: domain logic belongs in `crosshook-core`. Application services belong in
`crosshook-app`. The CLI and Tauri crates stay thin (IPC, argument parsing, and event relay).

## Code Style

### Rust

- **Naming**: `snake_case` for functions, variables, modules
- **Modules**: directories with `mod.rs`
- **Errors**: `Result` with `anyhow` or project-specific error types
- **Formatting**: `cargo fmt` (uses `src/crosshook-native/rustfmt.toml`)
- **Linting**: `cargo clippy` (workspace lints in `src/crosshook-native/Cargo.toml`; CI runs with `-D warnings`)

### TypeScript / React

- **Components**: `PascalCase` (e.g., `ProfileEditor.tsx`)
- **Hooks and functions**: `camelCase` (e.g., `useProfile.ts`)
- **Strict mode**: TypeScript `strict: true` is enforced
- **Tauri IPC**: wrap `invoke()` calls in custom hooks for stateful UI
- **CSS variables**: defined in `src/crosshook-native/src/styles/variables.css`
- **Class names**: BEM-like `crosshook-*` convention

### Formatting and lint

From the repository root:

```bash
./scripts/format.sh          # rustfmt, Biome, Prettier (Markdown/JSON)
./scripts/lint.sh            # same stack as CI: rustfmt check, clippy, biome, tsc, shellcheck
./scripts/lint.sh --fix      # apply auto-fixes where supported (e.g. clippy, biome)
```

Prettier is configured via `.prettierrc` (2-space indent, single quotes, semicolons, 120-char
width). You can also use your editor’s format-on-save; the scripts above match CI.

Pull requests from this repository get an optional **Lint autofix** workflow
([`lint-autofix.yml`](.github/workflows/lint-autofix.yml)) that applies `./scripts/format.sh` and
pushes formatting-only commits. Fork PRs cannot receive automatic pushes; run the scripts locally
instead. The push uses a GitHub App token (`AUTOFIX_APP_CLIENT_ID` variable, `AUTOFIX_APP_PRIVATE_KEY`
secret) so the checks on the fix commit run without approval; without them the workflow reports the
fixes instead of pushing.

## Commit Conventions

CrossHook uses [Conventional Commits](https://www.conventionalcommits.org/). The changelog is
generated by [git-cliff](https://git-cliff.org/) from commit messages, so **write your commit title
as you want it to appear in the changelog**.

### Format

```
type(scope): concise description
```

### Pull request titles

Merges are squash-only, so the PR title becomes the commit subject. The **PR title** workflow
([`pr-title.yml`](.github/workflows/pr-title.yml)) checks every PR title against this format and
rejects placeholder prefixes such as `[WIP]`, `Draft:` or `Initial plan`; use GitHub's draft status
instead. On PRs from a branch in this repository it first normalizes the title: it strips a
placeholder prefix (and converts the PR to draft) and rewrites `Fix thing` or `Fix: thing` as
`fix: thing`. Fork PRs are only checked, never edited; if the check fails, edit the title and the
workflow runs again.

### Common types

| Type       | When to use                                |
| ---------- | ------------------------------------------ |
| `feat`     | New user-facing feature                    |
| `fix`      | Bug fix                                    |
| `docs`     | Documentation changes                      |
| `build`    | Build system or dependency changes         |
| `refactor` | Code restructuring with no behavior change |
| `perf`     | Performance improvement                    |
| `test`     | Adding or updating tests                   |
| `ci`       | CI/CD changes                              |

### Internal docs

Changes under `docs/research/`, `docs/internal/`, or `docs/internal-docs/` must
use the `docs(internal): ...` prefix so they are excluded from release notes.

### Avoid

- Vague messages: `fix stuff`, `Update README.md`, `misc changes`
- Non-conventional prefixes that git-cliff cannot categorize

## Pull Requests

PRs auto-populate from the [pull request template](.github/pull_request_template.md). When
submitting:

1. **Link the issue** -- every PR should reference an issue (`Closes #...`)
2. **Label the PR** -- use the [label taxonomy](#labels) below; do not invent ad-hoc labels
3. **Pass the build checklist**:
   - `./scripts/build-release-binary.sh` builds without errors
   - `./scripts/lint.sh` passes, or the relevant lint/typecheck subset is documented
   - `cargo test --manifest-path src/crosshook-native/Cargo.toml -p crosshook-core` passes
   - `./scripts/build-flatpak.sh --rebuild --strict` passes for build/packaging changes
4. **Area-specific checks** -- the PR template includes conditional items for changes touching
   launch, steam, profiles, UI components, and runtime helpers

Keep PRs focused. If your change spans multiple unrelated areas, consider splitting it.

## Labels

Use only labels from this taxonomy -- do not create new ones.

| Family      | Values                                                                                                           |
| ----------- | ---------------------------------------------------------------------------------------------------------------- |
| `type:`     | bug, feature, docs, refactor, compatibility, build, migration                                                    |
| `area:`     | ui, launch, profiles, process, steam, community, export, diagnostics, onboarding, settings, cli, build, security |
| `platform:` | steam-deck, linux, wine, proton                                                                                  |
| `priority:` | critical, high, medium, low                                                                                      |
| `status:`   | needs-triage, in-progress, blocked, needs-info                                                                   |
| Standalone  | `good first issue`, `help wanted`, `duplicate`, `wontfix`                                                        |

## Security

- **Never** commit `.env` or any other env file; secrets come from 1Password (below). The one
  tracked exception is `.env.op`, which holds `op://` references only, never values
- Report vulnerabilities privately via
  [GitHub Security Advisories](https://github.com/yandy-r/crosshook/security/advisories/new)

### Local secrets

CrossHook needs no secrets to build, test or run today. When a local workflow does, the
secret lives in 1Password and the repository holds only a reference to it.

If you used the previous encrypted env file setup, `.envrc` no longer loads that file. Move each
variable you still need into 1Password and add its reference to `.env.op` (step 1), then delete
the old encrypted file and its key file.

1. Store the value in a 1Password item and add one line per variable to
   [`.env.op`](.env.op): `NAME=op://<vault>/<item>/<field>`. Never put a value there.
2. Install the [1Password CLI](https://developer.1password.com/docs/cli/get-started/) (`op`)
   and turn on the desktop app's CLI integration, so `op whoami` succeeds.
3. Run the command through the loader:

   ```bash
   ./scripts/with-secrets.sh <command> [args...]
   ./scripts/with-secrets.sh --check   # reports whether references exist and op is ready
   ```

   With references in `.env.op`, the loader runs the command under
   `op run --env-file=.env.op`, so secrets reach only that command and the processes it starts. Without references it runs
   the command directly. With references but `op` missing or signed out, it stops before running
   anything. `.envrc` (direnv) never exports secrets; an untracked `.env` may hold non-secret
   local overrides only.

`./scripts/check-secrets-policy.sh` (part of `./scripts/lint.sh` and CI) fails on tracked env
files, literal values in `.env.op`, and references to the retired encrypted-env tool. CI needs
no 1Password secrets; if a job ever does, it uses a 1Password service account
(`OP_SERVICE_ACCOUNT_TOKEN`). The lint autofix workflow's GitHub App key stays a GitHub secret.

## License

CrossHook is licensed under the [MIT License](LICENSE). By contributing, you agree that your
contributions will be licensed under the same terms.
