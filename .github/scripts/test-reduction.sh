#!/usr/bin/env bash
set -euo pipefail

# PR-reduction fixtures. The manifest keeps only the checks required on a
# pull request; checks moved to nightly must still block where they run.
# Everything here is offline: local files, jq and bash only.
root=$(cd "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
manifest="$root/.github/ci/required-checks.txt"
program="$root/.github/scripts/enforce-review-verdict.jq"
fixtures="$root/.github/scripts/require-fixtures.sh"
nightly="$root/.github/workflows/nightly.yml"
metrics="$root/.github/workflows/metrics.yml"
gates="$root/.github/workflows/gates.yml"
mutants="$root/.moon/scripts/mutants.sh"

command -v jq >/dev/null || {
  printf 'FAIL: jq is required for the offline fixtures\n' >&2
  exit 1
}
for file in "$manifest" "$program" "$fixtures" "$nightly" "$metrics" \
  "$gates" "$mutants"; do
  [ -f "$file" ] || {
    printf 'FAIL: missing %s\n' "$file" >&2
    exit 1
  }
done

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

# 1. The manifest is exactly the seven PR-required checks, in this order.
exact_manifest() {
  local expected="$tmp/required-checks.txt"
  cat > "$expected" <<'EOF'
review
rust
gates / rust/fmt
gates / rust/clippy
gates / rust/test
gates / rust/mutants
deny
EOF
  cmp -s "$manifest" "$expected"
}

# 2. Checks moved to nightly must not be required on a PR.
no_relocated_checks() {
  local item
  local -a relocated=(
    'site'
    'gates / rust/kani'
    'gates / rust/miri'
    'gates / rust/msrv'
    'metrics/complexity'
    'metrics/performance'
    'metrics/resources'
    'metrics/resources-proof'
    'metrics/resources-failure-proof'
    'metrics/resources-exit-proof (nonzero)'
    'metrics/resources-exit-proof (zero)'
    'metrics/budget-proof (slowdown)'
    'metrics/budget-proof (restored)'
    'metrics/budget-proof (head-raises)'
    'metrics/new-bench-proof (over)'
    'metrics/new-bench-proof (under)'
    'metrics/new-bench-proof (no-budget)'
    'metrics/new-bench-proof (dependency)'
    'metrics/aslr-spread'
  )
  for item in "${relocated[@]}"; do
    if grep -qF -- "$item" "$manifest"; then
      printf 'relocated check still required: %s\n' "$item" >&2
      return 1
    fi
  done
  return 0
}

# 3. A bot marker with a verdict but no meta line must fail the verdict jq.
#    A jq parse error must not count as the expected block.
unbound_verdict_exits() {
  local marker='<!-- opencode-review -->'
  local author=41898282
  local head=0123456789abcdef0123456789abcdef01234567
  local base=1111111111111111111111111111111111111111
  local bodyhash=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef
  local body comment status
  body=$(printf '%s\n%s\nreviewer\nno meta line here\n' \
    "$marker" '**Verdict: MERGE AS IS**')
  comment=$(jq -nc --argjson id 200 --argjson author "$author" \
    --arg body "$body" '{id:$id, user:{id:$author}, body:$body}')
  printf '%s\n' "$comment" | jq -rs \
    --arg marker "$marker" --argjson author "$author" \
    --arg head "$head" --arg base "$base" --arg bodyhash "$bodyhash" \
    "$(cat "$program")" > "$tmp/unbound.out" 2> "$tmp/unbound.err"
  status=$?
  if [ "$status" -eq 0 ]; then
    return 1
  fi

  grep -qF 'no matching head binding' "$tmp/unbound.err" || return 1
  return 0
}

# 4. A failed result blocks the gate, and both essentials stay in the manifest.
failing_essential_blocks() {
  local status=0
  RESULT=failure bash "$fixtures" > "$tmp/required.out" 2>&1 || status=$?
  [ "$status" -ne 0 ] || return 1
  grep -qFx 'rust' "$manifest" || return 1
  grep -qFx 'gates / rust/fmt' "$manifest" || return 1
  return 0
}

# 5. Nightly still runs every relocated job; the full mutant fan-out lives in
#    mutants.sh. The PR manifest is not the only place these checks exist.
nightly_wires_relocated_jobs() {
  local gate_line job
  grep -qF 'uses: ./.github/workflows/gates.yml' "$nightly" || return 1
  grep -qF 'uses: ./.github/workflows/metrics.yml' "$nightly" || return 1
  grep -qF 'uses: ./.github/workflows/docs.yml' "$nightly" || return 1

  for job in complexity performance resources resources-proof \
    resources-failure-proof resources-exit-proof budget-proof \
    new-bench-proof aslr-spread cpu-bound-run cpu-bound-summary; do
    grep -qE "^  ${job}:[[:space:]]*$" "$metrics" || return 1
  done

  grep -qF 'gate_set:' "$gates" || return 1
  gate_line=$(grep -F 'gate_set:' "$nightly" || true)
  for job in kani miri msrv mutants; do
    case "$gate_line" in
      *"\"$job\""*) ;;
      *) return 1 ;;
    esac
  done
  grep -qF 'mutants_scope: full' "$nightly" || return 1

  awk '
    /ATELIER_MUTANTS_SCOPE/ && /== full/ { inside=1 }
    inside && /cargo mutants/ { cmd=$0 }
    inside && /^fi$/ {
      if (cmd ~ /cargo mutants/ && cmd !~ /--in-diff/) found=1
      exit
    }
    END { exit(found ? 0 : 1) }
  ' "$mutants"
}

check 'required set holds the seven essentials' pass exact_manifest
check 'relocated contexts are not PR-required' pass no_relocated_checks
check 'unbound verdict still blocks review' pass unbound_verdict_exits
check 'a failing essential check blocks the gate' pass \
  failing_essential_blocks
check 'every relocated job is wired in nightly' pass \
  nightly_wires_relocated_jobs