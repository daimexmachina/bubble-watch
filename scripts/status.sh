#!/usr/bin/env bash
# STATUS, DERIVED — paste this output into a summary instead of typing numbers.
#
# Why this exists: on 2026-12-14 a stale test count (545 against a tree that derived 547) was quoted
# in three summaries, including two by the person arbitrating the cycle, because a number copied
# from a summary reads as a fact and nobody re-derives it. Chat text cannot be asserted against, so
# the only fix is to stop authoring the numbers: this script derives them, and a summary pastes
# what it prints. Same argument as `emit_pair()` — a page may not exist without its JSON, so a
# status line may not exist without its command.
#
# EXIT STATUS — a checker that prints a failure and returns 0 will be pasted as green.
#   0  every criterion this script can check is met
#   1  at least one checkable criterion is UNMET: dirty worktree, tree moved since the gate, release
#      not verifiable or not identical to the canonical page, tests failing, or a §4 ledger row with
#      no state token
#   2  it could not run at all (no checkout, no git)
#
# From a fresh clone this exits 1 BY DESIGN: `out/` and `site/` are untracked, so no clone can prove
# anything about the release. That is criterion 3a (the tool travels), not 3b (the release holds).
#
# Usage:  scripts/status.sh [gate-commit]
#   gate-commit  the commit the last verification was done at (default: the newest commit that
#                touched scripts/ or tests/, which is the set a clone check actually covers)
set -uo pipefail

REPO="${REPO:-$(git -C "$(dirname "${BASH_SOURCE[0]:-$0}")/.." rev-parse --show-toplevel 2>/dev/null)}"
if [ -z "$REPO" ] || [ ! -d "$REPO/.git" ]; then
  echo "status: cannot resolve the repo root from this script's location" >&2
  exit 2
fi
cd "$REPO" || exit 2

GATE="${1:-$(git log -1 --format=%h -- scripts tests 2>/dev/null)}"
HEAD_SHA="$(git rev-parse --short HEAD)"
HEAD_SUBJ="$(git log -1 --format=%s)"
rc=0
fail() { rc=1; }

echo "== bubble-watch status — derived $(date -u +%Y-%m-%dT%H:%M:%SZ) =="
echo "head:      $HEAD_SHA  $HEAD_SUBJ"
echo "gate base: ${GATE:-<none>}  (newest commit touching scripts/ or tests/)"

# 0. The working tree. `git diff GATE HEAD` compares COMMITS; this script EXECUTES the working copy,
#    so a dirty tree means the report describes code that no commit contains. On 2026-12-14 that
#    produced two different ledger counts from one repository minutes apart, both pasted as true,
#    and neither reader could tell which code had produced which number.
dirty="$(git status --porcelain 2>/dev/null | wc -l | tr -d ' ')"
if [ "$dirty" -eq 0 ]; then
  echo "worktree:  clean"
else
  echo "worktree:  DIRTY ($dirty file(s)) — this report describes files no commit contains:"
  git status --porcelain | head -10 | sed 's/^/           /'
  fail
fi

# 1. Has the tree moved underneath the verification?
if [ -n "$GATE" ]; then
  drift="$(git diff --stat "$GATE" HEAD -- scripts tests 2>/dev/null)"
  if [ -z "$drift" ]; then
    echo "gate:      empty diff $GATE..HEAD over scripts/ tests/ — the gate still describes HEAD"
  else
    echo "gate:      TREE MOVED since $GATE — the recorded verification describes an older tree:"
    printf '%s\n' "$drift" | sed 's/^/           /'
    fail
  fi
else
  echo "gate:      no scripts/ or tests/ commit found — nothing to compare"
  fail
fi

# 2. The published pair: newest by name, and whether the canonical file equals it.
newest_json="$(ls -1 out/ai-bubble-watch-*.json 2>/dev/null | sort | tail -1)"
newest_html="$(ls -1 out/ai-bubble-watch-*.html 2>/dev/null | sort | tail -1)"
if [ -n "$newest_html" ]; then
  h_new="$(md5sum "$newest_html" | cut -c1-12)"
  h_site="$(md5sum site/latest.html 2>/dev/null | cut -c1-12)"
  same="NO — site/latest.html is not the newest artifact"
  [ "$h_new" = "$h_site" ] && same="yes"
  echo "artifact:  $(basename "$newest_html")  md5 $h_new  ($(wc -c <"$newest_html") B)"
  [ -n "$newest_json" ] && echo "           $(basename "$newest_json")  md5 $(md5sum "$newest_json" | cut -c1-12)  ($(wc -c <"$newest_json") B)"
  echo "canonical: site/latest.html md5 ${h_site:-<missing>}  identical: $same"
  [ "$h_new" = "$h_site" ] || fail
