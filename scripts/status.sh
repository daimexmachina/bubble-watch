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
# Usage:  scripts/status.sh [gate-commit]
#   gate-commit  the commit the last verification was done at (default: the newest commit that
#                touched scripts/ or tests/, which is the set a clone check actually covers)
#
# Exit codes: 0 always when the report was produced; 2 when it cannot run (no checkout, no git,
# no cargo). A status script that fails on a missing tool reports that, rather than an empty line
# that looks like "nothing to report".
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

echo "== bubble-watch status — derived $(date -u +%Y-%m-%dT%H:%M:%SZ) =="
echo "head:      $HEAD_SHA  $HEAD_SUBJ"
echo "gate base: ${GATE:-<none>}  (newest commit touching scripts/ or tests/)"

# 1. Has the tree moved underneath the verification?
if [ -n "$GATE" ]; then
  drift="$(git diff --stat "$GATE" HEAD -- scripts tests 2>/dev/null)"
  if [ -z "$drift" ]; then
    echo "gate:      empty diff $GATE..HEAD over scripts/ tests/ — the gate still describes HEAD"
  else
    echo "gate:      TREE MOVED since $GATE — the recorded verification describes an older tree:"
    printf '%s\n' "$drift" | sed 's/^/           /'
  fi
else
  echo "gate:      no scripts/ or tests/ commit found — nothing to compare"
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
else
  echo "artifact:  no out/*.html — nothing emitted in this checkout"
fi

# 3. Tests, derived: the count is summed from the runs, never copied.
if command -v cargo >/dev/null 2>&1; then
  counts="$(cargo test 2>&1 | grep -E '^test result:' | awk '{s+=$4; b+=1} END{print b" "s}')"
  binaries="${counts%% *}"
  passed="${counts##* }"
  echo "tests:     $passed passed across $binaries binaries  (cargo test, sum of 'test result: ok. N passed')"
else
  echo "tests:     cargo not found — count NOT derived, do not quote one"
fi

# 4. Ledger rows, classified. A row that is neither closed nor declared is an owed row.
if [ -f AUTHORIZATION.md ]; then
  rows="$(grep -c '^| 20' AUTHORIZATION.md 2>/dev/null || echo 0)"
  closed="$(grep '^| 20' AUTHORIZATION.md | grep -c 'CLOSED' || true)"
  unrepro="$(grep '^| 20' AUTHORIZATION.md | grep -c 'CLOSED-but-unreproducible' || true)"
  perm="$(grep '^| 20' AUTHORIZATION.md | grep -c 'DECLARED PERMANENT' || true)"
  other=$((rows - closed - perm))
  echo "ledger:    $rows rows — $closed CLOSED (incl. $unrepro declared unreproducible), $perm DECLARED PERMANENT"
  if [ "$other" -ne 0 ]; then
    echo "           $other row(s) in neither state — owed:"
    grep '^| 20' AUTHORIZATION.md | grep -v 'CLOSED' | grep -v 'DECLARED PERMANENT' | cut -c1-140 | sed 's/^/           /'
  else
    echo "           every row is CLOSED or DECLARED PERMANENT — nothing owed"
  fi
else
  echo "ledger:    no AUTHORIZATION.md — row states unknown"
fi

echo "== end. Every line above is re-runnable; paste it, do not retype it. =="
exit 0
