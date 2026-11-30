#!/usr/bin/env bash
set -euo pipefail

# A skipped required check still passes, so a failed gather-test must fail the
# review job itself instead of letting the job be skipped.
result="${RESULT:-}"
if [ "$result" != "success" ]; then
  printf '::error::gather-test result %s blocks review\n' "$result" >&2
  exit 1
fi

printf 'gather-test result success; review may proceed\n'
