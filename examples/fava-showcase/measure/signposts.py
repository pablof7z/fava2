"""Reads the signposts of one scroll run and prints the numbers the spec asks for.

    xcrun simctl spawn booted log stream --signpost --style ndjson \
        --predicate 'subsystem BEGINSWITH "fava2"' > signposts.ndjson
    ... run the ScrollUITests ...
    python3 -I examples/fava-showcase/measure/signposts.py signposts.ndjson

For each run the test marks (`phase` events of `fava2.uitest`: "<run> paging", "<run> swiping",
"<run> done swiping"), it prints, over the swiping window, the p50, p95 and maximum duration in
milliseconds of the package's main-actor intervals (`FeedRows.apply`, `Observed.init`,
`Observed.reread`), the changed rows k of `FeedRows.apply`, and the number of `Observed.init`
intervals per `row appeared` event of the app. Durations are begin to end of the signpost pair on
the main thread, in mach time converted by the log's timestamps.
"""

import json
import re
import statistics
import sys


def percentile(sorted_values, fraction):
    index = min(len(sorted_values) - 1, int(round(fraction * (len(sorted_values) - 1))))
    return sorted_values[index]


def read(path):
    events = []
    with open(path) as lines:
        for line in lines:
            try:
                event = json.loads(line)
            except ValueError:
                continue
            if "signpostName" in event and event.get("machTimestamp") is not None:
                events.append(event)
    events.sort(key=lambda event: event["machTimestamp"])
    return events


def mach_to_ms(events):
    """Milliseconds per mach tick, from the log's own wall-clock timestamps."""
    first, last = events[0], events[-1]

    def seconds(event):
        text = re.sub(r"[+-]\d{4}$", "", event["timestamp"])
        hours, minutes, rest = text.split(" ")[1].split(":")
        return int(hours) * 3600 + int(minutes) * 60 + float(rest)

    ticks = last["machTimestamp"] - first["machTimestamp"]
    if ticks == 0:
        return 0.0
    return (seconds(last) - seconds(first)) * 1000.0 / ticks


def intervals(events, scale):
    """(name, begin machTimestamp, duration ms, begin message) for each begin/end pair."""
    open_begins = {}
    found = []
    for event in events:
        if event["subsystem"] != "fava2.swift":
            continue
        key = (event["processID"], event["signpostName"], event["signpostID"])
        if event["signpostType"] == "begin":
            open_begins[key] = event
        elif event["signpostType"] == "end" and key in open_begins:
            begin = open_begins.pop(key)
            duration = (event["machTimestamp"] - begin["machTimestamp"]) * scale
            found.append((event["signpostName"], begin["machTimestamp"], duration, begin.get("eventMessage", "")))
    return found


def windows(events):
    """Runs the test marked: {run: {phase: (start, end)}}."""
    marks = [
        (event["machTimestamp"], event.get("eventMessage", ""))
        for event in events
        if event["subsystem"] == "fava2.uitest" and event["signpostName"] == "phase"
    ]
    runs = {}
    for (stamp, text), following in zip(marks, marks[1:] + [(float("inf"), "")]):
        run, _, phase = text.partition(" ")
        runs.setdefault(run, {})[phase] = (stamp, following[0])
    return runs


def summarize(label, values):
    if not values:
        return f"| {label} | 0 | | | |"
    ordered = sorted(values)
    return (
        f"| {label} | {len(ordered)} | {statistics.median(ordered):.3f} | "
        f"{percentile(ordered, 0.95):.3f} | {ordered[-1]:.3f} |"
    )


def main(path):
    events = read(path)
    if not events:
        sys.exit("no signposts in " + path)
    scale = mach_to_ms(events)
    spans = intervals(events, scale)
    appeared = [event for event in events if event["signpostName"] == "row appeared"]
    for run, phases in windows(events).items():
        for phase in ("swiping", "paging"):
            if phase not in phases:
                continue
            start, end = phases[phase]
            inside = [span for span in spans if start <= span[1] < end]
            print(f"\n{run}, {phase} ({(end - start) * scale / 1000:.1f} s)\n")
            print("| interval | count | p50 ms | p95 ms | max ms |")
            print("|---|---|---|---|---|")
            for name in ("FeedRows.apply", "Observed.init", "Observed.reread"):
                print(summarize(name, [span[2] for span in inside if span[0] == name]))
            applies = [span for span in inside if span[0] == "FeedRows.apply"]
            ks = [int(re.sub(r"\D", "", span[3]) or 0) for span in applies]
            if ks:
                per_row = [span[2] / k for span, k in zip(applies, ks) if k]
                print(f"\nFeedRows.apply: {len(ks)} batches, k median {statistics.median(ks)}, max {max(ks)}, "
                      f"rows changed {sum(ks)}"
                      + (f", p95 per changed row {percentile(sorted(per_row), 0.95):.4f} ms" if per_row else ""))
            appearances = [event for event in appeared if start <= event["machTimestamp"] < end]
            inits = [span for span in inside if span[0] == "Observed.init"]
            if appearances:
                print(f"Observed.init per row appeared: {len(inits)} / {len(appearances)} = "
                      f"{len(inits) / len(appearances):.2f}")
    results = [
        event.get("eventMessage", "")
        for event in events
        if event["subsystem"] == "fava2.uitest" and event["signpostName"] == "result"
    ]
    for result in results:
        print("\n" + result)


if __name__ == "__main__":
    main(sys.argv[1])
