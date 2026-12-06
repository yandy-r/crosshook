"""Targets, stage ratios and verdicts for the real-hardware checkpoint (stdlib only).

Targets come from docs/research/native-ui-migration/README.md §9.2 (Desktop E1/E3 and
Deck E2-D/E2-G columns); the per-release ratios and required gates from §9.4.
"""
from __future__ import annotations

import math
import re

SCHEMA = "crosshook-hardware-checkpoint/1"
ENVIRONMENTS = ("E1", "E2-D", "E2-G")
TAG = re.compile(r"^v(\d+)\.(\d+)\.(\d+)(?:-(alpha|beta|rc)\.(\d+))?$")
STATUSES = ("pass", "fail", "not_measured", "not_applicable", "informational")
# The v0.6.1 x86_64 bundle installed 32,210,944 bytes (release.yml measures the same).
V061_INSTALLED_MB = 32210944 / 1048576
DECK = ("E2-D", "E2-G")
G3_MEMORY_ROWS = {
    "private_anonymous": "G3-private-anonymous",
    "private_file": "G3-private-file-backed",
    "shared": "G3-shared",
}


def parse_tag(tag: str) -> dict:
    """Stage (alpha, beta, rc or final) and pre-release number of a release tag."""
    match = TAG.fullmatch(tag)
    if not match:
        raise ValueError(f"tag {tag!r} is not vX.Y.Z or vX.Y.Z-(alpha|beta|rc).N")
    return {"tag": tag, "stage": match.group(4) or "final", "number": int(match.group(5) or 0)}


# Plan §9.4, per stage: (gates, {environment: ratio}). An environment missing from the
# map has no gate at that stage; its checkpoint is recorded but nothing is required.
BASE = {"G1", "G2", "G3", "G4", "G7"}
ALL = {"G1", "G2", "G3", "G4", "G5", "G6", "G7", "G8", "G10"}


def _plan(stage: str, number: int) -> tuple[set[str], dict[str, float]]:
    if stage == "alpha" and number <= 1:  # within 2x on E1; installed delta <= +30 MB
        return BASE | {"G10-delta"}, {"E1": 2.0}
    if stage == "alpha":  # alpha.2, alpha.3: within 1.5x on E1 and E2-D
        return BASE, {"E1": 1.5, "E2-D": 1.5}
    if stage == "beta" and number <= 1:  # targets on E1, within 1.25x on E2-D; adds G8
        return BASE | {"G8"}, {"E1": 1.0, "E2-D": 1.25}
    if stage == "beta":  # beta.2+: adds G5 (gamepad) and Deck idle power within 1.25x
        return BASE | {"G5", "G8"}, {"E1": 1.0, "E2-D": 1.25, "E2-G": 1.25}
    return ALL, {"E1": 1.0, "E2-D": 1.0, "E2-G": 1.0}  # rc and final: G1-G10 pass


def policy(tag: str, env: str) -> dict:
    """The ratio every required metric must stay within and the required gate IDs for ``env``."""
    if env not in ENVIRONMENTS:
        raise ValueError(f"unknown environment {env!r}")
    parsed = parse_tag(tag)
    gates, ratios = _plan(parsed["stage"], parsed["number"])
    if env not in ratios:
        return {**parsed, "ratio_limit": 1.0, "required_gates": []}
    return {**parsed, "ratio_limit": ratios[env], "required_gates": sorted(gates)}


def _interval_ms(refresh_hz: float | None) -> float | None:
    return round(1000 / refresh_hz, 3) if refresh_hz else None


