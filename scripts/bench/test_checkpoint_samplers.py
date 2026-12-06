"""Adapter-log and smaps split tests for the hardware checkpoint; no host probes."""
from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from checkpoint_samplers import (parse_adapter_log, parse_smaps_memory,
                                 process_memory_breakdown_mb)


def mapping(address: str, name: str, *, pss: int, private_clean: int = 0,
            private_dirty: int = 0) -> str:
    suffix = f" {name}" if name else ""
    return (
        f"{address}-{'f' * 12} rw-p 00000000 00:00 0{suffix}\n"
        f"Size:               4096 kB\n"
        f"Pss:                {pss} kB\n"
        f"Private_Clean:      {private_clean} kB\n"
        f"Private_Dirty:      {private_dirty} kB\n"
    )


def write_process(proc: Path, pid: int, text: str, start_time: int = 123) -> None:
    directory = proc / str(pid)
    directory.mkdir()
    (directory / "smaps").write_text(text)
    # stat_start_time reads field 22, index 19 after the command's closing parenthesis.
    (directory / "stat").write_text(
        f"{pid} (crosshook ui) S " + " ".join(["0"] * 18 + [str(start_time)]) + "\n"
    )


class AdapterTests(unittest.TestCase):
    def test_last_window_opened_line_names_adapter_backend_and_driver(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "crosshook.log"
            log.write_text(
                'INFO window opened renderer=auto adapter=adapter="old" backend=Gl '
                'software=false driver="mesa"\n'
                'INFO window opened renderer=auto adapter=adapter="AMD Radeon RX 9070 XT" '
                'backend=Vulkan software=false driver="radv"\n'
            )
            self.assertEqual(parse_adapter_log(log), {
                "name": "AMD Radeon RX 9070 XT", "backend": "Vulkan", "driver": "radv",
            })

    def test_escaped_names_decode_and_unknown_values_remain_explicit(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "crosshook.log"
            log.write_text(
                r'INFO window opened renderer=auto adapter=adapter="Vendor \"GPU\"" '
                'backend=Vulkan software=false driver=unknown\n'
            )
            self.assertEqual(parse_adapter_log(log), {
                "name": 'Vendor "GPU"', "backend": "Vulkan", "driver": None,
            })

    def test_missing_or_unreadable_log_is_not_inferred(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "crosshook.log"
            log.write_text("INFO renderer selected renderer=auto\n")
            self.assertIsNone(parse_adapter_log(log))
            self.assertIsNone(parse_adapter_log(Path(tmp) / "missing.log"))

    def test_empty_debug_fields_are_unknown(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "crosshook.log"
            log.write_text(
                'INFO window opened renderer=auto adapter=adapter="" backend=unknown '
                'software=false driver=""\n'
            )
            self.assertEqual(parse_adapter_log(log), {
                "name": None, "backend": None, "driver": None,
            })


class SmapsTests(unittest.TestCase):
    def test_private_pages_are_split_by_backing_and_shared_is_the_pss_remainder(self):
        text = "".join((
            mapping("000000000001", "", pss=900, private_dirty=700),
            mapping("000000000002", "[heap]", pss=500, private_clean=100, private_dirty=300),
            mapping("000000000003", "[stack:12]", pss=100, private_dirty=80),
            mapping("000000000004", "/usr/lib/libvulkan.so", pss=700,
                    private_clean=200, private_dirty=100),
            mapping("000000000005", "/memfd:gpui (deleted)", pss=300, private_dirty=50),
        ))
        self.assertEqual(parse_smaps_memory(text), {
            "pss": 2500,
            "private_anonymous": 1180,
            "private_file": 350,
            "shared": 970,
        })

    def test_named_anonymous_and_sysv_mappings_count_as_private_anonymous(self):
        text = "".join((
            mapping("000000000001", "[anon:jemalloc]", pss=200, private_dirty=150),
            mapping("000000000002", "/SYSV00000000 (deleted)", pss=100, private_dirty=40),
        ))
        self.assertEqual(parse_smaps_memory(text)["private_anonymous"], 190)

    def test_malformed_or_impossible_smaps_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no mappings"):
            parse_smaps_memory("Pss: 1 kB\n")
        impossible = mapping("000000000001", "", pss=5, private_dirty=6)
        with self.assertRaisesRegex(ValueError, "private memory exceeds PSS"):
            parse_smaps_memory(impossible)

    def test_truncated_mapping_is_rejected_instead_of_counted_as_zero(self):
        complete = mapping("000000000001", "", pss=100, private_dirty=50)
        truncated = "000000000002-ffffffffffff rw-p 00000000 00:00 0\nPss: 25 kB\n"
        with self.assertRaisesRegex(ValueError, "missing Private_Clean, Private_Dirty"):
            parse_smaps_memory(complete + truncated)

    def test_process_tree_sums_every_pid_and_converts_kb_to_mib(self):
        with tempfile.TemporaryDirectory() as tmp:
            proc = Path(tmp)
            for pid, text in ((10, mapping("000000000001", "", pss=1024, private_dirty=512)),
                              (20, mapping("000000000002", "/app", pss=2048,
                                           private_clean=1024))):
                write_process(proc, pid, text)
            self.assertEqual(process_memory_breakdown_mb({20, 10}, proc), {
                "pss": 3.0, "private_anonymous": 0.5, "private_file": 1.0, "shared": 1.5,
            })

    def test_unreadable_process_prevents_a_partial_total(self):
        with tempfile.TemporaryDirectory() as tmp:
            proc = Path(tmp)
            write_process(proc, 10, mapping("000000000001", "", pss=1024))
            with self.assertRaises(FileNotFoundError):
                process_memory_breakdown_mb({10, 20}, proc)

    def test_pid_identity_change_prevents_a_mixed_process_sample(self):
        with tempfile.TemporaryDirectory() as tmp:
            proc = Path(tmp)
            write_process(proc, 10, mapping("000000000001", "", pss=1024))
            with patch("checkpoint_samplers.stat_start_time", side_effect=[123, 456]):
                with self.assertRaisesRegex(OSError, "changed during smaps read"):
                    process_memory_breakdown_mb({10}, proc)

    def test_malformed_proc_stat_is_a_missing_breakdown(self):
        with tempfile.TemporaryDirectory() as tmp:
            proc = Path(tmp)
            write_process(proc, 10, mapping("000000000001", "", pss=1024))
            (proc / "10/stat").write_text("10 (truncated) S\n")
            with self.assertRaisesRegex(ValueError, "malformed proc stat"):
                process_memory_breakdown_mb({10}, proc)


if __name__ == "__main__":
    unittest.main()
