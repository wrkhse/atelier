#!/usr/bin/env bash
set -euo pipefail

# Offline fixture for the verdict-enforcement jq program. Comments have the
# shape gh api --paginate --jq emits: one JSON object per line, slurped by jq.
root=$(cd "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
program="$root/.github/scripts/enforce-review-verdict.jq"
marker='<!-- opencode-review -->'
author=41898282
head=0123456789abcdef0123456789abcdef01234567
other_head=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
base=1111111111111111111111111111111111111111
other_base=ffffffffffffffffffffffffffffffffffffffff
bodyhash=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
other_bodyhash=fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210

[ -f "$program" ] || {
  echo 'FAIL: enforce-review-verdict.jq is missing' >&2
  exit 1
}

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

comment() {
  jq -nc --argjson id "$1" --argjson author "$2" --arg body "$3" \
    '{id:$id, user:{id:$author}, body:$body}'
}

# A marker whose meta line sits at split("\n")[3]: marker, verdict, reviewer,
# meta. Optional args override head, base and body bindings for negative cases;
# positives use the current head, base and bodyhash.
marker_body() {
  local verdict="$1" sha b bh meta
  sha=${2:-$head}
  b=${3:-$base}
  bh=${4:-$bodyhash}
  meta=$(jq -nc --arg head "$sha" --arg base "$b" --arg body "$bh" \
    --arg verdict "$verdict" \
    '{head:$head, base:$base, verdict:$verdict, body:$body}')
  printf '%s\n%s\nreviewer\n<!-- opencode-review-meta %s -->\n' "$marker" "$verdict" "$meta"
}

# Two verdict lines placed AFTER the meta line, so the meta still sits at
# split("\n")[3] and head/base/body bindings succeed; the single-verdict guard
# is then what fails. Same meta shape and bindings as marker_body().
marker_body_two_verdicts() {
  local sha meta
  local verdict1='**Verdict: MERGE AS IS**' verdict2='**Verdict: FIX FIRST**'
  sha=${1:-$head}
  meta=$(jq -nc --arg head "$sha" --arg base "$base" --arg body "$bodyhash" \
    --arg verdict "$verdict1" \
    '{head:$head, base:$base, verdict:$verdict, body:$body}')
  printf '%s\n%s\n%s\n<!-- opencode-review-meta %s -->\n%s\n%s\n' \
    "$marker" 'reviewer' 'reviewer' "$meta" "$verdict1" "$verdict2"
}

check() {
  local name="$1" expected="$2" comments="$3" status actual
  # jq exits non-zero on error(); either outcome is a result to compare.
  set +e
  printf '%s\n' "$comments" | jq -rs \
    --arg marker "$marker" --argjson author "$author" \
    --arg head "$head" --arg base "$base" --arg bodyhash "$bodyhash" \
    "$(cat "$program")" > "$tmp/out" 2> "$tmp/err"
  status=$?
  set -e
  if [ "$status" -eq 0 ]; then
    actual=pass
  else
    actual=fail
  fi
  if [ "$actual" != "$expected" ]; then
    printf 'FAIL %s: expected %s, got %s\n' "$name" "$expected" "$actual" >&2
    cat "$tmp/err" >&2 || true
    exit 1
  fi
  printf 'ok: %s (%s)\n' "$name" "$actual"
}

# 1. A single MERGE AS IS marker from the bot passes.
check 'MERGE AS IS' pass \
  "$(comment 200 "$author" "$(marker_body '**Verdict: MERGE AS IS**')")"

# 2. An advisory verdict passes.
check 'ADVISORY' pass \
  "$(comment 200 "$author" "$(marker_body '**Verdict: ADVISORY**')")"

# 3. FIX FIRST blocks the merge.
check 'FIX FIRST' fail \
  "$(comment 200 "$author" "$(marker_body '**Verdict: FIX FIRST**')")"

# 4. A comment without the marker cannot supply a verdict.
check 'no marker comment' fail "$(comment 200 "$author" 'Just a comment.')"

# 5. One marker with two verdict lines has no single verdict. The verdicts
# sit after the meta line so head/base/body bindings succeed and it is the
# single-verdict guard that fails.
check 'two verdict lines in one marker' fail \
  "$(comment 200 "$author" "$(marker_body_two_verdicts)")"

# 6. The newest bot marker wins: an older pass cannot hide a newer FIX FIRST.
comments=$(printf '%s\n%s\n' \
  "$(comment 100 "$author" "$(marker_body '**Verdict: MERGE AS IS**')")" \
  "$(comment 200 "$author" "$(marker_body '**Verdict: FIX FIRST**')")")
check 'newest marker wins' fail "$comments"

# 7. The newest marker must be bound to this head; an older head fails.
check 'newest marker bound to another head' fail \
  "$(comment 200 "$author" "$(marker_body '**Verdict: MERGE AS IS**' "$other_head")")"

# 8. The base binding must match; a marker bound to another base fails.
check 'wrong base binding' fail \
  "$(comment 200 "$author" "$(marker_body '**Verdict: MERGE AS IS**' "$head" "$other_base")")"

# 9. The body binding must match; a marker bound to another body fails.
check 'wrong body binding' fail \
  "$(comment 200 "$author" "$(marker_body '**Verdict: MERGE AS IS**' "$head" "$base" "$other_bodyhash")")"

# 10. A marker with no meta line has no bindings and fails.
check 'marker without meta line' fail \
  "$(comment 200 "$author" "$(printf '%s\n%s\nreviewer\nnot a meta line\n' "$marker" '**Verdict: MERGE AS IS**')")"

# 11. A malformed meta JSON has no bindings and fails.
check 'malformed meta json' fail \
  "$(comment 200 "$author" "$(printf '%s\n%s\nreviewer\n<!-- opencode-review-meta {not valid json} -->\n' "$marker" '**Verdict: MERGE AS IS**')")"

# 12. A verdict with a blank meta line has no bindings and fails.
check 'unbound verdict cannot satisfy review' fail \
  "$(comment 200 "$author" "$(printf '%s\n%s\nreviewer\n\n' "$marker" '**Verdict: MERGE AS IS**')")"
