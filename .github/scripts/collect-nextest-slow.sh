#!/usr/bin/env bash
set -euo pipefail

# Extract the final Summary section's SLOW lines from a nextest log. Inline
# SLOW lines before Summary are progress notes, not reported results. The
# list only informs the nightly summary; it never changes a gate verdict.
fail() {
  printf '::error::collect-nextest-slow: %s\n' "$*" >&2
  exit 1
}

if (( $# != 2 )); then
  fail "expected <nextest-log> <out-file>, got $# argument(s)"
fi
log=$1
out=$2

[[ -f "$log" && ! -L "$log" && -s "$log" ]] \
  || fail "nextest log '$log' is not a plain non-empty file"

# Strip colour escapes first; a coloured Summary must still set the flag.
# Trim the indent so each line starts at SLOW, which eases exact diffs.
awk '
  { gsub(/\033\[[0-9;]*m/, "") }
  /^[[:space:]]*Summary[[:space:]]+[[] / { summary = 1; next }
  summary && /^[[:space:]]*SLOW[[:space:]]+[[] / {
    sub(/^[[:space:]]+/, "")
    print
  }
' "$log" > "$out"

[[ -f "$out" && ! -L "$out" ]] \
  || fail "out-file '$out' is not a plain file"

count=$(wc -l < "$out")
count=$((count))
printf 'SLOW list: %d test(s)\n' "$count"

if [[ -n "${GITHUB_STEP_SUMMARY:-}" ]]; then
  {
    printf '### nextest SLOW list\n\n'
    printf '5s threshold from .config/nextest.toml; report only.\n\n'
    if (( count > 0 )); then
      printf '```text\n'
      cat -- "$out"
      printf '```\n'
    else
      printf 'No SLOW tests.\n'
    fi
  } >> "$GITHUB_STEP_SUMMARY"
fi
