"""Host inventory and idle samplers for the real-hardware checkpoint (stdlib only).

Every reader returns ``None`` (or an empty list) when the host does not expose the
value; nothing is estimated.
"""
from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import threading
import time
from pathlib import Path

from bench_memory import stat_start_time

DRM = Path("/sys/class/drm")
VENDORS = {"0x10de": "nvidia", "0x1002": "amd", "0x8086": "intel"}
_QUOTED = r'"(?:\\.|[^"\\])*"'
_ADAPTER = re.compile(
    rf"(?:^|\s)adapter=(?:adapter=)?(?P<name>{_QUOTED}|unknown)\s+"
    rf"backend=(?P<backend>\S+)(?:\s+software=\S+)?"
    rf"(?:\s+driver=(?P<driver>{_QUOTED}|unknown))?"
)
_SMAPS_HEADER = re.compile(
    r"^[0-9a-fA-F]+-[0-9a-fA-F]+\s+\S{4}\s+\S+\s+\S+\s+\S+\s*(.*)$"
)
_ADAPTER_LOG_LIMIT = 4 << 20
_SMAPS_FIELDS = {"Pss", "Private_Clean", "Private_Dirty"}


def _read(path: Path) -> str | None:
    try:
        return path.read_text().strip()
    except OSError:
        return None


def _run(command: list[str], timeout: float = 10) -> str | None:
    if shutil.which(command[0]) is None:
        return None
    try:
        done = subprocess.run(command, capture_output=True, text=True, timeout=timeout,
                              env={**os.environ, "LC_ALL": "C"})
    except (OSError, subprocess.SubprocessError):
        return None
    return done.stdout if done.returncode == 0 else None


def _unquote(value: str | None) -> str | None:
    if value is None or value == "unknown":
        return None
    try:
        decoded = json.loads(value)
    except (TypeError, json.JSONDecodeError):
        return None
    return decoded if isinstance(decoded, str) and decoded else None


def _proc_start_time(path: Path) -> int:
    try:
        return stat_start_time(path.read_text())
    except IndexError as error:
        raise ValueError("malformed proc stat") from error


def parse_adapter_log(path: Path) -> dict | None:
    """The last adapter gpui selected in an app log, without retaining the log's local paths.

    CrossHook logs ``window opened`` with the stable description produced by
    ``platform::logging::describe_adapter``. A missing or truncated line is unknown rather than
    inferred from the requested renderer or the host's GPU inventory.
    """
    try:
        with path.open("rb") as handle:
            handle.seek(0, 2)
            offset = max(0, handle.tell() - _ADAPTER_LOG_LIMIT)
            handle.seek(offset)
            lines = handle.read().decode(errors="replace").splitlines()
    except OSError:
        return None
    if offset and lines:
        lines = lines[1:]  # the bounded tail can begin in the middle of a record
    for line in reversed(lines):
        if "window opened" not in line or (match := _ADAPTER.search(line)) is None:
            continue
        backend = match.group("backend")
        return {
            "name": _unquote(match.group("name")),
            "backend": None if backend == "unknown" else backend,
            "driver": _unquote(match.group("driver")),
        }
    return None


def _anonymous_mapping(name: str) -> bool:
    """Whether a smaps mapping has anonymous backing for the private-memory split."""
    return (not name or name == "[heap]" or name.startswith("[stack")
            or name.startswith("[anon:") or name.startswith("[anon_shmem:")
            or name.startswith("SYSV") or name.startswith("/SYSV"))


