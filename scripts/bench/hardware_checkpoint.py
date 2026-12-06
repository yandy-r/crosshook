"""Real-hardware perf checkpoint for every pre-release (M1-52). Run through hardware-checkpoint.sh.

Live mode runs the native UI through the headless runner on the host display, Classic
through run.sh (CSV metrics that need no KWin) and the G10 size check, then assembles
``<tag>/<env>.json`` plus a Markdown summary. ``--from-results DIR`` assembles the same
files from captures already on disk. A metric this host cannot measure is recorded as
``not_measured`` with the reason; nothing is estimated.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import math
import shutil
import statistics
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

from checkpoint_metrics import (ENVIRONMENTS, G3_MEMORY_ROWS, SCHEMA, V061_INSTALLED_MB, metric,
                                missing_required, not_applicable, not_measured, overall, policy)
from checkpoint_collectors import input_rows, run_input
from checkpoint_samplers import host_inventory

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
KEYSTROKE = ("search_ms", "toggle_favorite_ms", "toggle_optimization_ms")
INPUT_KEYS = ("frame-pacing-mangohud", "frame-pacing-duplicates", "gamepad-to-focus")
NO_INPUT = "the native input collectors did not run (live mode on a KWin or Hyprland session; see the runbook)"
DEFAULT_REASONS = {"G4": NO_INPUT, "G6": NO_INPUT}


def p95(values: list[float]) -> float | None:
    """Nearest-rank p95; None for an empty series, which the row then records as not_measured."""
    return sorted(values)[math.ceil(len(values) * 0.95) - 1] if values else None


def median(values: list[float]) -> float | None:
    return statistics.median(values) if values else None


def sha256(path: Path | None) -> str | None:
    if not path or not path.is_file():
        return None
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        for chunk in iter(lambda: handle.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def git_commit() -> str | None:
    try:
        return subprocess.run(["git", "-C", str(ROOT), "rev-parse", "HEAD"], capture_output=True,
                              text=True, check=True).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def read_csv(path: Path) -> list[dict]:
    with path.open(newline="") as handle:
        return list(csv.DictReader(handle))


NATIVE_KEYS = ("G1", "G2", "G3", "G5-keystroke", "G5-dpad", "G5-route", "G7-cpu", "G7-wakeups",
               "G7-idle-activity", "G8-frame", "G8-growth")
IDLE_SIGNALS = ("idle_periodic_present", "idle_sustained_wakeups")


def _native_details(attempt: dict) -> dict | None:
    """Selected adapter from a new runner result; absent for legacy raw captures."""
    if "adapter" not in attempt:
        return None
    adapter = attempt["adapter"]
    if not isinstance(adapter, dict) or not adapter.get("name"):
        raise ValueError("native runner did not record the selected adapter name; see the raw run")
    fields = {key: adapter.get(key) for key in ("name", "backend", "driver")}
    if any(value is not None and (not isinstance(value, str) or not value)
           for value in fields.values()):
        raise ValueError("native runner recorded an incomplete selected adapter")
    return {"adapter": fields}


def _memory_rows(samples: dict, source: str, ctx: dict) -> list[dict]:
    def row(key: str, value: float | None, reason: str | None = None) -> dict:
        return metric(key, "native", value, source=source, reason=reason, **ctx)

    breakdowns = samples.get("idle_memory_mb")
    pss = samples.get("idle_pss_mb")
    if breakdowns is None:
        reason = "the native runner did not record idle process-tree smaps breakdowns"
        return [row(key, None, reason) for key in G3_MEMORY_ROWS.values()]
    if not isinstance(breakdowns, list) or len(breakdowns) != 2 or len(pss or []) != 2:
        raise ValueError("native idle memory breakdown needs both G3 PSS sampling points")
    if any(item is None for item in breakdowns):
        reason = "the native runner could not read both idle process-tree smaps breakdowns"
        return [row(key, None, reason) for key in G3_MEMORY_ROWS.values()]
    values = {field: [] for field in G3_MEMORY_ROWS}
    for index, breakdown in enumerate(breakdowns):
        if not isinstance(breakdown, dict):
            raise ValueError(f"native idle memory breakdown {index} is not an object")
        parts = []
        for field in G3_MEMORY_ROWS:
            value = breakdown.get(field)
            if isinstance(value, bool) or not isinstance(value, (int, float)) or not math.isfinite(value) or value < 0:
                raise ValueError(f"native idle memory breakdown {index}.{field} is invalid")
            values[field].append(float(value))
            parts.append(value)
        total = breakdown.get("pss")
        if (isinstance(total, bool) or not isinstance(total, (int, float))
                or not math.isfinite(total) or total < 0):
            raise ValueError(f"native idle memory breakdown {index}.pss is invalid")
        if not math.isclose(sum(parts), total, abs_tol=0.01):
            raise ValueError(f"native idle memory breakdown {index} does not sum to its smaps PSS total")
    reason = "memory composition only; G3 remains gated on total PSS"
    return [row(key, median(values[field]), reason) for field, key in G3_MEMORY_ROWS.items()]


def native_rows(results: Path, ctx: dict) -> tuple[list[dict], dict, dict | None]:
    """Metrics from the headless runner's results.json (host display)."""
    def row(key, value, source, reason=None):
        return metric(key, "native", value, source=source, reason=reason, **ctx)

    if not results.is_file():
        return [], {}, None
    report = json.loads(results.read_text())
    attempts = [a for a in report.get("attempts", []) if "samples" in a]
    if not attempts:
        # The runner's error text names local paths (app.log, /tmp roots, sockets); it stays in
        # the raw capture and never reaches the published checkpoint.
        reason = "native runner failed (see the raw capture)"
        return [row(key, None, "native", reason) for key in NATIVE_KEYS], {}, None
    if report.get("display") != "host":
        # The checkpoint exists for real GPU, compositor and input behaviour; a private
        # software-rendered Cage run cannot stand in for it.
        reason = "the native capture was not on the host display (run-headless.sh --display host)"
        return [row(key, None, "native", reason) for key in NATIVE_KEYS], {}, None
    attempt = attempts[-1]
    s = attempt["samples"]
    src = f"run-headless.sh --display host (renderer {report.get('renderer')})"
    # G5 times the runner's synthetic stdin commands (CROSSHOOK_BENCH_HEADLESS=1) to the tagged
    # presentation; it is not real input-to-photon through the input device stack.
    g5 = f"{src}: synthetic stdin command to tagged presentation, not real input-to-photon"
    keystrokes = [value for name in KEYSTROKE if (value := p95(s.get(name, []))) is not None]
    empty = "the runner recorded no samples"
    measured = [
        ("G1", p95(s.get("cold_ready_ms", [])), f"{src}: cold READY p95"),
        ("G2", p95(s.get("warm_ready_ms", [])), f"{src}: warm READY p95"),
        ("G3", median(s.get("idle_pss_mb", [])),
         f"{src}: idle process-tree PSS, 500-profile fixture, start route only"),
        ("G5-keystroke", max(keystrokes) if len(keystrokes) == len(KEYSTROKE) else None,
         f"{g5}; worst keystroke p95"),
        ("G5-dpad", p95(s.get("dpad_ms", [])), f"{g5}; D-pad step p95"),
        ("G5-route", p95(s.get("route_switch_ms", [])), f"{g5}; route switch p95"),
        ("G7-cpu", median(s.get("idle_cpu_percent", [])), f"{src}: pidstat idle CPU"),
        ("G8-frame", p95(s.get("replay_frame_ms", [])), f"{src}: 50k-line replay frame p95"),
        ("G8-growth", median(s.get("replay_growth_mb", [])), f"{src}: replay PSS growth"),
    ]
    rows = [row(key, value, source, None if value is not None else empty) for key, value, source in measured]
    wakeups = s.get("idle_wakeups_per_s") or []
    rows.append(row("G7-wakeups", median(wakeups), f"{src}: perf sched:sched_wakeup",
                    None if wakeups else "perf wakeup counter was skipped"))
    signals = [bool(s[name]) for name in IDLE_SIGNALS if name in s]
    complete = len(signals) == len(IDLE_SIGNALS)
    rows.append(row("G7-idle-activity", float(sum(signals)) if complete else None,
                    f"{src}: idle periodic presentation and sustained wakeups (count present)",
                    None if complete else "the runner recorded no idle activity signals"))
    host = s.get("idle_host", {})
    busy = [card["busy_max_percent"] for card in host.get("gpu_wake", [])
            if card.get("busy_max_percent") is not None]
    rows.append(row("G7-gpu-busy", max(busy) if busy else None, f"{src}: max gpu_busy_percent while idle",
                    None if busy else "no card exposes gpu_busy_percent"))
    rows += _memory_rows(s, f"{src}: idle process-tree /proc/<pid>/smaps", ctx)
    return rows, host, _native_details(attempt)


