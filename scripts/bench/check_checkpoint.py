"""Validate a hardware checkpoint JSON for a release tag (stdlib only).

Exit 0 when the file matches checkpoint.schema.json structurally, names the tag and the
environment (the file stem, so E1.json is E1), carries every gated row the canonical tables
require with the canonical targets, contains no local paths and, for an rc or final tag, has
status "passed". Exit 1 otherwise.
"""
from __future__ import annotations

import argparse
import json
import math
import re
import sys
from pathlib import Path

from checkpoint_metrics import (ENVIRONMENTS, G3_MEMORY_ROWS, SCHEMA, STATUSES, expected_rows,
                                gate_of, is_required, limit_of, overall, policy, targets)

TOP = {"schema": str, "tag": str, "stage": str, "ratio_limit": (int, float), "required_gates": list,
       "environment": str, "commit": (str, type(None)), "captured_at": str, "host": dict,
       "builds": dict, "samplers": (dict, type(None)), "metrics": list, "status": str}
ROW = {"key": str, "gate": str, "subject": str, "unit": (str, type(None)),
       "value": (int, float, type(None)), "target": (int, float, type(None)),
       "ratio": (int, float, type(None)), "required": bool, "source": str, "status": str}
SUBJECTS = ("native", "classic", "bundle", "host")
G3_INFORMATIONAL = set(G3_MEMORY_ROWS.values())
# The JSON is a public release asset: no home, temp or runtime paths of the capturing host.
LOCAL_PATH = re.compile(r"(?:^|[^\w.-])/(?:home|tmp|run|root|Users|var/home|var/tmp|mnt|media)/")


def _strings(value: object, where: str):
    if isinstance(value, str):
        yield where, value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield from _strings(item, f"{where}.{key}")
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from _strings(item, f"{where}[{index}]")


def _same(a: float | None, b: float | None) -> bool:
    return a is None and b is None or a is not None and b is not None and math.isclose(a, b, abs_tol=1e-6)


def _type_errors(data: dict, spec: dict, where: str) -> list[str]:
    errors = []
    for key, kind in spec.items():
        kinds = kind if isinstance(kind, tuple) else (kind,)
        if key not in data:
            errors.append(f"{where}: missing {key}")
        elif isinstance(data[key], bool) and bool not in kinds:
            errors.append(f"{where}.{key}: boolean where a number or string is expected")
        elif not isinstance(data[key], kinds):
            errors.append(f"{where}.{key}: wrong type {type(data[key]).__name__}")
    return errors


