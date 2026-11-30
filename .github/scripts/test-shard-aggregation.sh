#!/usr/bin/env bash
set -euo pipefail

# Offline fixtures for shard aggregation. The helper under .github/ci runs a
# gate function once per shard; a failing shard must fail the one gate (and
# therefore its named required check), every shard must run exactly once, and
# bad shard counts must be refused. Everything here is local files and bash.
root=$(cd "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
helper="$root/.github/ci/shards.sh"
gates="$root/.github/workflows/gates.yml"

for file in "$helper" "$gates"; do
  [ -f "$file" ] || {
    printf 'FAIL: missing %s\n' "$file" >&2
    exit 1
  }
done
source "$helper"

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

# A predicate exits 0 for pass and non-zero for fail. check() compares that
# outcome with the case's expected outcome and fails closed on a mismatch.
check() {
  local name="$1" expected="$2" predicate="$3" status actual
  shift 3
  set +e
  "$predicate" "$@"
  status=$?
  set -e
  if [ "$status" -eq 0 ]; then actual=pass; else actual=fail; fi
  if [ "$actual" != "$expected" ]; then
    printf 'FAIL %s: expected %s, got %s\n' \
      "$name" "$expected" "$actual" >&2
    exit 1
  fi
  printf 'ok: %s (%s)\n' "$name" "$actual"
}

# Stubs the helper runs once per shard.
pass_shard() { return 0; }
fail_shard() {
  if [[ "$SHARD_INDEX" == 2 ]]; then return 7; fi
  return 0
}
record_shard() { printf '%s\n' "$SHARD_INDEX" >> "$tmp/launched"; }

# 1. A valid count is echoed verbatim.
valid_shard_count() {
  local out
  out=$(ATELIER_SHARDS=2 shard_count)
  [ "$out" = "2" ]
}

# 2. Invalid counts are refused: the helper exits non-zero.
invalid_shard_count() {
  ! ATELIER_SHARDS=0 shard_count >/dev/null 2>&1 || return 1
  ! ATELIER_SHARDS=junk shard_count >/dev/null 2>&1 || return 1
  return 0
}

# 3. Every shard passing makes the gate pass.
all_shards_pass() {
  ATELIER_SHARDS=2 run_shards fixture pass_shard
}

# 4. The named fixture: shard 2 fails, so the one gate fails.
failing_shard_blocks() {
  ATELIER_SHARDS=2 run_shards fixture fail_shard
}

# 5. Every shard runs exactly once: indices are exactly 1, 2, 3.
every_shard_runs() {
  : > "$tmp/launched"
  ATELIER_SHARDS=3 run_shards fixture record_shard || return 1
  printf '1\n2\n3\n' > "$tmp/expected"
  sort "$tmp/launched" > "$tmp/actual"
  cmp -s "$tmp/expected" "$tmp/actual"
}

# 6. The gate job keeps one name per gate: no shard matrix was added.
one_check_run_per_gate() {
  grep -qF 'name: "rust/${{ matrix.gate }}"' "$gates" || return 1
  if grep -qF 'matrix.shard' "$gates"; then return 1; fi
  return 0
}

# 7. cargo-mutants' --shard is 0-based (k < n): the gate passes SHARD_K,
# computed as k-1 in the helper, not the 1-based SHARD_INDEX nextest uses.
mutants_shard_is_zero_based() {
  grep -qF -- '--shard "$SHARD_K/$SHARDS"' "$root/.moon/scripts/mutants.sh" || return 1
  grep -qF -- 'export SHARD_K=$((k - 1))' "$root/.github/ci/shards.sh"
}

# 8. The real gate scripts, not just the fixture stub, must use the
# aggregator and drop no status: both source the helper and call run_shards
# without any `|| true` masking a failing shard or cargo step.
real_scripts_aggregate_shards() {
  local file
  grep -qF "run_shards 'rust/test' run_shard" "$root/.moon/scripts/test.sh" || return 1
  grep -qF "run_shards 'rust/mutants' run_shard" "$root/.moon/scripts/mutants.sh" || return 1
  for file in "$root/.moon/scripts/test.sh" "$root/.moon/scripts/mutants.sh"; do
    grep -qF 'source "$(dirname "${BASH_SOURCE[0]}")/../../.github/ci/shards.sh"' "$file" || return 1
    if grep -nE '(run_shards|cargo)[^#]*\|\| true' "$file"; then return 1; fi
  done
  return 0
}

check 'valid shard count is echoed' pass valid_shard_count
check 'invalid shard counts are refused' pass invalid_shard_count
check 'all shards passing passes the gate' pass all_shards_pass
check 'failing shard blocks rust/test and rust/mutants' fail \
  failing_shard_blocks
check 'every shard runs exactly once' pass every_shard_runs
check 'one check run per required gate' pass one_check_run_per_gate
check 'mutants shards are 0-based' pass mutants_shard_is_zero_based
check 'real gate scripts aggregate every shard' pass real_scripts_aggregate_shards
