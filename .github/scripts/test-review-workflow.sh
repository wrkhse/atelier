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

# A failed gather-test must fail the review job, not skip it: a skipped
# required check still passes. These run the gate script offline.
fixtures_green() {
  RESULT=success bash "$root/.github/scripts/require-fixtures.sh" >/dev/null 2>&1
}

fixtures_red() {
  RESULT=failure bash "$root/.github/scripts/require-fixtures.sh" >/dev/null 2>&1
}

# Review must run even when fixtures fail (if: always()) and must carry the
# gate step that turns a failed fixture job into a failed review job.
review_runs_on_failure() {
  awk '
    /^  review:[[:space:]]*\$/ { inside=1; next }
    inside && /^  [A-Za-z0-9_-]+:/ { exit }
    inside && /if:[[:space:]]*always\(\)/ { always=1 }
    inside && /name:[[:space:]]*Require fixture gate/ { gate=1 }
    END { exit(always && gate ? 0 : 1) }
  ' "$1"
}

check() {
  local name="$1" expected="$2" file="$3" predicate="${4:-has_dependency}" status actual
  set +e
  "$predicate" "$file"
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

# 3. The gate script passes only on green fixtures and fails on red ones.
check 'green fixtures allow review' pass "$workflow" fixtures_green
check 'a failed fixture job blocks review' fail "$workflow" fixtures_red

# 4. Review runs on failure (if: always()) with the gate step, so a failed
# fixture job produces a failed required check instead of a skip.
check 'review runs instead of skipping when fixtures fail' pass "$workflow" review_runs_on_failure

# 5. Without always(), a failed gather-test skips review and the required
# check passes with no review: the exact gap this change closes.
no_always="$tmp/opencode-review-no-always.yml"
grep -vF 'if: always()' "$workflow" > "$no_always"
check 'a skipped review cannot satisfy required review' fail "$no_always" review_runs_on_failure
