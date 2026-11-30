#!/usr/bin/env bash
set -euo pipefail

# Offline fixture: the review job must depend on gather-test, so the checks
# that gate review always run before any review can start. No network, no gh,
# no model: this reads the workflow file and inspects the review job block.
root=$(cd "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
workflow="$root/.github/workflows/opencode-review.yml"
dep='needs: [gather-test]'

[ -f "$workflow" ] || {
  echo 'FAIL: opencode-review.yml is missing' >&2
  exit 1
}

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

# Look only inside the review job: from "  review:" up to the next two-space
# job key. The dependency is indented four spaces, so it cannot be that key.
# Exit 0 only when the needs line is present in that block.
has_dependency() {
  awk '
    /^  review:[[:space:]]*$/ { inside=1; next }
    inside && /^  [A-Za-z0-9_-]+:/ { exit }
    inside && /needs:[[:space:]]*\[gather-test\]/ { found=1 }
    END { exit(found ? 0 : 1) }
  ' "$1"
}

check() {
  local name="$1" expected="$2" file="$3" status actual
  set +e
  has_dependency "$file"
  status=$?
  set -e
  if [ "$status" -eq 0 ]; then
    actual=pass
  else
    actual=fail
  fi
  if [ "$actual" != "$expected" ]; then
    printf 'FAIL %s: expected %s, got %s\n' "$name" "$expected" "$actual" >&2
    exit 1
  fi
  printf 'ok: %s (%s)\n' "$name" "$actual"
}

# 1. The real workflow gates review on the gather-test fixtures.
check 'review needs gather-test fixtures' pass "$workflow"

# 2. Without that line a copy cannot gate review. Strip it and require the
# checker to reject the copy.
stripped="$tmp/opencode-review.yml"
grep -vF "$dep" "$workflow" > "$stripped"
check 'fixture dependency removed cannot gate review' fail "$stripped"