def targets(env: str, refresh_hz: float | None) -> dict[str, tuple[float | None, str]]:
    """Metric key -> (target, unit). ``None`` means no numeric target on this environment."""
    deck = env in DECK
    frame = _interval_ms(refresh_hz)
    return {
        "G1": (900 if deck else 500, "ms"),
        "G2": (400 if deck else 250, "ms"),
        "G3": (120, "MB"),
        **{key: (None, "MB") for key in G3_MEMORY_ROWS.values()},
        "G4": (16.7 if deck else 8.3, "ms"),
        "G5-keystroke": (40 if deck else 25, "ms"),
        "G5-dpad": ((2 if deck else 1) * frame if frame else None, "ms"),
        "G5-route": (80 if deck else 50, "ms"),
        "G6": (0, "stalls"),
        "G7-cpu": (0.3 if deck else 0.2, "%"),
        "G7-wakeups": (2, "per_s"),
        "G7-gpu-busy": (1 if deck else None, "%"),
        # Periodic presentation or near-constant wakeups while idle (bench_headless's two idle
        # signals) fail G7 even inside the CPU and wakeup budgets: no fixed-rate ticks.
        "G7-idle-activity": (0, "signals"),
        "G8-frame": (frame, "ms"),
        "G8-growth": (15, "MB"),
        "G10-binary": (25, "MB"),
        "G10-bundle": (12, "MB"),
        "G10-installed": (40, "MB"),
        "G10-delta": (30, "MB"),
        # G4's pacing criteria (§9.2: frames over 1.5 intervals < 0.5 %, dropped < 1 %), reported with a
        # verdict but outside every stage's required gates; the gate is the scroll p95 (G4).
        "frame-pacing-mangohud": (0.5, "%"),
        "frame-pacing-duplicates": (1.0, "%"),
        # The §9.2 D-pad step target is the synthetic G5-dpad row; the real pad path has no target yet.
        "gamepad-to-focus": (None, "ms"),
    }


BUNDLE_KEYS = ("G10-bundle", "G10-installed", "G10-delta")


def gate_of(key: str) -> str:
    return key.split("-", 1)[0] if key != "G10-delta" else "G10-delta"


def subject_of(key: str) -> str:
    """The subject a gated metric is measured on: the bundle for package sizes, else the native UI."""
    return "bundle" if key in BUNDLE_KEYS else "native"


def is_required(key: str, subject: str, target: float | None, stage: dict) -> bool:
    """Only native-UI and bundle rows gate; a row with no target here (gpu_busy on a desktop) never does."""
    return subject in ("native", "bundle") and target is not None and gate_of(key) in stage["required_gates"]


def expected_rows(env: str, refresh_hz: float | None, stage: dict) -> dict[str, float]:
    """Every gated metric key a checkpoint must carry, with its canonical target."""
    return {key: target for key, (target, _unit) in targets(env, refresh_hz).items()
            if is_required(key, subject_of(key), target, stage)}


def metric(key: str, subject: str, value: float | None, *, env: str, refresh_hz: float | None,
           stage: dict, source: str, reason: str | None = None) -> dict:
    """One metric row with its target, ratio and verdict against the stage ratio."""
    target, unit = targets(env, refresh_hz)[key]
    gate = gate_of(key)
    required = is_required(key, subject, target, stage)
    row = {"key": key, "gate": gate, "subject": subject, "unit": unit, "value": value,
           "target": target, "ratio": None, "required": required, "source": source}
    if value is None:
        row["status"] = "not_measured"
        row["reason"] = reason or "not measured on this host"
        return row
    if not math.isfinite(value):
        raise ValueError(f"{key}: value must be finite")
    if target is None:
        row["status"] = "informational"
        row["reason"] = reason or "no numeric target on this environment"
        return row
    limit = limit_of(key, target, stage)
    if target == 0:
        row["ratio"] = 0.0 if value == 0 else math.inf
    else:
        row["ratio"] = round(value / target, 3)
    row["status"] = "pass" if value <= limit else "fail"
    row["limit"] = round(limit, 3)
    if row["ratio"] == math.inf:
        row["ratio"] = None
    return row


def limit_of(key: str, target: float, stage: dict) -> float:
    """A delta budget is absolute (+30 MB), not scaled by the stage ratio."""
    return target if key == "G10-delta" else target * stage["ratio_limit"]


def not_measured(key: str, subject: str, reason: str, *, env: str, refresh_hz: float | None,
                 stage: dict) -> dict:
    return metric(key, subject, None, env=env, refresh_hz=refresh_hz, stage=stage,
                  source="none", reason=reason)


def not_applicable(name: str, reason: str) -> dict:
    """A collector the plan names that does not apply to this environment (no gate)."""
    return {"key": name, "gate": name, "subject": "host", "unit": None, "value": None,
            "target": None, "ratio": None, "required": False, "source": "none",
            "status": "not_applicable", "reason": reason}


def overall(metrics: list[dict]) -> str:
    required = [row for row in metrics if row["required"]]
    if any(row["status"] == "fail" for row in required):
        return "failed"
    if any(row["status"] != "pass" for row in required):
        return "incomplete"
    return "passed"


def missing_required(metrics: list[dict], stage: dict) -> list[str]:
    present = {row["gate"] for row in metrics if row["required"]}
    return sorted(set(stage["required_gates"]) - present)