def classic_rows(directory: Path, ctx: dict) -> list[dict]:
    rows = []
    if (path := directory / "G2.csv").is_file():
        summary = [r for r in read_csv(path) if r.get("iteration") == "summary"]
        if summary and summary[0].get("p95_ms"):
            rows.append(metric("G2", "classic", float(summary[0]["p95_ms"]),
                               source="run.sh G2 (CSV mode) warm READY p95", **ctx))
    if (path := directory / "G3.csv").is_file():
        pss = [float(r["pss_mb"]) for r in read_csv(path) if r.get("status") == "measured"]
        if pss:
            rows.append(metric("G3", "classic", statistics.median(pss),
                               source="run.sh G3 idle process-tree PSS median", **ctx))
    return rows


def size_rows(path: Path, ctx: dict) -> list[dict]:
    if not path.is_file():
        return []
    rows = [r for r in read_csv(path) if r.get("status") == "measured"]
    if not rows:
        return []
    r = rows[0]
    installed = float(r["installed_mb"])
    return [
        metric("G10-binary", "native", float(r["binary_mb"]), source="run.sh G10 stripped binary", **ctx),
        metric("G10-bundle", "bundle", float(r["bundle_mb"]), source="run.sh G10 bundle file", **ctx),
        metric("G10-installed", "bundle", installed, source="run.sh G10 flatpak info --show-size", **ctx),
        metric("G10-delta", "bundle", round(installed - V061_INSTALLED_MB, 3),
               source="installed size minus v0.6.1 (32,210,944 bytes)", **ctx),
    ]


