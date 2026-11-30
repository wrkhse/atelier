#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/../../.github/ci/shards.sh"

fail() {
  echo "mutants: $*" >&2
  exit 1
}

n=$(shard_count)

# One job per shard keeps total mutation build concurrency within the
# container budget that was sized for a single three-job run.
jobs=3
if (( n > 1 )); then jobs=1; fi

# Full scope needs no diff; diff scope fails closed without a reachable base.
if [[ "${ATELIER_MUTANTS_SCOPE:-}" == full ]]; then
  if (( n == 1 )); then
    exec cargo mutants --timeout 120 --jobs 3
  fi
  args=(--timeout 120 --jobs "$jobs")
else
  diff=${ATELIER_MUTANTS_DIFF:-}

  if [[ ! -f "$diff" || ! -s "$diff" ]]; then
    base=${ATELIER_BASE:-origin/main}

    if ! command -v git >/dev/null; then
      fail "git is unavailable; set ATELIER_MUTANTS_DIFF to a non-empty file"
    fi
    if ! root=$(git rev-parse --show-toplevel 2>/dev/null); then
      fail "no Git worktree; set ATELIER_MUTANTS_DIFF to a non-empty file"
    fi
    if ! commit=$(
      git rev-parse --verify --quiet --end-of-options "$base^{commit}"
    ); then
      fail "base $base is unavailable; set ATELIER_BASE to a reachable commit"
    fi

    diff="$root/target/mutants.diff"
    mkdir -p "$root/target"

    if ! git -C "$root" diff "$commit"...HEAD -- '*.rs' > "$diff"; then
      fail "could not compute the Rust diff from $base to HEAD"
    fi
  fi

  args=(--in-diff "$diff" --timeout 120 --jobs "$jobs")
fi

if (( n == 1 )); then
  exec cargo mutants "${args[@]}"
fi

run_shard() {
  printf 'rust/mutants: shard %s/%s starting\n' "$((SHARD_K + 1))" "$SHARDS"
  cargo mutants "${args[@]}" \
    --shard "$SHARD_K/$SHARDS" \
    --output "$PWD/mutants.out/shard-$SHARD_INDEX"
}

run_shards 'rust/mutants' run_shard
