#!/usr/bin/env bash
set -euo pipefail

# Build-layer cache and nightly SLOW-list fixtures. The cache lives in image
# layers: no runtime mount or containment check may change. Everything here
# is offline: local files, jq, awk and bash only.
root=$(cd "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
inspection="$root/.github/ci/inspection.json"
program="$root/.github/ci/contained.jq"
run="$root/.github/ci/run.sh"
entrypoint="$root/.github/ci/entrypoint.sh"
gates="$root/.github/workflows/gates.yml"
nightly="$root/.github/workflows/nightly.yml"
config="$root/.config/nextest.toml"
manifest="$root/.github/ci/required-checks.txt"
collector="$root/.github/scripts/collect-nextest-slow.sh"

command -v jq >/dev/null || {
  printf 'FAIL: jq is required for the offline fixtures\n' >&2
  exit 1
}
for file in "$inspection" "$program" "$run" "$entrypoint" "$gates" \
  "$nightly" "$config" "$manifest" "$collector"; do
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

# 1. The saved inspection still satisfies the exact containment filter, and
#    a failed moon ci still leaves the gate container with a nonzero exit.
#    No writable cache mount appears in the create() calls.
containment_fixture() {
  local needle
  jq -e --arg network none --from-file "$program" --args \
    'bind:/home/runner/work/_temp/atelier-reports:/reports' \
    < "$inspection" >/dev/null || return 1
  grep -qF '($h.Mounts | all(.ReadOnly == true))' "$program" || return 1
  for needle in \
    'contained "$name" "$network" "${sources[@]}"' \
    'start "atelier-$container_mode-$id" || status=$?' \
    'type=bind,source=$source,target=/source,readonly'; do
    grep -qF -- "$needle" "$run" || return 1
  done
  for needle in 'type=volume' 'target=/work/target'; do
    if grep -qF -- "$needle" "$run"; then return 1; fi
  done
  grep -qF -- 'moon ci ":${gate##*/}" || status=$?' "$entrypoint" || return 1
  grep -qF -- 'exit "$status"' "$entrypoint" || return 1
  return 0
}

# 2. The image is prebuilt into the Actions layer cache and loaded. run.sh
#    only uses that image, or builds the same one; it mounts no cache.
cached_image_fixture() {
  local needle
  for needle in \
    'uses: docker/setup-buildx-action@b5ca514318bd6ebac0fb2aedd5d36ec1b5c232a2 # v3.10.0' \
    'uses: docker/build-push-action@14487ce63c7a62a4a324b0bfb37086795e31c6c1 # v6.16.0' \
    'context: .github/ci' \
    'file: .github/ci/Dockerfile' \
    'tags: atelier-gates' \
    'load: true' \
    'cache-from: type=gha,scope=atelier-gates' \
    'cache-to: type=gha,mode=max,scope=atelier-gates,ignore-error=true'; do
    grep -qF -- "$needle" "$gates" || return 1
  done
  grep -qF -- 'if ! docker image inspect atelier-gates' "$run" || return 1
  grep -qF -- 'docker build --tag atelier-gates' "$run" || return 1
  return 0
}

# 3. The SLOW list comes from a nightly job on a real nextest profile, and
#    is not a new required pull-request check.
nightly_slow_wiring() {
  local job="$tmp/nextest-slow-job.txt" needle

  if grep -qF -- 'pull_request:' "$nightly"; then return 1; fi
  if grep -qF -- 'nextest-slow' "$manifest"; then return 1; fi
  grep -qE '^  nextest-slow:[[:space:]]*$' "$nightly" || return 1

  # Take the job's own block: from its key to the next top-level job key.
  awk '
    /^  nextest-slow:[[:space:]]*$/ { inside=1; next }
    inside && /^  [a-z]/ { exit }
    inside { print }
  ' "$nightly" > "$job"
  [ -s "$job" ] || return 1
  for needle in \
    'cargo nextest run' \
    'collect-nextest-slow.sh' \
    'name: nextest-slow-list' \
    'upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9'; do
    grep -qF -- "$needle" "$job" || return 1
  done

  for needle in \
    '[profile.slow]' \
    'slow-timeout = "5s"' \
    'final-status-level = "slow"'; do
    grep -qF -- "$needle" "$config" || return 1
  done
  if grep -qF -- 'terminate-after' "$config"; then return 1; fi
  return 0
}

# 4. The collector takes only Summary-section SLOW lines, strips ANSI color,
#    writes one exact line, counts it, and reports an empty list as such.
slow_list_fixture() {
  local log="$tmp/nextest.log" out="$tmp/slow.out" list="$tmp/slow.txt"
  local summary="$tmp/summary" expected="$tmp/slow-expected.txt"
  local empty_log="$tmp/no-slow.log" empty_out="$tmp/no-slow.out"
  local empty_list="$tmp/no-slow.txt" empty_summary="$tmp/no-slow-summary"

  # The colored inline SLOW before Summary is a decoy; only the colored one
  # inside the Summary section may reach the list.
  printf '\033[2m   RUN project::basic tests::decoy\033[0m\n' > "$log"
  printf '\033[33mSLOW [   0.250s] project::basic tests::decoy\033[0m\n' >> "$log"
  printf '\033[1mSummary [   0.010s]\033[0m\n' >> "$log"
  printf '\033[33mSLOW [   8.001s] project::basic tests::slow_one\033[0m\n' >> "$log"

  printf 'SLOW [   8.001s] project::basic tests::slow_one\n' > "$expected"
  : > "$summary"
  GITHUB_STEP_SUMMARY="$summary" \
    bash "$collector" "$log" "$list" > "$out" 2>&1 || return 1
  cmp -s "$list" "$expected" || return 1
  grep -qF 'SLOW list: 1 test(s)' "$out" || return 1
  grep -qF '### nextest SLOW list' "$summary" || return 1
  grep -qF 'SLOW [   8.001s] project::basic tests::slow_one' "$summary" \
    || return 1

  printf '\033[1mSummary [   0.009s]\033[0m\n' > "$empty_log"
  printf '\033[32mPASS project::basic tests::ok\033[0m\n' >> "$empty_log"
  : > "$empty_summary"
  GITHUB_STEP_SUMMARY="$empty_summary" \
    bash "$collector" "$empty_log" "$empty_list" > "$empty_out" 2>&1 \
    || return 1
  [ -f "$empty_list" ] && [ ! -L "$empty_list" ] && [ ! -s "$empty_list" ] \
    || return 1
  grep -qF 'No SLOW tests.' "$empty_summary" || return 1
  return 0
}

# 5. Run the real verdict tail with a planted moon failure. Static strings
#    cannot show whether a gate failure still leaves with a nonzero status.
planted_gate_failure() {
  local script="$tmp/entrypoint-verdict.sh" work="$tmp/work"
  local dest="$tmp/reports/ci-report.json" out="$tmp/planted.out"
  local err="$tmp/planted.err" status control

  # Execute entrypoint.sh's real verdict tail: a stubbed moon ci fails,
  # writes a report, and the copied script must leave with that status.
  mkdir -p "$work/.moon/cache" "$tmp/reports"
  {
    printf '#!/usr/bin/env bash\n'
    printf 'set -euo pipefail\n'
    printf 'cd -- %q\n' "$work"
    printf 'gate=rust/fmt\nstatus=0\n'
    printf 'moon() {\n'
    printf '  printf "{}" > .moon/cache/ciReport.json\n'
    printf '  return "${PLANTED_STATUS:?PLANTED_STATUS is required}"\n'
    printf '}\n'
    awk '
      /^# moon.s own status/ { found = 1 }
      found { print }
    ' "$entrypoint" | sed "s#/reports/ci-report.json#${dest}#"
  } > "$script"
  [ -s "$script" ] || return 1
  grep -qF 'moon ci ":${gate##*/}" || status=$?' "$script" || return 1
  grep -qF 'exit "$status"' "$script" || return 1

  set +e
  PLANTED_STATUS=7 bash "$script" > "$out" 2> "$err"
  status=$?
  set -e
  [ "$status" -eq 7 ] || return 1
  if grep -qF 'moon ci wrote no report' "$err"; then return 1; fi
  [ -f "$dest" ] && [ -s "$dest" ] || return 1

  set +e
  PLANTED_STATUS=0 bash "$script" > "$out" 2> "$err"
  control=$?
  set -e
  [ "$control" -eq 0 ] || return 1
  return 0
}

check 'gate containment and failure path unchanged' pass containment_fixture
check 'gate image layers use the Actions cache' pass cached_image_fixture
check 'nightly wires a real SLOW-list job' pass nightly_slow_wiring
check 'SLOW collector extracts the exact list' pass slow_list_fixture
check 'a planted gate failure still blocks' pass planted_gate_failure