def parse_smaps_memory(text: str) -> dict[str, int]:
    """Partition smaps PSS into private anonymous, private file-backed and shared kB.

    Private pages are classified by the mapping's backing. Thus copy-on-write pages in a named
    file VMA remain private file-backed, while heaps, stacks and named anonymous VMAs are private
    anonymous. ``shared`` is the PSS left after USS (Private_Clean + Private_Dirty), retaining
    PSS's proportional accounting for pages mapped by other processes. The three values add back
    to this one smaps read's PSS. Consumers that take separate medians of each series must not
    assume those independently selected samples still sum exactly.
    """
    pss = private_anonymous = private_file = 0
    mapping: str | None = None
    mappings = 0
    fields_seen: set[str] = set()

    def require_complete() -> None:
        if mapping is not None and fields_seen != _SMAPS_FIELDS:
            missing = ", ".join(sorted(_SMAPS_FIELDS - fields_seen))
            raise ValueError(f"smaps mapping is missing {missing}")

    for line in text.splitlines():
        if match := _SMAPS_HEADER.match(line):
            require_complete()
            mapping = match.group(1).strip()
            mappings += 1
            fields_seen = set()
            continue
        if mapping is None:
            continue
        key, separator, rest = line.partition(":")
        if not separator or key not in _SMAPS_FIELDS:
            continue
        fields = rest.split()
        if not fields:
            raise ValueError(f"smaps {key} has no value")
        value = int(fields[0])
        if value < 0:
            raise ValueError(f"smaps {key} is negative")
        if key in fields_seen:
            raise ValueError(f"smaps mapping repeats {key}")
        fields_seen.add(key)
        if key == "Pss":
            pss += value
        elif _anonymous_mapping(mapping):
            private_anonymous += value
        else:
            private_file += value
    if mappings == 0:
        raise ValueError("smaps has no mappings")
    require_complete()
    shared = pss - private_anonymous - private_file
    if shared < 0:
        raise ValueError("smaps private memory exceeds PSS")
    return {"pss": pss, "private_anonymous": private_anonymous,
            "private_file": private_file, "shared": shared}


def process_memory_breakdown_mb(pids: set[int], proc_root: Path = Path("/proc")) -> dict[str, float]:
    """Sum the smaps split for a process tree and return MiB under checkpoint field names.

    The caller supplies one process-tree snapshot, matching the gated PSS sample. Each process
    identity is checked around its full smaps read. Any unreadable, reused or malformed member
    raises so the runner can mark the informational breakdown unavailable instead of publishing a
    plausible partial total.
    """
    if not pids:
        raise ValueError("process tree is empty")
    totals = {"pss": 0, "private_anonymous": 0, "private_file": 0, "shared": 0}
    for pid in sorted(pids):
        directory = proc_root / str(pid)
        before = _proc_start_time(directory / "stat")
        if directory.stat().st_uid != os.getuid():
            raise PermissionError(f"pid {pid} belongs to another user")
        parsed = parse_smaps_memory((directory / "smaps").read_text())
        if _proc_start_time(directory / "stat") != before:
            raise OSError(f"pid {pid} changed during smaps read")
        for key in totals:
            totals[key] += parsed[key]
    return {key: round(value / 1024, 3) for key, value in totals.items()}


def gpu_cards(drm: Path = DRM) -> list[dict]:
    """One entry per DRM card: vendor, kernel driver, PCI id and the sysfs device path."""
    cards = []
    for card in sorted(drm.glob("card[0-9]*")):
        if "-" in card.name:  # connectors such as card1-DP-1
            continue
        device = card / "device"
        vendor = _read(device / "vendor")
        driver = None
        try:
            driver = (device / "driver").resolve().name
        except OSError:
            pass
        cards.append({
            "card": card.name, "vendor": VENDORS.get(vendor or "", vendor), "driver": driver,
            "pci_id": f"{vendor}:{_read(device / 'device')}" if vendor else None,
            "device": str(device),
        })
    return cards


def nvidia_driver() -> str | None:
    out = _run(["nvidia-smi", "--query-gpu=driver_version", "--format=csv,noheader"])
    return out.splitlines()[0].strip() if out and out.strip() else None


def refresh_hz() -> float | None:
    """Refresh rate of the focused output, from the compositor's own tool."""
    out = _run(["hyprctl", "monitors", "-j"])
    if out:
        try:
            monitors = json.loads(out)
            focused = [m for m in monitors if m.get("focused")] or monitors
            return round(float(focused[0]["refreshRate"]), 2) if focused else None
        except (ValueError, KeyError, IndexError, TypeError):
            return None
    out = _run(["kscreen-doctor", "-o"])
    if out:
        match = re.search(r"(\d+(?:\.\d+)?)\*", re.sub(r"\x1b\[[0-9;]*m", "", out))
        return round(float(match.group(1)), 2) if match else None
    out = _run(["wlr-randr"])
    if out:
        match = re.search(r"(\d+(?:\.\d+)?) Hz \(current", out)
        return round(float(match.group(1)), 2) if match else None
    return None


