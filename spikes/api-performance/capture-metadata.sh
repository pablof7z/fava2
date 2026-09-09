#!/usr/bin/env bash
# capture-metadata.sh — record reproducibility metadata for a perf spike run.
#
# Usage:
#   ./capture-metadata.sh [RUN_LABEL]
#
# RUN_LABEL defaults to the current UTC timestamp (ISO 8601, no colons).
#
# Run BEFORE the test to record the pre-run state, and AGAIN AFTER to record
# the post-run state.  Each invocation writes a new timestamped file inside
# run-metadata/<RUN_LABEL>/, so the two files can be diffed to confirm nothing
# changed.  The RUN_LABEL groups related captures; the filename carries the
# exact capture timestamp.
#
# Dependency hashes:
#   All local (path) dependencies are discovered via `cargo metadata` rather
#   than a hard-coded list.  This covers every crate in the repo that the
#   spike depends on, including ones added after this script was written.
#   Local = manifest_path is inside the repo root, outside the spike dir.
#
# Raw CSV archival:
#   If PERF_RUN_DIR is set and is a directory, its *.csv files are copied into
#   raw/runs/<RUN_LABEL>/.  Otherwise raw/*.csv is used as a fallback.
#
# Output: run-metadata/<RUN_LABEL>/<capture_timestamp>.md

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

RUN_LABEL="${1:-$(date -u +%Y-%m-%dT%H%M%SZ)}"
CAPTURE_TS="$(date -u +%Y-%m-%dT%H%M%SZ)"

META_DIR="$SCRIPT_DIR/run-metadata/$RUN_LABEL"
RAW_BASELINE_DIR="$SCRIPT_DIR/raw"
RUN_ARCHIVE_DIR="$RAW_BASELINE_DIR/runs/$RUN_LABEL"

mkdir -p "$META_DIR" "$RUN_ARCHIVE_DIR"

META_FILE="$META_DIR/$CAPTURE_TS.md"

# Write the Python helper to a temp file so it can receive cargo metadata on
# stdin without conflicting with a here-doc.
PY_HASH_DEPS=$(mktemp "${TMPDIR:-/tmp}/fava-perf-hash-deps-XXXXXX.py")
cat > "$PY_HASH_DEPS" <<'PYEOF'
"""Hash all local path-dependency sources discovered via cargo metadata JSON.

Reads cargo metadata JSON from stdin.
argv[1] = repo_root (absolute)
argv[2] = spike_dir (absolute, excluded from results)
"""
import json
import subprocess
import sys
from pathlib import Path

repo_root = Path(sys.argv[1]).resolve()
spike_dir = Path(sys.argv[2]).resolve()

data = json.loads(sys.stdin.read())

local_pkgs = []
for pkg in data["packages"]:
    mp = Path(pkg["manifest_path"]).resolve()
    # Keep only packages whose manifest is inside the repo but not the spike.
    if not str(mp).startswith(str(repo_root) + "/"):
        continue
    if str(mp).startswith(str(spike_dir) + "/"):
        continue
    local_pkgs.append((pkg["name"], pkg["version"], mp.parent))

local_pkgs.sort(key=lambda t: t[0])

for name, version, pkg_dir in local_pkgs:
    print(f"#### {name} v{version}  ({pkg_dir})")
    # Cargo.toml
    manifest = pkg_dir / "Cargo.toml"
    if manifest.exists():
        result = subprocess.run(
            ["shasum", "-a", "256", str(manifest)],
            capture_output=True, text=True
        )
        if result.stdout.strip():
            print(result.stdout.rstrip())
    # All .rs files under src/
    rs_files = sorted(pkg_dir.glob("src/**/*.rs"))
    for rs in rs_files:
        result = subprocess.run(
            ["shasum", "-a", "256", str(rs)],
            capture_output=True, text=True
        )
        if result.stdout.strip():
            print(result.stdout.rstrip())
    print()
PYEOF

