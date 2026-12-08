"""Select validation jobs from the files changed by a GitHub Actions PR."""

import json
import os
from pathlib import Path
import subprocess
import sys

NATIVE_ROOT = "src/crosshook-native/"
FRONTEND_JOBS = {"typescript", "smoke", "shell"}
RUST_JOBS = {"rust", "test", "shell", "flatpak_build"}
NATIVE_JOBS = RUST_JOBS | {"native_snapshots", "native_benchmark"}
NATIVE_CRATES = {"crosshook-app", "crosshook-core", "crosshook-ui", "crosshook-view-model", "crosshook-widgets"}
ALL_JOBS = NATIVE_JOBS | FRONTEND_JOBS | {"bench_shim", "cargo_deny", "fixture_lint", "packaging"}
SHARED_FILES = {
    "Cargo.toml", "Cargo.lock", "deny.toml", "rust-toolchain", "rust-toolchain.toml",
    "rustfmt.toml", "clippy.toml", "lefthook.yml", "package.json", "package-lock.json",
    "npm-shrinkwrap.json", "pnpm-lock.yaml", "yarn.lock", "bun.lock", "bun.lockb",
}


def jobs_for_path(path):
    """Return the jobs a known path needs, or None for a full run."""
    if path.startswith((".github/workflows/", ".github/actions/", "scripts/")):
        return None
    if path.startswith("packaging/flatpak/native/"):
        return None  # The SDK manifest and lockfile also require the dependency audit.
    if Path(path).name in SHARED_FILES:
        return None
    # Both Markdown files are included in compiled Rust tests.
    if path in {
        "docs/internal/native-parity/icon-map.md",
        NATIVE_ROOT + "crates/crosshook-view-model/README.md",
    }:
        return RUST_JOBS
    if path.startswith("docs/") or path.endswith(".md"):
        return set()
    if path.startswith("packaging/flatpak/"):
        return {"shell", "packaging", "flatpak_build"}
    if not path.startswith(NATIVE_ROOT):
        return None

    relative = path.removeprefix(NATIVE_ROOT)
    if relative.startswith((
        "crates/crosshook-core/tests/fixtures/profile_normalize/",
        "crates/crosshook-view-model/tests/fixtures/ts_parity/",
    )):
        # Classic's Vitest suite also reads these Rust-owned parity fixtures.
        return NATIVE_JOBS | {"typescript"}
    if relative.startswith("src/lib/mocks/"):
        return FRONTEND_JOBS | {"fixture_lint"}
    if relative.startswith("src/types/generated/"):
        return FRONTEND_JOBS | {"rust"}
    if relative.startswith(("src/", "tests/")) or relative in {
        "index.html", "playwright.config.ts", "tsconfig.json",
        "tsconfig.test.json", "vite.config.ts", "vitest.config.ts",
    }:
        return FRONTEND_JOBS
    if relative.startswith("src-tauri/"):
        return RUST_JOBS
    if relative.startswith("runtime-helpers/"):
        return None  # Shared by launcher tests and the packaged runtime.
    if relative.startswith("crates/"):
        crate = relative.split("/", 2)[1]
        if crate in NATIVE_CRATES:
            return NATIVE_JOBS
        if crate == "crosshook-cli":
            return RUST_JOBS
    return None


def select_jobs(paths):
    """Unknown, shared or unavailable paths select every validation job."""
    if paths is None:
        return ALL_JOBS
    selected = set()
    for path in paths:
        jobs = jobs_for_path(path)
        if jobs is None:
            return ALL_JOBS
        selected.update(jobs)
    return selected


def git(*args):
    return subprocess.check_output(["git", *args])


def pr_paths(event, sha, base, head):
    if event != "pull_request":
        return None
    try:
        parents = git("rev-list", "--parents", "-1", "HEAD").decode("ascii").split()
        if not all((sha, base, head)) or parents != [sha, base, head]:
            print("PR checkout does not match the event merge commit. Running all jobs.", file=sys.stderr)
            return None
        # With rename detection off, a rename exposes both its old and new paths.
        paths = git("diff", "--name-only", "--no-renames", "-z", "HEAD^1", "HEAD", "--")
    except subprocess.CalledProcessError:
        print("Could not read the PR diff. Running all jobs.", file=sys.stderr)
        return None
    return [os.fsdecode(path) for path in paths.split(b"\0") if path]


def main():
    paths = pr_paths(
        os.environ["GITHUB_EVENT_NAME"],
        os.environ["GITHUB_SHA"],
        os.getenv("PR_BASE_SHA"),
        os.getenv("PR_HEAD_SHA"),
    )
    selected = select_jobs(paths)
    jobs = {job: job in selected for job in sorted(ALL_JOBS)}
    # Formatting is checked for changed Markdown still present in the PR tree.
    markdown = [
        path for path in paths or []
        if path.endswith(".md") and Path(path).is_file() and not Path(path).is_symlink()
    ]
    print("Selected jobs:", ", ".join(sorted(selected)) or "repository policy and Markdown only")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        print("jobs=" + json.dumps(jobs), file=output)
        print("markdown=" + json.dumps(markdown), file=output)


if __name__ == "__main__":
    main()
