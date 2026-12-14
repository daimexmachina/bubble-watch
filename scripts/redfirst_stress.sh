#!/usr/bin/env bash
# RED-FIRST EVIDENCE FOR `stress_pair` — re-runnable, not a transcript.
#
# WHAT THIS PROVES
#   In the tree BEFORE the fix (258f0f6 = eaa1e8a^), the trend table formatted the baseline and the
#   current value independently with `{then:.1}` / `{now:.1}`. Two runs one ulp apart are the same
#   reading; across a `.x5` boundary they printed as two numbers ("59.0" vs "58.9") and the page
#   reported a move the channel did not make.
#
# WHAT THIS DOES NOT PROVE
#   It is not a red→green of one identical call. `stress_pair` cannot exist in the pre-fix tree, so
#   the red half reproduces the DEFECT at the site the fix was applied to (the formatting the trend
#   row used), and the green half lives in the current tree:
#       cargo test --lib a_reading_that_did_not_move_prints_as_one_number
#   For a fix-shaped guard that is the strongest available demonstration. Anything claiming a
#   failing call to a function that was not yet written is claiming more than a worktree can show.
#
# EXIT CODES
#   0  the defect reproduced (left "59.0", right "58.9") — the guard's red is demonstrated
#   1  it did NOT reproduce: either the tree changed, or the property is already fixed there, and the
#      ledger row must not claim red-first
#   2  setup failure (worktree could not be created, cargo missing)
#
# COST: first run compiles the crate in a fresh worktree (~2-4 min). Subsequent runs, if worktrees are
# reused, do not. The worktree is always torn down, including on failure.
set -uo pipefail

REPO="${REPO:-$(git -C "$(dirname "${BASH_SOURCE[0]:-$0}")/.." rev-parse --show-toplevel 2>/dev/null)}"
if [ -z "$REPO" ] || [ ! -d "$REPO/.git" ]; then
  echo "redfirst_stress: cannot resolve the repo root from this script's location" >&2
  exit 2
fi
PREFIX="${PREFIX:-258f0f6}"   # eaa1e8a^ — the commit before stress_pair
WT=""

cleanup() {
  if [ -n "$WT" ] && [ -d "$WT" ]; then
    git -C "$REPO" worktree remove --force "$WT" >/dev/null 2>&1
    git -C "$REPO" worktree prune >/dev/null 2>&1
  fi
}
trap cleanup EXIT

command -v cargo >/dev/null || { echo "cargo not found" >&2; exit 2; }

WT="$(mktemp -d "${TMPDIR:-/tmp}/bw-redfirst.XXXXXX")"
rmdir "$WT" 2>/dev/null

if ! git -C "$REPO" worktree add --detach "$WT" "$PREFIX" >/dev/null 2>&1; then
  echo "could not create a worktree at $PREFIX in $REPO" >&2
  WT=""
  exit 2
fi

head_sha="$(git -C "$WT" rev-parse --short HEAD)"
echo "worktree: $WT @ $head_sha (pre-fix)"

if grep -q "fn stress_pair" "$WT/src/report/html.rs"; then
  echo "REFUSING: $PREFIX already contains stress_pair; it is not a pre-fix tree" >&2
  exit 1
fi

cp "$REPO/scripts/redfirst_stress.rs.in" "$WT/tests/redfirst_stress.rs"

out="$(cd "$WT" && cargo test --test redfirst_stress 2>&1)"
status=$?
printf '%s\n' "$out" | grep -E "left:|right:|panicked|test result" || true

if [ "$status" -eq 0 ]; then
  echo "FAIL: the test PASSED on a pre-fix tree — the defect does not reproduce, so this row's" >&2
  echo "      red-first claim is unsupported. Do not record it." >&2
  exit 1
fi

if ! printf '%s' "$out" | grep -q 'left: "59.0"'; then
  echo "FAIL: it failed, but not for the recorded reason (expected left: \"59.0\")" >&2
  exit 1
fi
if ! printf '%s' "$out" | grep -q 'right: "58.9"'; then
  echo "FAIL: it failed, but not for the recorded reason (expected right: \"58.9\")" >&2
  exit 1
fi

echo "PASS: red reproduced — 59.0 vs 58.9 for one unchanged reading."
echo "green half: cargo test --lib a_reading_that_did_not_move_prints_as_one_number"
exit 0