else
  echo "release:   NOT VERIFIABLE FROM THIS CHECKOUT — out/ and site/ are untracked, so no clone"
  echo "           can prove anything about the release. This is criterion 3a (the tool travels),"
  echo "           not 3b (the release holds): run from the working checkout for 3b."
  fail
fi

# 3. Tests, derived: the count is summed from the runs, never copied.
if command -v cargo >/dev/null 2>&1; then
  log="$(cargo test 2>&1)"
  counts="$(printf '%s\n' "$log" | grep -E '^test result:' | awk '{s+=$4; b+=1} END{print b" "s}')"
  binaries="$(printf '%s' "$counts" | awk '{print $1}')"
  passed="$(printf '%s' "$counts" | awk '{print $2}')"
  if printf '%s' "$log" | grep -qE '^(test result: FAILED|error(\[|:))'; then
    echo "tests:     FAILED — this paste is not green"
    printf '%s\n' "$log" | grep -E '^(test result:|error|failures:)' | head -6 | sed 's/^/           /'
    fail
  else
    echo "tests:     $passed passed across $binaries binaries  (cargo test, sum of 'test result: ok. N passed')"
  fi
else
  echo "tests:     cargo not found — count NOT derived, do not quote one"
  fail
fi

# 4. Ledger rows, classified. Only §4's table counts: §8's candidate table also has dated rows, and
#    counting them as "owed" was this script's first bug — found by running it from a clone, which is
#    the argument for running the tool rather than trusting it. Candidates are out of scope BY
#    CONTRACT and are counted on their own line, so "zero owed" and "a queued item" stay distinct.
if [ -f AUTHORIZATION.md ]; then
  section="$(awk '/^## 4\. Ledger/{f=1} /^## /&&!/^## 4\. Ledger/&&f{f=0} f' AUTHORIZATION.md)"
  rows="$(printf '%s\n' "$section" | grep -c '^| 20' || true)"
  closed="$(printf '%s\n' "$section" | grep '^| 20' | grep -c 'CLOSED' || true)"
  unrepro="$(printf '%s\n' "$section" | grep '^| 20' | grep -c 'CLOSED-but-unreproducible' || true)"
  perm="$(printf '%s\n' "$section" | grep '^| 20' | grep -c 'DECLARED PERMANENT' || true)"
  owed="$(printf '%s\n' "$section" | grep '^| 20' | grep -c 'OWED-by-' || true)"
  blank=$((rows - closed - perm))
  echo "ledger:    §4 holds $rows rows — $closed CLOSED (incl. $unrepro declared unreproducible), $perm DECLARED PERMANENT"
  if [ "$owed" -gt 0 ]; then
    echo "           UNMET: $owed row(s) are OWED-by-<name> — no phase may close with one:"
    printf '%s\n' "$section" | grep '^| 20' | grep 'OWED-by-' | cut -c1-120 | sed 's/^/           /'
    fail
  fi
  if [ "$blank" -ne 0 ]; then
    # Not the same claim as "owed". These rows may be closed in meaning and silent in text, which is
    # unenforceable: a reader cannot tell a done row from an owed one without re-reading the prose.
    echo "           UNMET: $blank row(s) carry NO state token — the four-state rule cannot be checked"
    echo "           mechanically until each says CLOSED, CLOSED-but-unreproducible, DECLARED PERMANENT"
    echo "           or OWED-by-<name>:"
    printf '%s\n' "$section" | grep '^| 20' | grep -v 'CLOSED' | grep -v 'DECLARED PERMANENT' \
      | cut -c1-120 | sed 's/^/           /'
    fail
  fi
  if [ "$blank" -eq 0 ] && [ "$owed" -eq 0 ]; then
    echo "           every row states its state — nothing owed and nothing unclassified"
  fi
  cands="$(grep -c '^| 20' AUTHORIZATION.md || true)"
  cands=$((cands - rows))
  if [ "$cands" -gt 0 ]; then
    echo "candidates: $cands row(s) outside §4 (queued out of scope by contract — not owed, not closed)"
  fi
else
  echo "ledger:    no AUTHORIZATION.md — row states unknown"
  fail
fi

if [ "$rc" -eq 0 ]; then
  echo "RESULT:    every checkable criterion is met — this paste is green"
else
  echo "RESULT:    UNMET CRITERION(S) — this paste is NOT green; exit 1"
fi
echo "== end. Every line above is re-runnable; paste it, do not retype it. =="
exit "$rc"
