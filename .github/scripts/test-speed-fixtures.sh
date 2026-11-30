#!/usr/bin/env bash
set -euo pipefail

# Named, offline fixtures for the CI-speed change: the four gate contexts
# keep their names and required-check lines, and a planted task failure
# fails its own named gate. Only jq and the reporter built by the workflow
# are used; the checkout is read, never written.
root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
reporter_dir="$root/target/x86_64-unknown-linux-musl/release"
REPORTER="${REPORTER:-$reporter_dir/atelier-reporter}"
workflow="$root/.github/workflows/gates.yml"
required="$root/.github/ci/required-checks.txt"
fixture="$root/reporter/tests/fixtures/ci-report-pass.json"

: "${REPORTER:?REPORTER is required}"
: "${GATE:?GATE is required}"

if [[ ! -f "$REPORTER" || ! -x "$REPORTER" ]]; then
  printf '::error::REPORTER is not a regular executable file: %s\n' \
    "$REPORTER" >&2
  exit 1
fi

case "$GATE" in
  rust/fmt|rust/clippy|rust/test|rust/mutants) ;;
  *)
    printf '::error::unsupported GATE: %s\n' "$GATE" >&2
    exit 1
    ;;
esac

for file in "$workflow" "$required" "$fixture"; do
  [ -f "$file" ] || {
    printf '::error::missing fixture input: %s\n' "$file" >&2
    exit 1
  }
done

command -v jq >/dev/null || {
  echo '::error::jq is required for the offline fixtures' >&2
  exit 1
}

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

pass() {
  printf 'ok: %s\n' "$1"
}

fail() {
  printf '::error::%s: %s\n' "$1" "$2" >&2
  exit 1
}

# The default gate_set JSON in one of the workflow's callable sections.
gate_default() {
  awk -v section="$1" '
    $0 == "  " section ":" { inside=1; next }
    inside && /^  [a-z_]+:[[:space:]]*$/ { inside=0 }
    inside && /gate_set:/ { want=1; next }
    inside && want && /default:/ {
      sub(/^[[:space:]]*default:[[:space:]]*/, "", $0)
      print
      exit
    }
  ' "$workflow" | tr -d "'"
}

# True when the gate job's strategy has no max-parallel line.
no_max_parallel() {
  awk '
    /^  gate:[[:space:]]*$/ { job=1; next }
    job && /^  [A-Za-z0-9_-]+:[[:space:]]*$/ { exit }
    job && /^[[:space:]]*strategy:[[:space:]]*$/ { strategy=1; next }
    job && strategy && /^[[:space:]]*steps:/ { exit }
    job && strategy && /max-parallel/ { found=1 }
    END { exit(found ? 1 : 0) }
  ' "$workflow"
}

# The reporter runs with no job-summary path, so fixtures cannot write to
# the step summary.
reporter() {
  env -u GITHUB_STEP_SUMMARY "$REPORTER" "$@"
}

all_four() {
  local name='all four gate contexts still run with the same names'
  local section value check status=0

  grep -qF 'name: "rust/${{ matrix.gate }}"' "$workflow" \
    || fail "$name" 'the matrix job name changed'

  for section in workflow_call workflow_dispatch; do
    value=$(gate_default "$section")
    printf '%s\n' "$value" \
      | jq -e '. == ["fmt","clippy","test","mutants"]' >/dev/null 2>&1 \
      || fail "$name" "$section gate_set is not the four gates"
  done

  no_max_parallel \
    || fail "$name" 'the gate strategy still caps parallelism'

  for check in 'gates / rust/fmt' 'gates / rust/clippy' \
    'gates / rust/test' 'gates / rust/mutants'; do
    grep -qFx "$check" "$required" \
      || fail "$name" "$check is no longer required"
  done

  cat > "$tmp/four.txt" <<'EOF'
rust/fmt: passed
rust/clippy: passed
rust/test: passed
rust/mutants: passed
EOF

  set +e
  reporter --report "$fixture" \
    --gate rust/fmt --gate rust/clippy --gate rust/test \
    --gate rust/mutants > "$tmp/out" 2> "$tmp/err"
  status=$?
  set -e
  [ "$status" -eq 0 ] \
    || fail "$name" "reporter exited $status: $(cat "$tmp/err")"
  cmp -s "$tmp/out" "$tmp/four.txt" \
    || fail "$name" "unexpected reporter stdout: $(cat "$tmp/out")"
  pass "$name"
}

planted() {
  local name='a planted fault fails its named check'
  local task=${GATE##*/}
  local status=0

  printf '%s: passed\n' "$GATE" > "$tmp/one.txt"

  set +e
  reporter --report "$fixture" --gate "$GATE" \
    > "$tmp/control.out" 2> "$tmp/control.err"
  status=$?
  set -e
  [ "$status" -eq 0 ] \
    || fail "$name" "control exited $status: $(cat "$tmp/control.err")"
  cmp -s "$tmp/control.out" "$tmp/one.txt" \
    || fail "$name" "control stdout: $(cat "$tmp/control.out")"

  # Change only the first run-task action on this gate. The marker file is
  # written from jq so a report with no matching action fails closed.
  jq --arg task "$task" '
    . as $report
    | reduce range(0; ($report.actions | length)) as $i (
        { actions: [], planted: false };
        if .planted then
          .actions += [$report.actions[$i]]
        else
          $report.actions[$i] as $action
          | if ($action.node.action == "run-task")
              and (($action.node.params.target // "") | endswith(":" + $task))
            then
              .actions += [
                $action
                | .status = "failed"
                | .label = "RunTask(planted-fault)"
              ]
              | .planted = true
            else
              .actions += [$action]
            end
        end
      )
    | .actions as $actions
    | { report: ($report | .actions = $actions), planted: .planted }
  ' "$fixture" > "$tmp/plant.json" \
    || fail "$name" 'could not build the planted report'
  jq -r '.planted | if . then "planted" else empty end' "$tmp/plant.json" \
    > "$tmp/marker" || fail "$name" 'could not read the plant marker'
  [ -s "$tmp/marker" ] \
    || fail "$name" "no run-task action matched :$task"
  jq '.report' "$tmp/plant.json" > "$tmp/planted.json" \
    || fail "$name" 'could not write the planted report'

  printf '%s: failed\n' "$GATE" > "$tmp/one.txt"

  status=0
  set +e
  reporter --report "$tmp/planted.json" --gate "$GATE" \
    > "$tmp/out" 2> "$tmp/err"
  status=$?
  set -e
  [ "$status" -ne 0 ] \
    || fail "$name" 'the planted fault still passed its gate'
  cmp -s "$tmp/out" "$tmp/one.txt" \
    || fail "$name" "unexpected reporter stdout: $(cat "$tmp/out")"
  if grep -Eqi 'missing regular report|empty report|oversized report' \
    "$tmp/err"; then
    fail "$name" "the report was not read: $(cat "$tmp/err")"
  fi
  pass "$name"
}

all_four
planted
