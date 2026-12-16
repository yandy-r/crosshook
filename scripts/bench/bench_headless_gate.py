"""Gate budgets and the comparison that judges a native headless benchmark attempt."""
import math
import statistics

SCENARIOS = ("search", "toggle_favorite", "toggle_optimization", "dpad", "route_switch")
# idle_pss_mb: the hosted baseline (229.05 MB) plus the gate's original ~11 % headroom
# (240 / 215.83); raised from 240 to 270 when the Library grid began drawing cover art (YAN-3116),
# lowered to 254 when cover textures were packed for gpui's atlas (YAN-3131).
# console_*: the production console fed 5,000 lines/s for 10 s (YAN-2718). The frame cap is the
# software-rendered G8 cap; the ring must keep at most 10,000 lines and 15 MB per session.
BUDGETS = {
    "cold_ready_ms": 1000, "warm_ready_ms": 500, "idle_pss_mb": 254,
    "idle_cpu_percent": 0.4, "idle_wakeups_per_s": 4.0,
    "replay_frame_ms": 50, "replay_growth_mb": 30,
    "console_frame_ms": 50, "console_retained_mb": 15, "console_retained_lines": 10_000,
    **{f"{scenario}_ms": 100 if scenario == "route_switch" else 50 for scenario in SCENARIOS},
}
# Cold startup is judged on its median, not p95 (the slowest of ten samples): slow hosted runners
# put the cold median at 910-990 ms, where one slow sample crossed the budget on unchanged code
# (YAN-3583). Its p95 is still recorded, and the median also fails over the tail guard.
MEDIAN_JUDGED = {"cold_ready_ms"}
COLD_TAIL_GUARD_MS = 1500
BASELINE_TOLERANCE = 1.10


def p95(values):
    return sorted(values)[math.ceil(len(values) * 0.95) - 1]


def judged_on(metric):
    """The statistic held to the absolute budget: p95 for latencies, else the median."""
    return "p95" if metric.endswith("_ms") and metric not in MEDIAN_JUDGED else "median"


def judged(metric, values):
    return p95(values) if judged_on(metric) == "p95" else statistics.median(values)


def compare(samples, baseline):
    failures = []
    for signal_name in ("idle_periodic_present", "idle_sustained_wakeups"):
        if samples[signal_name]:
            failures.append(signal_name)
    medians = {}
    for metric, budget in BUDGETS.items():
        values = samples[metric]
        if not values:
            if metric == "idle_wakeups_per_s":
                continue
            raise RuntimeError(f"no samples for {metric}")
        median = statistics.median(values)
        medians[metric] = median
        reference = baseline.get(metric)
        tail = metric in MEDIAN_JUDGED and median > COLD_TAIL_GUARD_MS
        if judged(metric, values) > budget or tail or (reference and median > reference * BASELINE_TOLERANCE):
            failures.append(metric)
    return medians, failures


def number(value):
    """Up to three decimals, so small metrics such as idle CPU keep the digits that failed."""
    return f"{value:.3f}".rstrip("0").rstrip(".")


def describe_failures(samples, baseline, failures):
    """One log line per failing metric, so the job log explains a failed attempt."""
    lines = []
    for metric in failures:
        if metric not in BUDGETS:
            lines.append(f"{metric}: detected")
            continue
        values = samples[metric]
        reference = baseline.get(metric)
        limit = number(reference * BASELINE_TOLERANCE) if reference else "none"
        lines.append(
            f"{metric}: median {number(statistics.median(values))}, p95 {number(p95(values))}, "
            f"budget {BUDGETS[metric]} (judged on {judged_on(metric)}), baseline limit {limit}"
        )
    return lines
