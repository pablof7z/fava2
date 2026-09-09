#!/usr/bin/env python3
"""Summarize raw CSV files using the exact Stats formula from src/lib.rs.

p50 = sorted[n // 2]          (upper-middle for even n, NOT average of middle pair)
p90 = sorted[n * 9 // 10]     (integer division; equals max when n <= 10)

Usage:
    python3 summarize-raw.py [raw_dir]

    raw_dir defaults to raw/ relative to this script's directory.
    Set PERF_RUN_DIR to point at a timestamped run directory instead.

Output: one markdown table per CSV, suitable for pasting into REPORT.md.
Run immediately after a cargo test --release run to get the ground-truth values.
"""

import csv
import os
import sys
from pathlib import Path


def compute_stats(ns_values: list) -> dict:
    n = len(ns_values)
    s = sorted(ns_values)
    p50 = s[n // 2]
    p90 = s[n * 9 // 10]
    mean = sum(s) / n
    return {
        "n": n,
        "min_ns": s[0],
        "p50_ns": p50,
        "p90_ns": p90,
        "max_ns": s[-1],
        "mean_ns": int(mean),
        "p90_is_max": (n * 9 // 10) == (n - 1),
    }


def load_csv(path: Path):
    with open(path, newline="") as f:
        reader = csv.DictReader(f)
        rows = list(reader)
        fieldnames = reader.fieldnames or []
    return fieldnames, rows


def label_columns(fieldnames: list) -> list:
    return [c for c in fieldnames if c not in ("sample_idx", "duration_ns")]


def group_samples(rows: list, label_cols: list) -> dict:
    groups = {}
    for row in rows:
        key = tuple(row[c] for c in label_cols)
        groups.setdefault(key, []).append(int(row["duration_ns"]))
    return groups


def is_ms_scale(filename: str) -> bool:
    # W8 values are large enough to report in milliseconds.
    return "w8_" in filename


def fmt(ns: int, use_ms: bool) -> str:
    if use_ms:
        return f"{ns / 1_000_000:.3f}"
    return f"{ns / 1_000:.1f}"


def md_table(headers: list, rows: list) -> str:
    widths = [
        max(len(headers[i]), max((len(r[i]) for r in rows), default=0))
        for i in range(len(headers))
    ]

    def render(cells):
        cols = [f" {cells[i]:<{widths[i]}} " for i in range(len(cells))]
        return "|" + "|".join(cols) + "|"

    sep = [f" {'-' * widths[i]} " for i in range(len(headers))]
    lines = [render(headers), "|" + "|".join(sep) + "|"]
    for r in rows:
        lines.append(render(r))
    return "\n".join(lines)


def summarize_file(path: Path) -> None:
    fieldnames, rows = load_csv(path)
    if not rows:
        print(f"### {path.name}\n(empty)\n")
        return

    label_cols = label_columns(fieldnames)
    groups = group_samples(rows, label_cols)
    ms = is_ms_scale(path.name)
    unit = "ms" if ms else "us"

    print(f"### {path.name}")
    print()

    headers = label_cols + [
        "n",
        f"min_{unit}",
        f"p50_{unit}",
        f"p90_{unit}",
        f"max_{unit}",
        f"mean_{unit}",
        "p90_is_max",
    ]

    table_rows = []
    any_p90_is_max = False
    for key, ns_list in groups.items():
        s = compute_stats(ns_list)
        if s["p90_is_max"]:
            any_p90_is_max = True
        table_rows.append(
            list(key) + [
                str(s["n"]),
                fmt(s["min_ns"], ms),
                fmt(s["p50_ns"], ms),
                fmt(s["p90_ns"], ms),
                fmt(s["max_ns"], ms),
                fmt(s["mean_ns"], ms),
                "yes" if s["p90_is_max"] else "no",
            ]
        )

    print(md_table(headers, table_rows))
    print()
    if any_p90_is_max:
        print("Note: p90 == max for groups with n <= 10 (sorted[n*9//10] = sorted[n-1]).")
        print()


def main() -> None:
    script_dir = Path(__file__).parent

    if len(sys.argv) > 1:
        raw_dir = Path(sys.argv[1])
    else:
        env_dir = os.environ.get("PERF_RUN_DIR", "")
        raw_dir = Path(env_dir) if env_dir else script_dir / "raw"

    if not raw_dir.is_dir():
        print(f"error: directory not found: {raw_dir}", file=sys.stderr)
        sys.exit(1)

    csv_files = sorted(raw_dir.glob("*.csv"))
    if not csv_files:
        print(f"No CSV files found in {raw_dir}", file=sys.stderr)
        sys.exit(1)

    print(f"# Raw summary — {raw_dir}")
    print()
    print("Stats formula (matches src/lib.rs `Stats::compute`):")
    print("  p50 = sorted[n // 2]       (upper-middle; NOT average of middle pair)")
    print("  p90 = sorted[n * 9 // 10]  (integer division; equals max when n <= 10)")
    print()

    for path in csv_files:
        summarize_file(path)


if __name__ == "__main__":
    main()
