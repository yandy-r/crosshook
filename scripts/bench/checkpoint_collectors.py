"""The checkpoint's input-driven native collectors: G4 scroll with frame pacing, G6 stalls and
gamepad-to-focus latency, captured through run.sh on the host compositor (KWin or Hyprland).

Live mode runs three presentation captures of the native UI (`run_input`) and copies their results
into ``<raw>/native-input/``; `input_rows` turns that directory into checkpoint rows. A capture that
fails leaves ``<metric>.error`` with its error code (never its text, which can name local paths),
and the rows say so instead of carrying a value.
"""
from __future__ import annotations

import csv
import json
import re
import shutil
import subprocess
from pathlib import Path

import bench_compositor
from checkpoint_metrics import metric, not_measured

HERE = Path(__file__).resolve().parent
DIR = "native-input"
G4_SCENARIOS = ("library_grid", "console_fast")
G4_ITERATIONS = 3
G6_ITERATIONS = 2
GAMEPAD_ITERATIONS = 2
GAMEPAD_TRIALS = 20
CAPTURE_TIMEOUT_S = 1800
TERM_GRACE_S = 60  # after a timeout, for bench.py's SIGTERM handler to stop the app and remove its root
PACING_KWIN = "frame pacing needs a Hyprland session (the recording region's monitor scale is read through hyprctl)"
_CODE = re.compile(r"^([A-Z][A-Z0-9_]{2,40})(?::|$)", re.MULTILINE)
# name: (metric, extra run.sh arguments, files to keep as {kept name: name in the output or raw dir})
CAPTURES = {
    "G4": ("G4", ["--scenario", ",".join(G4_SCENARIOS), "--iterations", str(G4_ITERATIONS)],
           {"G4.csv": "G4.csv", "G4-pacing.csv": "observations/G4-pacing.csv"}),
    "G6": ("G6", ["--iterations", str(G6_ITERATIONS)], {"G6.csv": "G6.csv"}),
    "gamepad": ("G5", ["--scenario", "library_gamepad", "--iterations", str(GAMEPAD_ITERATIONS),
                       "--trials", str(GAMEPAD_TRIALS)], {"G5-gamepad.csv": "G5.csv"}),
}


def error_code(stderr: str) -> str:
    """The last error code a failed run.sh printed (`DISCARD_RATE`, `MISSING_TOOL`, ...); a Python
    traceback is `RUNNER_CRASHED`, and notices are not errors."""
    if "Traceback (most recent call last)" in stderr:
        return "RUNNER_CRASHED"
    codes = [code for code in _CODE.findall(stderr) if code != "BENCH_NOTICE"]
    return codes[-1] if codes else "UNKNOWN_FAILURE"


def run_input(raw: Path, binary: Path, fixtures: Path, env: str, refresh_hz: float | None) -> None:
    """Run every capture into ``raw/native-input``; a failed one records its error code and the next runs.

    The G4 scroll adds `--frame-pacing` on Hyprland only (the only backend that reports the monitor
    scale the recording needs); elsewhere it runs without, and ``G4-pacing.skipped`` says why.
    Without a refresh rate nothing runs: every capture records `REFRESH_UNKNOWN`.
    """
    out = raw / DIR
    out.mkdir()
    if refresh_hz is None:
        for name in CAPTURES:
            (out / f"{name}.error").write_text("REFRESH_UNKNOWN\n")
        return
    pacing = bench_compositor.planned_name() == "hyprland"
    if not pacing:
        (out / "G4-pacing.skipped").write_text(PACING_KWIN + "\n")
    for name, (metric_id, extra, keep) in CAPTURES.items():
        if name == "G4":
            extra = [*extra, "--frame-pacing"] if pacing else extra
            keep = keep if pacing else {"G4.csv": keep["G4.csv"]}
        run_out = raw / f"{name}-run"
        command = [str(HERE / "run.sh"), "--variant", "C-gpui", "--env", env, "--metric", metric_id,
                   "--collect", "presentation", "--binary", str(binary), "--fixtures", str(fixtures),
                   "--refresh-hz", f"{refresh_hz:g}", "--output", str(run_out), *extra]
        done = _capture(command)
        if done is None:
            (out / f"{name}.error").write_text("CAPTURE_TIMEOUT\n")
            continue
        (raw / f"{name}-run.log").write_text(done.stdout + done.stderr)
        if done.returncode != 0:
            (out / f"{name}.error").write_text(error_code(done.stderr) + "\n")
            continue
        try:
            meta = json.loads((run_out / "C-gpui" / env / "meta.json").read_text())
            for kept, source in keep.items():
                base = Path(meta["raw_dir"]) if source.startswith("observations/") else run_out / "C-gpui" / env
                shutil.copy(base / source, out / kept)
        except (OSError, ValueError, KeyError, TypeError):
            (out / f"{name}.error").write_text("RESULT_MISSING\n")


