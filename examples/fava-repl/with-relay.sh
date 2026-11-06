#!/bin/sh
set -eu

supervisor="$PWD/$1"
relay="$PWD/$2"
repl="$PWD/$3"
shift 3

if [ "$#" -eq 0 ]; then
  echo 'usage: with-relay <profile> [fava-repl arguments...]' >&2
  exit 2
fi
profile="$1"
shift

exec python3 "$supervisor" --profile "$profile" --relay-bin "$relay" -- "$repl" "$@"
