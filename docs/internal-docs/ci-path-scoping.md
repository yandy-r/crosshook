# CI path scoping

[Lint](../../.github/workflows/lint.yml) runs on every pull request targeting
`main`. The first job checks out GitHub's PR merge commit and compares its tree
with its first parent after verifying the checkout SHA and both parent SHAs
against the event. The diff uses NUL delimiters and treats renames as an addition
and a deletion. A mismatch or an unreadable diff selects the full suite.
[GitHub's PR event reference](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#how-the-merge-branch-affects-your-workflow)

## Path matrix

Shared paths and compilation inputs take precedence over Markdown scoping.
Every run selects repository policy checks for agent-rule sync, schema-version
drift, and secrets handling. The same job checks formatting for Markdown changed
on the PR using the Prettier version in the frontend lockfile. A PR with multiple
types of changes runs the union of their jobs.

| Changed paths                                                                                                     | Additional validation                                                                                                    |
| ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `docs/**` and Markdown outside shared script and workflow paths                                                   | None                                                                                                                     |
| Classic React source, Playwright tests, and Classic-specific build/test configuration                             | TypeScript (Biome, TSC, Vitest), Playwright smoke, and shell/contract checks                                             |
| Classic mock fixtures                                                                                             | Classic checks and fixture content lint                                                                                  |
| Generated Classic IPC types                                                                                       | Classic checks and Rust lint, including the ts-rs regeneration check                                                     |
| Tauri backend or CLI crate                                                                                        | Rust lint, Rust workspace tests, and shell/contract checks                                                               |
| View-model README and widget icon map                                                                             | Rust lint, Rust workspace tests, and shell/contract checks                                                               |
| Core, app, view model, widgets, or native UI crates                                                               | Rust lint, Rust workspace tests, shell/contract checks, native headless benchmark, and all three native UI snapshot runs |
| Shared profile normalization and view-model parity fixtures                                                       | Rust and native checks plus TypeScript (including Vitest)                                                                |
| `packaging/flatpak/**`                                                                                            | Shell/contract checks and packaging/release-script validation                                                            |
| CI workflows, local actions, scripts, runtime helpers, toolchain files, manifests, lockfiles, or unfamiliar paths | Full validation suite                                                                                                    |
| Push to `main`, a release-tag push, manual Lint run, or merge group                                               | Full validation suite                                                                                                    |

The classifier and its tests live in [scripts/ci](../../scripts/ci/).
To exercise the path matrix, checkout handling, and gate locally, run
`python3 -B -m unittest discover -s scripts/ci -v` with Git and jq installed.
Run `actionlint` to check workflow syntax and embedded shell.

## Concurrency

Lint and its dependency-policy workflow group runs by PR ref so each new PR
revision cancels the superseded run. For every other event, including pushes to
`main` and release tags, each uses the workflow run ID. This gives each push a
separate concurrency group across the full suite. A shared group can replace an
older pending run even with in-progress cancellation disabled.

## Workflow audit

| Workflow                                                               | How it runs                                                                                                                                                       |
| ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [Lint](../../.github/workflows/lint.yml)                               | Classifies paths, runs scoped jobs, and reports **CI gate**. Also runs the shell, Rust, Classic, packaging, and bench shim checks described above.                |
| [Native UI snapshots](../../.github/workflows/native-ui-snapshots.yml) | Called by Lint for native UI dependencies or a full run.                                                                                                          |
| [Native benchmark](../../.github/workflows/native-bench.yml)           | Called by Lint for native UI dependencies or a full run. Can also run manually.                                                                                   |
| [Dependency policy](../../.github/workflows/deps.yml)                  | Called by Lint for a full run. Retains its weekly advisory check and manual trigger.                                                                              |
| [Fixture content lint](../../.github/workflows/fixture-lint.yml)       | Called by Lint for Classic mock fixtures or a full run.                                                                                                           |
| [Lint autofix](../../.github/workflows/lint-autofix.yml)               | Optional formatter for same-repo PRs that select Rust lint or TypeScript. Its push starts a fresh run on the new commit. Markdown validation also works on forks. |
| [PR title](../../.github/workflows/pr-title.yml)                       | Runs independently on PR events, including title edits. Normalization runs for trusted same-repo PRs and validation runs for every PR.                            |
| [Release](../../.github/workflows/release.yml)                         | Builds binaries and Flatpak bundles and publishes release assets on version tags.                                                                                 |
| [Flatpak repo](../../.github/workflows/flatpak-repo.yml)               | Builds, signs, deploys, and verifies the Flatpak repository after a release or on manual dispatch.                                                                |
| [Copilot setup](../../.github/workflows/copilot-setup-steps.yml)       | Prepares the Copilot environment on manual dispatch.                                                                                                              |

## Required check

**CI gate** runs after path selection and every scoped validation job. The gate
requires successful path selection and repository policy checks, then checks
that every selected job succeeded and every deselected job was skipped.
Failures, cancellations, and mismatched selections block it. GitHub can enforce
this single, stable job through a `main` ruleset after it has reported a
successful run. The repository owner manages that rule.
[GitHub's required-check reference](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks#handling-skipped-but-required-checks)
