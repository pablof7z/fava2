#!/usr/bin/env bash
set -euo pipefail

# Bazel supplies the same declared runfiles for `bazel run`, tools/fava-repl and tests.
# When another target calls this launcher as a runfile, use its enclosing runfiles tree.
export RUNFILES_DIR="${RUNFILES_DIR:-${0%%.runfiles/*}.runfiles}"
source "$RUNFILES_DIR/bazel_tools/tools/bash/runfiles/runfiles.bash"
export FAVA_E2E_SUPPORT
FAVA_E2E_SUPPORT="$(dirname "$(rlocation '@SUPERVISOR@')")"
export FAVA_E2E_RELAY_BIN
FAVA_E2E_RELAY_BIN="$(rlocation '@RELAY@')"
repl="$(rlocation '@REPL@')"
exec "$repl" "$@"
