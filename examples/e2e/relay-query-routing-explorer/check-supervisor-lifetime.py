#!/usr/bin/env python3
"""Compatibility entrypoint for the shared launcher lifecycle checks."""

from pathlib import Path
import os
import sys


if __name__ == "__main__":
    check = Path(__file__).resolve().parents[2] / "crates/e2e-support/live/check-supervisor-lifetime.py"
    os.execv(sys.executable, [sys.executable, str(check), *sys.argv[1:]])