def extra_rows(path: Path, ctx: dict) -> list[dict]:
    """Rows measured outside this script: {"metrics": [{"key", "subject", "value", "source"}]}."""
    if not path.is_file():
        return []
    return [metric(item["key"], item.get("subject", "native"), item["value"],
                   source=item["source"], reason=item.get("reason"), **ctx)
            for item in json.loads(path.read_text())["metrics"]]


def environment_rows(env: str, host: dict, ctx: dict, measured: set[str]) -> list[dict]:
    """The input collectors that did not run, and the Deck-only idle power row."""
    rows = [not_measured(key, "native", NO_INPUT, **ctx) for key in INPUT_KEYS if key not in measured]
    power = host.get("power") or {}
    if env in ("E2-D", "E2-G"):
        if power.get("status") == "measured":
            rows.append({**not_applicable("deck-idle-power", ""), "status": "informational",
                         "value": power["mean_w"], "unit": "W", "reason": None,
                         "source": "upower discharge rate during the native idle window"})
        else:
            rows.append(not_applicable("deck-idle-power", "no discharging battery was sampled"))
    else:
        rows.append(not_applicable("deck-idle-power", "Deck-only measurement"))
    return rows


def assemble(results: Path, args, host: dict) -> dict:
    stage = policy(args.tag, args.env)
    refresh = args.refresh_hz or host.get("refresh_hz")
    if not refresh or refresh <= 0:
        # G5-dpad and G8-frame are one refresh interval; without the rate they cannot be judged.
        raise ValueError("refresh rate unknown: pass --refresh-hz for the output the window is on")
    ctx = {"env": args.env, "refresh_hz": refresh, "stage": stage}
    native, idle_host, native_details = native_rows(results / "native/results.json", ctx)
    metrics = native + classic_rows(results / "classic", ctx) + size_rows(results / "size/G10.csv", ctx)
    metrics += input_rows(results, ctx, host.get("compositor") or "unknown")
    metrics += extra_rows(results / "extra.json", ctx)
    measured = {row["key"] for row in metrics if row["subject"] in ("native", "bundle")}
    for key in (*NATIVE_KEYS, "G7-gpu-busy", "G4", "G6", "G10-binary", "G10-bundle", "G10-installed",
                "G10-delta"):
        if key not in measured:
            subject = "bundle" if key in ("G10-bundle", "G10-installed", "G10-delta") else "native"
            reason = DEFAULT_REASONS.get(key.split("-")[0], f"{key} was not captured in this run")
            metrics.append(not_measured(key, subject, reason, **ctx))
    metrics += environment_rows(args.env, idle_host, ctx, measured)
    gaps = missing_required(metrics, stage)
    if gaps:
        raise ValueError(f"required gates without a row: {gaps}")
    # File names only: the JSON is published as a release asset, so no local paths.
    builds = {name: {"file": Path(path).name if path else None, "sha256": sha256(path)}
              for name, path in (("native", args.native_binary), ("classic", args.classic_binary),
                                 ("bundle", args.bundle))}
    return {
        "schema": SCHEMA, "tag": args.tag, "stage": stage["stage"], "ratio_limit": stage["ratio_limit"],
        "required_gates": stage["required_gates"], "environment": args.env, "commit": git_commit(),
        "captured_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": {**host, "refresh_hz": refresh}, "native": native_details, "builds": builds,
        "samplers": idle_host or None, "metrics": metrics, "status": overall(metrics),
    }


