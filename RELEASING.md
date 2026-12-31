# Branching and releases

These rules decide where every change to CrossHook goes and how versions ship.
They apply to humans and agents alike, on every task, without being restated in prompts.

The core idea: **a change's target release is decided before work starts, and the target
decides the base branch.** A release is a tag on a branch — never a set of commits picked
from somewhere else after the fact.

## Current state

The block below is read by tools; the table is generated from it. Change both with
`release-state-update.sh` (or `/release-model`), never by hand.

<!-- ycc-release-state
model: trunk-only
trunk: main
support: latest-minor
backport_label: backport:{X.Y}
tracker: linear-labels
tracker_ref: crosshook release
-->

<!-- ycc-release-state:table:begin -->

Model: **trunk-only**. Support window: latest-minor.

| Role  | Branch | Notes                        |
| ----- | ------ | ---------------------------- |
| Trunk | `main` | Every release is tagged here |

<!-- ycc-release-state:table:end -->

## Rules

1. **Know the target before you branch.** Every issue carries a target release (see
   [Planning](#planning)). No target: a bug in a shipped version is a patch; everything else
   goes to the next release.
2. **Branch off `main` and PR back into it.** Topic branches are short-lived (days, not
   weeks) and named `<type>/<issue-id>-<slug>`. If one falls behind, rebase it.
3. **Never "sync" one long-lived branch into another.** No `sync main into …` PRs.
4. **Every release comes from `main`.** Fixes ship in the next release; there are no
   maintenance branches and no backports. When an older version needs patches, upgrade the
   model with `/release-model --upgrade` instead of branching ad hoc.
5. **No new long-lived branches.** Large work lands on `main` in small PRs. See
   [Unfinished work](#unfinished-work).
6. **`main` is always releasable.** CI green, and nothing half-built reachable by users.
7. **A maintainer approves each release once** ("ship x.y.z to prod?"), following
   [Releasing](#releasing). After that approval, agents may tag, publish and cut the release.

## Where does my change go?

Every change targets the next release and goes into `main`. Bugs and security fixes
may prompt an earlier release; they never create a branch of their own.

## Unfinished work

Big features merge incrementally instead of living on a side branch. Anything a user could
reach before it is finished stays hidden: behind a setting or environment variable that
defaults to off, or simply not wired into navigation or routes until the last PR. When a
change cannot be hidden (a rename, a data-directory move), prepare everything behind the
scenes first and make the switch in one final PR shortly before the release.

List the project's feature switches here as they are added, with their default and the
release that flips them.

## Releasing

Tags follow `vX.Y.Z` for final releases and `vX.Y.Z-alpha.N`, `-beta.N`, `-rc.N` or
`-spike.N` (exempt from the hardware checkpoint) for
pre-releases (GitHub pre-releases, never "latest"; no `CHANGELOG.md` section — their notes
are rendered from the commits since the previous release tag and their commits roll into
the next stable section). Version files: `src/crosshook-native/Cargo.toml` (workspace) and
the manifests of all seven workspace members (four inherit `version.workspace = true`),
plus both Cargo lockfiles (`src/crosshook-native/Cargo.lock` and
`packaging/flatpak/native/Cargo.lock`), synced and checked by `scripts/prepare-release.sh`
and verified by `scripts/check-release-versions.sh` in CI. Changelog: `CHANGELOG.md`
(final releases only). `scripts/prepare-release.sh` (requires `git-cliff` and `python3`)
syncs versions and lockfiles, prepares the release notes (regenerating `CHANGELOG.md` for
final releases, or rendering from git history for pre-releases), adds the AppStream
`<release>` entry (`type="stable"` or `type="development"`) to
`packaging/flatpak/dev.crosshook.CrossHook.metainfo.xml`, validates both, commits, and
tags; `.github/workflows/release.yml` verifies versions and checkpoints, builds the
Flatpak bundle, renders and validates the release notes, and publishes the GitHub Release
on the tag.

### Every release — from `main`

1. For an `-alpha.N`, `-beta.N` or `-rc.N` pre-release (not `-spike.N`), first run the
   real-hardware perf checkpoint on E1 (and the Deck from beta on) as described in
   [`docs/internal/perf/hardware-checkpoint.md`](docs/internal/perf/hardware-checkpoint.md),
   and merge `docs/internal/perf/checkpoints/<tag>/` to `main` in a `docs(internal): …` PR.
   `release.yml` refuses a pre-release without `E1.json`, attaches every checkpoint file to
   the GitHub Release, and **refuses an rc without a passing checkpoint**.
2. On `main`, run `./scripts/prepare-release.sh --tag <tag>` (with `git-cliff` and
   `python3` installed, e.g. `vX.Y.Z` or `vX.Y.Z-alpha.1`): it syncs all 8 Cargo manifests
   and both Cargo lockfiles, updates `CHANGELOG.md` for a final release (or renders
   pre-release notes from the commits since the previous release tag, leaving
   `CHANGELOG.md` untouched), adds the AppStream `<release>` entry (`type="stable"` or
   `type="development"`), validates the release notes and metainfo entry, commits the
   release metadata, and creates the annotated tag.
3. Push the branch and the tag (`--push`, or by hand: `git push origin main` and
   `git push origin <tag>`).
4. `.github/workflows/release.yml` checks the tag format, all 8 manifests, and the
   hardware checkpoint, builds the Flatpak bundle, renders and validates the release notes
   (`scripts/render-release-notes.sh`, `scripts/validate-release-notes.sh`), attaches the
   Flatpak bundle (and any checkpoint files) to the GitHub Release, and marks any dash tag
   as a pre-release (never "latest").

For packaging and local release details, see
[`packaging/flatpak/README.md`](packaging/flatpak/README.md#final-and-pre-release-tags)
and [`docs/internal-docs/local-build-publish.md`](docs/internal-docs/local-build-publish.md#prepare-a-release).

`/releaser` automates these steps and checks you are on the right branch.

## Planning

Every issue in the [crosshook -- Native UI migration project](https://linear.app/yandy-r/project/crosshook-native-ui-migration-71312905cbd7) gets a target release at triage as a label from the single-select **crosshook release** label group (`v0.6.1` for the first milestone, up to `v0.8.1` for the last). Add a label to the group when a new version is planned.