def host_inventory() -> dict:
    uname = os.uname()
    return {
        "kernel": uname.release, "architecture": uname.machine,
        "compositor": os.environ.get("XDG_CURRENT_DESKTOP") or "unknown",
        "session_type": os.environ.get("XDG_SESSION_TYPE") or "unknown",
        "gpus": [{k: v for k, v in card.items() if k != "device"} for card in gpu_cards()],
        "nvidia_driver": nvidia_driver(), "refresh_hz": refresh_hz(),
    }


def gpu_wake_once(drm: Path = DRM) -> list[dict]:
    """Instant reading of every card exposing `gpu_busy_percent` or runtime PM status."""
    readings = []
    for card in gpu_cards(drm):
        device = Path(card["device"])
        busy = _read(device / "gpu_busy_percent")
        status = _read(device / "power/runtime_status")
        if busy is None and status is None:
            continue
        readings.append({"card": card["card"], "vendor": card["vendor"],
                         "busy_percent": int(busy) if busy and busy.isdigit() else None,
                         "runtime_status": status})
    return readings


def summarize_gpu(series: list[list[dict]]) -> list[dict]:
    """Per card: mean and max busy percent and how often runtime PM reported each status."""
    cards: dict[str, dict] = {}
    for sample in series:
        for reading in sample:
            entry = cards.setdefault(reading["card"], {"card": reading["card"], "vendor": reading["vendor"],
                                                       "busy": [], "runtime_status": {}})
            if reading["busy_percent"] is not None:
                entry["busy"].append(reading["busy_percent"])
            if reading["runtime_status"]:
                counts = entry["runtime_status"]
                counts[reading["runtime_status"]] = counts.get(reading["runtime_status"], 0) + 1
    out = []
    for entry in cards.values():
        busy = entry.pop("busy")
        entry["samples"] = len(series)
        entry["busy_mean_percent"] = round(sum(busy) / len(busy), 2) if busy else None
        entry["busy_max_percent"] = max(busy) if busy else None
        out.append(entry)
    return out


def battery_discharge_w() -> float | None:
    """Discharge rate of the first battery that is discharging, from `upower -d`."""
    out = _run(["upower", "-d"])
    if not out:
        return None
    for block in out.split("\n\n"):
        if "battery" not in block or not re.search(r"power supply:\s+yes", block):
            continue
        if not re.search(r"state:\s+discharging", block):
            continue
        match = re.search(r"energy-rate:\s+([\d.]+) W", block)
        if match:
            return float(match.group(1))
    return None


def has_battery() -> bool:
    return any((p / "type").exists() and _read(p / "type") == "Battery"
               for p in Path("/sys/class/power_supply").glob("*"))


class IdleSampler:
    """Samples GPU wake and battery discharge once a second on a background thread."""

    def __init__(self, interval: float = 1.0):
        self.interval = interval
        self.gpu: list[list[dict]] = []
        self.power: list[float] = []
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._loop, daemon=True)

    def _loop(self) -> None:
        battery = has_battery()
        while not self._stop.is_set():
            self.gpu.append(gpu_wake_once())
            if battery and (rate := battery_discharge_w()) is not None:
                self.power.append(rate)
            self._stop.wait(self.interval)

    def __enter__(self) -> "IdleSampler":
        self._thread.start()
        return self

    def __exit__(self, *_exc) -> None:
        self._stop.set()
        self._thread.join(timeout=self.interval * 5)

    def result(self) -> dict:
        power = {"status": "not_applicable", "reason": "no discharging battery"}
        if self.power:
            power = {"status": "measured", "samples": len(self.power),
                     "mean_w": round(sum(self.power) / len(self.power), 3)}
        return {"gpu_wake": summarize_gpu(self.gpu), "power": power,
                "sampled_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}