def summary_markdown(report: dict) -> str:
    lines = [f"# Hardware checkpoint {report['tag']} on {report['environment']}", "",
             f"Status: **{report['status']}**. Stage `{report['stage']}`; required gates on "
             f"{report['environment']}: {', '.join(report['required_gates']) or 'none at this stage'}, each "
             f"within {report['ratio_limit']}× of its target. Commit `{(report['commit'] or 'unknown')[:8]}`, "
             f"captured {report['captured_at']}.", "",
             f"Host: kernel `{report['host']['kernel']}`, compositor `{report['host']['compositor']}`, "
             f"refresh {report['host']['refresh_hz']} Hz, NVIDIA driver {report['host'].get('nvidia_driver')}.", "",
             "| Metric | Subject | Value | Target | Ratio | Required | Status |",
             "| ------ | ------- | ----- | ------ | ----- | -------- | ------ |"]
    adapter = (report.get("native") or {}).get("adapter")
    if adapter:
        name, backend, driver = (adapter[field] or "unknown" for field in ("name", "backend", "driver"))
        lines[5:5] = [
            f"Native adapter: `{name}` (backend `{backend}`, driver `{driver}`).",
            "",
        ]
    for row in report["metrics"]:
        value = "—" if row["value"] is None else f"{row['value']:.2f} {row['unit'] or ''}".strip()
        target = "—" if row["target"] is None else f"{row['target']:g}"
        ratio = "—" if row["ratio"] is None else f"{row['ratio']:.2f}"
        status = row["status"] + (f" ({row['reason']})" if row.get("reason") else "")
        lines.append(f"| {row['key']} | {row['subject']} | {value} | {target} | {ratio} | "
                     f"{'yes' if row['required'] else 'no'} | {status} |")
    return "\n".join(lines) + "\n"


def write(report: dict, out: Path, env: str) -> tuple[Path, Path]:
    out.mkdir(parents=True, exist_ok=True)
    json_path, md_path = out / f"{env}.json", out / f"{env}.md"
    json_path.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
    md_path.write_text(summary_markdown(report))
    return json_path, md_path


