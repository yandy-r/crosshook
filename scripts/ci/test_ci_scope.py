from contextlib import chdir
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from ci_scope import ALL_JOBS, pr_paths, select_jobs


class ScopeTests(unittest.TestCase):
    def test_path_matrix(self):
        for path, expected in {
            "docs/architecture/adr-0001.md": set(),
            "docs/internal/native-parity/icon-map.md": {"rust", "test", "shell", "flatpak_build"},
            "README.md": set(),
            "AGENTS.md": set(),
            ".github/copilot-instructions.md": set(),
            "packaging/flatpak/README.md": set(),
            "src/crosshook-native/crates/crosshook-ui/README.md": set(),
            "src/crosshook-native/crates/crosshook-view-model/README.md": {"rust", "test", "shell", "flatpak_build"},
            "packaging/flatpak/dev.crosshook.CrossHook.yml": {"shell", "packaging", "flatpak_build"},
            "src/crosshook-native/src/App.tsx": {"typescript", "shell", "smoke"},
            "src/crosshook-native/tests/smoke.spec.ts": {"typescript", "shell", "smoke"},
            "src/crosshook-native/src/lib/mocks/data.ts": {
                "typescript", "shell", "smoke", "fixture_lint",
            },
            "src/crosshook-native/src/types/generated/Profile.ts": {
                "typescript", "shell", "smoke", "rust",
            },
            "src/crosshook-native/src-tauri/src/lib.rs": {"rust", "test", "shell", "flatpak_build"},
            "src/crosshook-native/crates/crosshook-cli/src/main.rs": {"rust", "test", "shell", "flatpak_build"},
            "src/crosshook-native/crates/crosshook-core/src/lib.rs": {
                "rust", "test", "shell", "flatpak_build", "native_snapshots", "native_benchmark",
            },
            "src/crosshook-native/crates/crosshook-ui/src/lib.rs": {
                "rust", "test", "shell", "flatpak_build", "native_snapshots", "native_benchmark",
            },
        }.items():
            with self.subTest(path=path):
                self.assertEqual(select_jobs([path]), expected)

    def test_rust_owned_parity_fixtures_also_run_classic_unit_tests(self):
        for path in (
            "src/crosshook-native/crates/crosshook-core/tests/fixtures/profile_normalize/sample.json",
            "src/crosshook-native/crates/crosshook-view-model/tests/fixtures/ts_parity/autosave.json",
        ):
            with self.subTest(path=path):
                self.assertEqual(
                    select_jobs([path]),
                    {"rust", "test", "shell", "flatpak_build", "native_snapshots", "native_benchmark", "typescript"},
                )

    def test_fail_open_for_path_selection(self):
        for path in [
            ".github/workflows/lint.yml", ".github/actions/build/action.yml",
            "scripts/check.sh", "scripts/bench/README-headless.md", "rust-toolchain.toml", "src/crosshook-native/Cargo.lock",
            "src/crosshook-native/crates/crosshook-core/Cargo.toml",
            "src/crosshook-native/package-lock.json", "lefthook.yml",
            "src/crosshook-native/deny.toml", "new-component/file.txt",
            "packaging/flatpak/native/workspace.py",
            "src/crosshook-native/crates/new-crate/src/lib.rs",
        ]:
            with self.subTest(path=path):
                self.assertEqual(select_jobs(["README.md", path]), ALL_JOBS)
        self.assertEqual(select_jobs(None), ALL_JOBS)
        self.assertEqual(select_jobs([]), set())

    def test_mixed_pr_unions_jobs(self):
        self.assertEqual(
            select_jobs([
                "README.md", "src/crosshook-native/src/App.tsx",
                "packaging/flatpak/dev.crosshook.CrossHook.yml",
            ]),
            {"typescript", "shell", "smoke", "packaging", "flatpak_build"},
        )

    def test_non_pr_events_never_scope_jobs(self):
        with patch("ci_scope.git") as git:
            for event in ("push", "workflow_dispatch", "merge_group", "schedule"):
                self.assertIsNone(pr_paths(event, "sha", "base", "head"))
            git.assert_not_called()

    def test_unverified_or_unavailable_diff_runs_everything(self):
        with patch("ci_scope.git", return_value=b"sha wrong head\n") as git:
            self.assertIsNone(pr_paths("pull_request", "sha", "base", "head"))
            git.assert_called_once_with("rev-list", "--parents", "-1", "HEAD")
        with patch("ci_scope.git", side_effect=[
            b"sha base head\n", subprocess.CalledProcessError(1, ["git", "diff"]),
        ]):
            self.assertIsNone(pr_paths("pull_request", "sha", "base", "head"))

    def test_pr_merge_tree_in_shallow_checkout_preserves_both_rename_paths(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory, "repo")
            repo.mkdir()
            with chdir(repo):
                self.git("init", "-q", "-b", "main")
                self.git("config", "user.email", "ci@example.invalid")
                self.git("config", "user.name", "CI test")
                Path("scripts").mkdir()
                Path("scripts/original.sh").write_text("a file moved from scripts to docs\n")
                self.git("add", ".")
                self.git("commit", "-qm", "base")
                base = self.git("rev-parse", "HEAD")
                self.git("switch", "-qc", "topic")
                Path("docs").mkdir()
                new_path = "docs/name with spaces\nand newline.md"
                self.git("mv", "scripts/original.sh", new_path)
                self.git("commit", "-qm", "rename")
                head = self.git("rev-parse", "HEAD")
                self.git("switch", "-q", "main")
                self.git("merge", "-q", "--no-ff", "topic", "-m", "merge topic")
                sha = self.git("rev-parse", "HEAD")
                clone = Path(directory, "shallow")
                self.git("clone", "-q", "--depth", "2", repo.as_uri(), str(clone))
            with chdir(clone):
                paths = pr_paths("pull_request", sha, base, head)
                self.assertCountEqual(paths, ["scripts/original.sh", new_path])
                self.assertEqual(select_jobs(paths), ALL_JOBS)

    @staticmethod
    def git(*args):
        return subprocess.check_output(["git", *args], text=True).strip()


if __name__ == "__main__":
    unittest.main()