{
  echo "# Perf Spike Run Metadata"
  echo ""
  echo "**Run label:** $RUN_LABEL"
  echo "**Captured at:** $CAPTURE_TS"
  echo ""

  # --- Hardware ---
  echo "## Hardware"
  if command -v system_profiler >/dev/null 2>&1; then
    system_profiler SPHardwareDataType 2>/dev/null \
      | grep -E "Chip|Processor|Cores|Memory" \
      | sed 's/^[[:space:]]*/  /'
  else
    echo "  (system_profiler not available)"
  fi
  echo ""

  # --- OS ---
  echo "## OS"
  uname -srm
  echo ""

  # --- Compiler ---
  echo "## Compiler"
  rustc --version 2>/dev/null || echo "  rustc not found"
  cargo --version 2>/dev/null || echo "  cargo not found"
  echo ""

  # --- Git ---
  echo "## Git state"
  (cd "$REPO_ROOT" && git log --oneline -3 2>/dev/null) || echo "  (not a git repo)"
  echo ""
  echo "### Dirty files (M/? prefix)"
  (cd "$REPO_ROOT" && git status --short 2>/dev/null) || true
  echo ""

  # --- Spike source hashes ---
  echo "## Source hashes (SHA-256, observed at $CAPTURE_TS)"
  echo ""
  echo "### Spike workspace"
  (cd "$SCRIPT_DIR" && shasum -a 256 \
    Cargo.toml \
    Cargo.lock \
    src/lib.rs \
    tests/*.rs \
    capture-metadata.sh \
    summarize-raw.py \
    2>/dev/null)
  echo ""

  # --- Local dependency hashes (via cargo metadata) ---
  echo "### Local path-dependency sources (via \`cargo metadata\`)"
  echo ""
  cargo metadata --format-version 1 \
    --manifest-path "$SCRIPT_DIR/Cargo.toml" \
    2>/dev/null \
  | python3 "$PY_HASH_DEPS" "$REPO_ROOT" "$SCRIPT_DIR"

  # --- Root workspace Cargo files ---
  echo "### Root workspace Cargo files"
  (cd "$REPO_ROOT" && shasum -a 256 Cargo.toml Cargo.lock 2>/dev/null)
  echo ""

  # --- Raw CSV archive ---
  echo "## Raw CSV files"
  ARCHIVED=0

  # Prefer PERF_RUN_DIR if set and is a directory with CSVs.
  if [ -n "${PERF_RUN_DIR:-}" ] && [ -d "$PERF_RUN_DIR" ]; then
    shopt -s nullglob
    csvs=("$PERF_RUN_DIR"/*.csv)
    shopt -u nullglob
    if [ "${#csvs[@]}" -gt 0 ]; then
      cp "${csvs[@]}" "$RUN_ARCHIVE_DIR/"
      echo "Archived from PERF_RUN_DIR=$PERF_RUN_DIR:"
      for f in "${csvs[@]}"; do echo "  $(basename "$f")"; done
      ARCHIVED=1
    fi
  fi

  # Fallback: raw/*.csv.
  if [ "$ARCHIVED" -eq 0 ]; then
    shopt -s nullglob
    baseline_csvs=("$RAW_BASELINE_DIR"/*.csv)
    shopt -u nullglob
    if [ "${#baseline_csvs[@]}" -gt 0 ]; then
      cp "${baseline_csvs[@]}" "$RUN_ARCHIVE_DIR/"
      echo "Archived from raw/ (baseline directory):"
      for f in "${baseline_csvs[@]}"; do echo "  $(basename "$f")"; done
      ARCHIVED=1
    fi
  fi

  if [ "$ARCHIVED" -eq 0 ]; then
    echo "  No CSV files found to archive."
  fi
  echo ""
  echo "**Archive:** raw/runs/$RUN_LABEL/"
  echo ""
  echo "**To regenerate stats from archived CSVs:**"
  echo "\`\`\`"
  echo "python3 $SCRIPT_DIR/summarize-raw.py $RUN_ARCHIVE_DIR"
  echo "\`\`\`"

} > "$META_FILE"

rm -f "$PY_HASH_DEPS"

echo "Metadata written to: $META_FILE"
echo "Raw CSVs archived to: $RUN_ARCHIVE_DIR/"