def validate(report: object, tag: str, env: str) -> list[str]:
    """Every problem found; an empty list means the checkpoint is acceptable for ``tag`` on ``env``."""
    if not isinstance(report, dict):
        return ["checkpoint is not a JSON object"]
    errors = _type_errors(report, TOP, "checkpoint")
    if errors:
        return errors
    errors = [f"{where}: local path in a published checkpoint" for where, text in _strings(report, "checkpoint")
              if LOCAL_PATH.search(text)]
    if report["environment"] != env:
        errors.append(f"checkpoint is for {report['environment']!r}, but the file is for {env!r}")
    if "native" in report and report["native"] is not None:
        native = report["native"]
        adapter = native.get("adapter") if isinstance(native, dict) else None
        if not isinstance(native, dict) or set(native) != {"adapter"}:
            errors.append("native: needs exactly one adapter field")
        elif (not isinstance(adapter, dict) or not adapter.get("name") or
                set(adapter) != {"name", "backend", "driver"} or any(
                    value is not None and (not isinstance(value, str) or not value)
                    for value in adapter.values())):
            errors.append("native.adapter: needs a name and nullable backend and driver strings")
    stage = policy(tag, env)
    refresh = report["host"].get("refresh_hz")
    if isinstance(refresh, bool) or not isinstance(refresh, (int, float)) or not refresh > 0:
        # Frame-interval gates (G5-dpad, G8-frame) are defined by it; never let them drop out.
        return errors + ["host.refresh_hz: must be a positive number"]
    table = targets(env, refresh)
    if report["schema"] != SCHEMA:
        errors.append(f"schema is {report['schema']!r}, expected {SCHEMA!r}")
    if report["tag"] != tag:
        errors.append(f"checkpoint is for {report['tag']}, not {tag}")
    if report["environment"] not in ENVIRONMENTS:
        errors.append(f"unknown environment {report['environment']!r}")
    if report["stage"] != stage["stage"] or report["ratio_limit"] != stage["ratio_limit"]:
        errors.append("stage or ratio_limit does not match the tag and environment")
    if sorted(report["required_gates"]) != stage["required_gates"]:
        errors.append("required_gates does not match the tag")
    for name, build in report["builds"].items():
        # Published as a release asset: a file name only, never a local path.
        file = build.get("file") if isinstance(build, dict) else None
        if not isinstance(build, dict) or "file" not in build or (file is not None and (
                not isinstance(file, str) or "/" in file)):
            errors.append(f"builds.{name}: needs a bare file name (no path)")
    for index, row in enumerate(report["metrics"]):
        where = f"metrics[{index}]"
        if not isinstance(row, dict):
            errors.append(f"{where}: not an object")
            continue
        row_errors = _type_errors(row, ROW, where)
        errors += row_errors
        if row_errors:
            continue
        if row["status"] not in STATUSES:
            errors.append(f"{where}: unknown status {row['status']!r}")
        if row["subject"] not in SUBJECTS:
            errors.append(f"{where}: unknown subject {row['subject']!r}")
        if row["status"] in ("not_measured", "not_applicable") and (row["value"] is not None or not row.get("reason")):
            errors.append(f"{where}: {row['status']} needs a reason and no value")
        if row["status"] in ("pass", "fail") and (row["value"] is None or row["target"] is None):
            errors.append(f"{where}: a verdict needs a value and a target")
        for field in ("value", "target", "ratio"):
            if isinstance(row[field], float) and not math.isfinite(row[field]):
                errors.append(f"{where}.{field}: not finite")
        if row["key"] in G3_INFORMATIONAL:
            if (row["gate"], row["subject"], row["unit"], row["target"], row["ratio"], row["required"]) != (
                    "G3", "native", "MB", None, None, False):
                errors.append(f"{where}: malformed informational G3 memory row")
            if row["status"] not in ("informational", "not_measured"):
                errors.append(f"{where}: G3 memory rows are informational or not_measured")
            if row["status"] == "informational" and (row["value"] is None or row["value"] < 0):
                errors.append(f"{where}: an informational G3 memory row needs a nonnegative value")
        elif row["key"] in table:
            target = table[row["key"]][0]
            if row["gate"] != gate_of(row["key"]):
                errors.append(f"{where}: gate {row['gate']!r} is not {gate_of(row['key'])!r}")
            if not _same(row["target"], target):
                errors.append(f"{where}: target {row['target']} is not the canonical {target}")
            if row["status"] == "informational" and target is not None:
                errors.append(f"{where}: a metric with a target needs a verdict, not informational")
            if row["required"] != is_required(row["key"], row["subject"], target, stage):
                errors.append(f"{where}: required flag does not follow from the gate and stage")
        elif row["required"] or row["subject"] != "host":
            errors.append(f"{where}: {row['key']!r} is not a gated metric, so it must be a host row")
        if row["required"] and row["subject"] not in ("native", "bundle"):
            errors.append(f"{where}: a required row must be native or bundle")
        if row["status"] in ("pass", "fail") and row["value"] is not None and row["target"] is not None:
            limit = limit_of(row["key"], row["target"], stage)
            if (row["value"] <= limit) != (row["status"] == "pass"):
                errors.append(f"{where}: status {row['status']} contradicts value {row['value']} and limit {limit}")
    if isinstance(report.get("native"), dict):
        keys = [row.get("key") for row in report["metrics"] if isinstance(row, dict)]
        for key in sorted(G3_INFORMATIONAL):
            if keys.count(key) != 1:
                errors.append(f"native checkpoint needs exactly one {key} row")
    if errors:
        return errors
    required = [row["key"] for row in report["metrics"] if row["required"]]
    for key in expected_rows(env, refresh, stage):
        if key not in required:
            errors.append(f"required metric {key} has no row")
    for key in sorted({key for key in required if required.count(key) > 1}):
        errors.append(f"required metric {key} appears more than once")
    if report["status"] != overall(report["metrics"]):
        errors.append(f"status {report['status']} does not follow from the metrics")
    if stage["stage"] in ("rc", "final") and report["status"] != "passed":
        errors.append(f"{tag} needs a passing checkpoint; this one is {report['status']}")
    return errors


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True)
    parser.add_argument("--env", choices=ENVIRONMENTS,
                        help="environment the file is for (default: the file stem, so E1.json is E1)")
    parser.add_argument("checkpoint", type=Path)
    args = parser.parse_args(argv)
    env = args.env or args.checkpoint.stem
    report = None
    try:
        if env not in ENVIRONMENTS:
            raise ValueError(f"file name {args.checkpoint.name} names no environment; use --env")
        report = json.loads(args.checkpoint.read_text())
        errors = validate(report, args.tag, env)
    except (OSError, ValueError, TypeError, KeyError, AttributeError, OverflowError) as error:
        errors = [f"invalid checkpoint: {type(error).__name__}: {error}"]
    for error in errors:
        print(f"::error::{args.checkpoint}: {error}", file=sys.stderr)
    if not errors:
        print(f"{args.checkpoint}: {report['status']} for {args.tag}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