def _capture(command: list[str]) -> subprocess.CompletedProcess | None:
    """Run one capture; None when it outlived CAPTURE_TIMEOUT_S.

    A late runner gets SIGTERM first, which bench.py handles like an abort (it stops the app, which
    runs in its own session, and the recorder, and removes its isolated root), so the next capture
    does not meet a surviving instance. Only a runner still alive TERM_GRACE_S later is killed.
    """
    proc = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        stdout, stderr = proc.communicate(timeout=CAPTURE_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        proc.terminate()
        try:
            proc.communicate(timeout=TERM_GRACE_S)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.communicate()
        return None
    return subprocess.CompletedProcess(command, proc.returncode, stdout, stderr)


def _rows(path: Path) -> list[dict]:
    with path.open(newline="") as handle:
        return list(csv.DictReader(handle))


def _failure(directory: Path, name: str, what: str) -> str:
    error = directory / f"{name}.error"
    if error.is_file():
        return f"the {what} capture failed ({error.read_text().strip()[:40]})"
    return f"the {what} capture was not run"


def input_rows(results: Path, ctx: dict, compositor: str) -> list[dict]:
    """G4, G6, frame pacing, duplicate frames and gamepad-to-focus from ``results/native-input``."""
    directory = results / DIR
    if not directory.is_dir():
        return []
    src = f"run.sh --collect presentation on {compositor}"
    rows = []
    g4 = directory / "G4.csv"
    scenarios = [row for row in _rows(g4) if row.get("p95_ms")] if g4.is_file() else []
    if scenarios:
        worst = max(scenarios, key=lambda row: float(row["p95_ms"]))
        rows.append(metric("G4", "native", float(worst["p95_ms"]), source=(
            f"{src}: worst scroll p95 of {','.join(row['scenario'] for row in scenarios)} "
            f"({worst['scenario']}), {G4_ITERATIONS} iterations, wheel every 4 ms"), **ctx))
    else:
        rows.append(not_measured("G4", "native", _failure(directory, "G4", "G4 scroll"), **ctx))
    rows += pacing_rows(directory, ctx, src)
    g6 = directory / "G6.csv"
    g6_row = _rows(g6)[0] if g6.is_file() else None
    if g6_row is not None and g6_row.get("status") != "captured":
        rows.append(not_measured("G6", "native", "a stall log hit its 10,000-line cap, so the count is a "
                                 "lower bound (see the raw capture)", **ctx))
    elif g6_row is not None:
        row = g6_row
        rows.append(metric("G6", "native", float(row["stalls_over_16ms"]), source=(
            f"{src}: UI-thread updates over 16 ms ({row['stalls_over_50ms']} over 50 ms) in "
            f"{float(row['duration_s']):.0f} s of library_grid and library_search, bench stall log"), **ctx))
    else:
        rows.append(not_measured("G6", "native", _failure(directory, "G6", "G6 stall"), **ctx))
    pad = directory / "G5-gamepad.csv"
    pad_row = _rows(pad)[0] if pad.is_file() else None
    if pad_row is not None and pad_row.get("status") != "captured":
        rows.append(not_measured("gamepad-to-focus", "native", (
            f"over 10 % of the presses were not measured ({pad_row['ambiguous']} ambiguous, "
            f"{pad_row['early']} early, {pad_row['timeout']} timed out against {pad_row['measured']} "
            "measured), so the percentile would hide them"), **ctx))
    elif pad_row is not None:
        row = pad_row
        rows.append(metric("gamepad-to-focus", "native", float(row["p95_ms"]), source=(
            f"{src}: uinput D-pad press to the presented focus change p95, {row['measured']} trials, "
            "production Library cards"), **ctx))
    else:
        rows.append(not_measured("gamepad-to-focus", "native", _failure(directory, "gamepad", "gamepad"), **ctx))
    return rows


def pacing_rows(directory: Path, ctx: dict, src: str) -> list[dict]:
    """MangoHud frame pacing and recorded duplicates, pooled over the G4 scenarios and iterations."""
    path = directory / "G4-pacing.csv"
    rows = _rows(path) if path.is_file() else []
    frames = sum(int(row["mangohud_frames"]) for row in rows)
    refreshes = sum(int(row["refreshes"]) for row in rows)
    if not rows or not frames or not refreshes:
        skipped = directory / "G4-pacing.skipped"
        if not (directory / "G4.csv").is_file():
            reason = _failure(directory, "G4", "G4 scroll")
        elif skipped.is_file():
            reason = skipped.read_text().strip()[:200]
        else:
            reason = "the G4 capture wrote no frame-pacing rows"
        return [not_measured(key, "native", reason, **ctx)
                for key in ("frame-pacing-mangohud", "frame-pacing-duplicates")]
    over = sum(float(row["over_interval_percent"]) * int(row["mangohud_frames"]) for row in rows) / frames
    repeated = sum(int(row["repeated_refreshes"]) for row in rows)
    video = sum(int(row["video_frames"]) for row in rows)
    duplicates = sum(int(row["video_duplicates"]) for row in rows)
    return [
        metric("frame-pacing-mangohud", "native", round(over, 3), source=(
            f"{src}: MangoHud present intervals over 1.5 refresh periods during the scroll, {frames} frames, "
            f"{sum(int(row['mangohud_duplicates']) for row in rows)} refreshes repeated"), **ctx),
        metric("frame-pacing-duplicates", "native", round(100 * repeated / refreshes, 3), source=(
            f"{src}: refreshes during the scroll that repeated the previous frame, {repeated} of {refreshes} "
            f"by the compositor's refresh counter; gpu-screen-recorder counted {duplicates} of {video} "
            "(that count also holds the recorder's own capture misses)"), **ctx),
    ]