def run_live(args, raw: Path) -> None:
    """Capture every metric this host can measure into the --from-results layout under ``raw``."""
    raw.mkdir(parents=True, exist_ok=False)
    fixtures = args.fixtures
    if fixtures is None:
        fixtures = raw / "fixtures"
        subprocess.run([str(args.generator), "--seed", "42", "--out", str(fixtures)], check=True, timeout=120)
    native = [str(HERE / "run-headless.sh"), "--display", "host", "--out", str(raw / "native"),
              "--binary", str(args.native_binary), "--generator", str(args.generator)]
    if args.perf_sudo:
        native.append("--perf-sudo")
    subprocess.run(native, check=False)
    if not args.skip_input:
        run_input(raw, args.native_binary, fixtures, args.env, args.refresh_hz or host_inventory().get("refresh_hz"))
    bench = [str(HERE / "run.sh"), "--env", args.env]
    if not args.skip_classic:
        target = ["--flatpak", "--branch", "master"] if args.classic_flatpak else ["--binary", str(args.classic_binary)]
        for metric_id, extra in (("G2", ["--iterations", "10"]), ("G3", [])):
            subprocess.run([*bench, "--variant", "B", "--output", str(raw / "classic-run"), "--metric", metric_id,
                            *extra, *target, "--fixtures", str(fixtures)], check=True)
        (raw / "classic").mkdir()
        for name in ("G2.csv", "G3.csv"):
            shutil.copy(raw / "classic-run" / "B" / args.env / name, raw / "classic" / name)
    if args.bundle:
        subprocess.run([*bench, "--variant", "C", "--output", str(raw / "size-run"), "--metric", "G10",
                        "--binary", str(args.native_binary), "--bundle", str(args.bundle),
                        "--runtime-delta-mb", "0"], check=True)
        (raw / "size").mkdir()
        shutil.copy(raw / "size-run" / "C" / args.env / "G10.csv", raw / "size" / "G10.csv")


def parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--env", choices=ENVIRONMENTS, required=True)
    p.add_argument("--tag", required=True, help="release tag, for example v0.7.0-alpha.1")
    p.add_argument("--out", type=Path, required=True, help="checkpoint directory, normally "
                   "docs/internal/perf/checkpoints/<tag>")
    p.add_argument("--from-results", type=Path, help="assemble from captured results instead of running")
    p.add_argument("--raw", type=Path, help="live mode: new directory for raw captures, outside the repository")
    p.add_argument("--native-binary", type=Path)
    p.add_argument("--classic-binary", type=Path)
    p.add_argument("--classic-flatpak", action="store_true", help="run Classic from the installed Flatpak")
    p.add_argument("--bundle", type=Path)
    p.add_argument("--fixtures", type=Path)
    p.add_argument("--generator", type=Path)
    p.add_argument("--refresh-hz", type=float, help="override the detected refresh rate")
    p.add_argument("--skip-classic", action="store_true")
    p.add_argument("--skip-input", action="store_true", help="skip the input-driven native collectors "
                   "(G4 scroll and frame pacing, G6 stalls, gamepad-to-focus)")
    p.add_argument("--perf-sudo", action="store_true")
    return p


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    policy(args.tag, args.env)
    host = host_inventory()
    if args.from_results:
        results = args.from_results
    else:
        if not args.native_binary or not args.generator:
            parser().error("live mode needs --native-binary and --generator")
        if not args.skip_classic and not (args.classic_binary or args.classic_flatpak):
            parser().error("live mode needs --classic-binary, --classic-flatpak or --skip-classic")
        if not args.raw:
            parser().error("live mode needs --raw (outside the repository)")
        results = args.raw
        run_live(args, results)
    report = assemble(results, args, host)
    json_path, md_path = write(report, args.out, args.env)
    print(json_path)
    print(md_path)
    print(f"status: {report['status']}")
    return 0 if report["status"] != "failed" else 1


if __name__ == "__main__":
    sys.exit(main())
