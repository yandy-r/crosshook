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

DRM = Path("/sys/class/drm")
VENDORS = {"0x10de": "nvidia", "0x1002": "amd", "0x8086": "intel"}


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
