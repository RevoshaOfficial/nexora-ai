"""Aggregate numeric timings only. Outcomes measure dispatch, not intent accuracy."""
from collections import Counter, defaultdict, deque
import json
from math import ceil, isfinite
from statistics import median


def report(path):
    samples = defaultdict(list)
    outcomes = Counter()
    if not path.is_file():
        return "No timings recorded yet."
    with path.open(errors="replace") as source:
        rows = deque(source, maxlen=10000)
    for line in rows:
        try:
            row = json.loads(line)
        except ValueError:
            continue
        if not isinstance(row, dict):
            continue
        route = row.get("route")
        if route not in ("Voice", "Native", "Local", "Spark"):
            continue
        if row.get("outcome") in ("done", "stopped", "error", "timeout"):
            outcomes[route, row["outcome"]] += 1
        for stage in ("transcription_ms", "routing_ms", "inference_ms", "dispatch_ms", "ack_ms", "response_ms"):
            value = row.get(stage)
            if type(value) in (float, int) and 0 <= value < 1e9 and isfinite(value):
                samples[route, stage].append(value)
    lines = ["Component timings in ms, last 10,000 records", "Route    Stage                n    median       p95"]
    for (route, stage), values in sorted(samples.items()):
        values.sort()
        p95 = values[ceil(.95 * len(values)) - 1]
        lines.append(f"{route:8} {stage[:-3]:16} {len(values):5} {median(values):9.2f} {p95:9.2f}")
    for route in ("Native", "Local", "Spark"):
        count = sum(n for (r, _), n in outcomes.items() if r == route)
        if count:
            lines.append(f"{route} completed {outcomes[route, 'done']}/{count} recorded tasks")
    return "\n".join(lines)
