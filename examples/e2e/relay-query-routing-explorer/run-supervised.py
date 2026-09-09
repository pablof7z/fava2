#!/usr/bin/env python3
"""Compatibility entrypoint for the shared E2E fixture launcher."""

from pathlib import Path
import os
import sys


if __name__ == "__main__":
    launcher = Path(__file__).resolve().parents[2] / "crates/e2e-support/live/run-supervised.py"
    os.execv(sys.executable, [sys.executable, str(launcher), *sys.argv[1:]])
