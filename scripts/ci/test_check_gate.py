import json
from pathlib import Path
import subprocess
import unittest

from ci_scope import ALL_JOBS, select_jobs

GATE = Path(__file__).with_name("check_gate.jq")


class GateTests(unittest.TestCase):
    def results(self, paths):
        selected = select_jobs(paths)
        return {
            "changes": {
                "result": "success",
                "outputs": {"jobs": json.dumps({job: job in selected for job in ALL_JOBS})},
            },
            "docs": {"result": "success"},
            **{job: {"result": "success" if job in selected else "skipped"} for job in ALL_JOBS},
        }

    def test_docs_only_frontend_only_and_full_runs_pass(self):
        for paths in (["docs/TESTING.md"], ["src/crosshook-native/src/App.tsx"], None):
            with self.subTest(paths=paths):
                check = self.gate(self.results(paths))
                self.assertEqual(check.returncode, 0, check.stderr)

    def test_selected_job_cannot_fail_cancel_or_skip(self):
        for state in ("failure", "cancelled", "skipped"):
            with self.subTest(state=state):
                results = self.results(None)
                results["native_snapshots"]["result"] = state
                check = self.gate(results)
                self.assertNotEqual(check.returncode, 0)
                self.assertIn(f"native_snapshots: expected success, got {state}", check.stderr)

    def test_unselected_job_must_be_skipped(self):
        results = self.results(["README.md"])
        results["rust"]["result"] = "success"
        self.assertNotEqual(self.gate(results).returncode, 0)

    def test_missing_gate_dependency_or_failed_prerequisite_blocks_merge(self):
        for job in ("changes", "docs", "shell"):
            with self.subTest(job=job):
                results = self.results(None)
                del results[job]
                self.assertNotEqual(self.gate(results).returncode, 0)

    @staticmethod
    def gate(results):
        return subprocess.run(
            ["jq", "-ef", str(GATE)],
            input=json.dumps(results),
            text=True,
            capture_output=True,
            check=False,
        )


if __name__ == "__main__":
    unittest.main()
