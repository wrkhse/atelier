#!/usr/bin/env bash
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/../../.github/ci/shards.sh"

n=$(shard_count)

# Preserve the unsharded command for callers outside the sharded gate.
if (( n == 1 )); then
  cargo test --workspace --all-features --locked
  exit
fi

# nextest does not run doctests, so run them once per task invocation,
# outside the partition loop; the test gate still covers them.
cargo test --workspace --all-features --locked --doc

run_shard() {
  printf 'rust/test: shard %s/%s starting\n' "$SHARD_INDEX" "$SHARDS"
  cargo nextest run --workspace --all-features --locked \
    --partition "slice:$SHARD_INDEX/$SHARDS"
}

run_shards 'rust/test' run_shard
