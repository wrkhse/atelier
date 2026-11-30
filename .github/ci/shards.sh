#!/usr/bin/env bash
# Shared shard plumbing for the test and mutants gates. Sourced, never run
# directly. A gate's one check fails when any of its shards fails.

# The gate sets ATELIER_SHARDS; local callers get the unsharded behaviour.
shard_count() {
  local n=${ATELIER_SHARDS:-1}
  if [[ ! "$n" =~ ^[1-9][0-9]*$ ]] || (( n > 8 )); then
    printf 'shards: ATELIER_SHARDS must be a positive integer at most 8, not %s\n' "$n" >&2
    return 2
  fi
  printf '%s\n' "$n"
}

# run_shards LABEL FUNCTION: launch FUNCTION once per shard with SHARD_INDEX
# 1..N, SHARD_K 0..N-1, and SHARDS=N exported, wait for every one, and return
# nonzero if any shard did. The caller's `set -e` cannot abort the wait loop:
# waits run in `if` conditions.
run_shards() {
  local label=$1 fn=$2 n k status=0
  local -a pids=()
  n=$(shard_count) || return $?
  export SHARDS=$n
  for ((k = 1; k <= n; k++)); do
    (
      export SHARD_INDEX=$k
      # nextest's slice:m/n is 1-based (SHARD_INDEX); cargo-mutants' --shard
      # k/n is 0-based and requires k < n, so pass SHARD_K to that gate.
      export SHARD_K=$((k - 1))
      "$fn"
    ) &
    pids+=("$!")
  done
  for ((k = 1; k <= n; k++)); do
    if wait "${pids[$((k - 1))]}"; then
      printf '%s: shard %d/%d passed\n' "$label" "$k" "$n"
    else
      printf '%s: shard %d/%d FAILED\n' "$label" "$k" "$n" >&2
      status=1
    fi
  done
  return "$status"
}
