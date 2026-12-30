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

# 2. The published pair, read from the MANIFEST, never by sorting filenames.
#
# `ls | sort | tail -1` was the first version and it was a false-alarm generator waiting to happen: the
# moment a date has two runs the "newest" is whichever suffix sorts last alphabetically, so the release
# check would go NO on a day when both files were correct. The manifest answers "which artifact is this
# date's" and "what is the release" in one read, and it is the same read — one fact, one home.
MANIFEST=ARCHIVE_MANIFEST.json
rel_date="$(grep -o '"date": *"[0-9-]*"' "$MANIFEST" | tail -1 | cut -d'"' -f4)"
rel_run="$(grep -o '"run_id": *"[^"]*"' "$MANIFEST" | tail -1 | cut -d'"' -f4)"
rel_html="$(grep -o '"html_sha256": *"[a-f0-9]*"' "$MANIFEST" | tail -1 | cut -d'"' -f4)"
rel_json="$(grep -o '"json_sha256": *"[a-f0-9]*"' "$MANIFEST" | tail -1 | cut -d'"' -f4)"
rel_by="$(grep -o '"verified_by": *"[^"]*"' "$MANIFEST" | tail -1 | cut -d'"' -f4)"
rel_at="$(grep -o '"verified_at": *"[^"]*"' "$MANIFEST" | tail -1 | cut -d'"' -f4)"

base="out/ai-bubble-watch-${rel_date}"
newest_html="${base}.${rel_run}.html"
newest_json="${base}.${rel_run}.json"
[ -f "$newest_html" ] || { newest_html="${base}.html"; newest_json="${base}.json"; }
if [ -f "$newest_html" ]; then
  # ONE MEASURE ON BOTH SIDES OF EVERY EQUALITY, and TWO DIFFERENT QUESTIONS, not one.
  #
  # Two corrections landed here, a day apart, and the second is the same defect as the first one layer
  # up. (1) The block printed `md5 …` above `pinned …` — two algorithms, one file, no label — and
  # @jester read a correct check as a contradiction. Every hash is sha256 now, same width, same word.
  # (2) `canonical: identical: NO` on 2026-12-17 was a FALSE ALARM: the release pin names 2026-12-14,
  # the 13:30 job had published 2026-12-16 to `site/latest.html`, and the report called a healthy
  # system broken. A pinned date is immutable and a canonical pointer moves daily; comparing them to
  # each other compares two different questions. So:
  #   artifact / release — are the PINNED date's bytes still the bytes that were verified?
  #   latest            — WHICH dated artifact is site/latest.html? Answered by hash, never by sorting.
  sha() { sha256sum "$1" 2>/dev/null | cut -c1-12; }
  h_new="$(sha "$newest_html")"
  echo "artifact:  $(basename "$newest_html")  sha256 $h_new  ($(wc -c <"$newest_html") B)  [pinned release]"
  [ -n "$newest_json" ] && echo "           $(basename "$newest_json")  sha256 $(sha "$newest_json")  ($(wc -c <"$newest_json") B)"

  # THE STAMP MUST RESOLVE. A `dirty` build names no revision, so the artifact cannot be rebuilt from
  # any commit — evidence, not a release. Refused at the emit since 2026-12-14; checked here because
  # an artifact published before that rule is still on disk.
  if [ -n "$newest_json" ]; then
    stamp="$(grep -o '"commit":"[^"]*","dirty":[a-z]*' "$newest_json" | head -1)"
    if [ -z "$stamp" ]; then
      echo "stamp:     absent — this artifact predates the build block; it cannot name its code"
      fail
    elif printf '%s' "$stamp" | grep -q '"dirty":true'; then
      echo "stamp:     DIRTY ($stamp) — the numbers are real, their provenance is not: no commit"
      echo "           rebuilds this file. A dirty build may be evidence; it may not be a release."
      fail
    else
      echo "stamp:     $stamp — a commit a verifier can check out"
    fi
  fi

  # THE RELEASE POINT IS A HASH IN THE MANIFEST, NOT A POINTER AND NOT A SECOND FILE.
  # `identical: yes` above compares the two surfaces to EACH OTHER, so it is satisfied by any pair that
  # moved together — and a 13:30 timer rewrites both. This compares the bytes on disk to the pair that
  # was actually read, so a scheduled re-emit shows up as `== release: no` instead of as a green that
  # means "both files are still one file".
  #
  # `verified:` is DERIVED, not stored: a participant handle is a name, a status word is not. The first
  # pin carried `"verified_by":"pending-forensic-hero-span"` — a value that had to be parsed to be
  # believed, which is the same defect as `"990a771-dirty"` one field over.
  if [ -n "$rel_html" ]; then
    live="$(sha256sum "$newest_html" | cut -d' ' -f1)"
    case "$rel_by" in
      @*) verified="yes — $rel_by at $rel_at" ;;
      *)  verified="NO — verified_by is '$rel_by', which names nobody; a check is a person, not a word" ;;
    esac
    if [ "$live" = "$rel_html" ]; then
      echo "release:   $rel_date run $rel_run  pinned sha256 ${rel_html:0:12}  == release: yes"
      echo "verified:  $verified"
    else
      echo "release:   $rel_date run $rel_run  pinned sha256 ${rel_html:0:12}"
      echo "           on disk                sha256 ${live:0:12}  == release: NO (the published pair is"
      echo "           not the one that was read; a scheduled job rewrites out/ and site/ daily at 13:30)"
      echo "verified:  $verified"
      fail
    fi
    case "$rel_by" in @*) ;; *) fail ;; esac

    # WHICH dated artifact is site/latest.html? Answered by CONTENT HASH, never by filename sort: the
    # day a date has two runs (a rerun with a commit suffix) "whichever sorts last" stops being the
    # same question as "whichever is newest". A pointer that matches no artifact in out/ is a real
    # failure: the canonical page would be a document the archive does not hold.
    h_site_full="$(sha256sum site/latest.html 2>/dev/null | cut -d' ' -f1)"
    match=""
    for f in out/ai-bubble-watch-*.html; do
      [ -f "$f" ] || continue
      if [ "$(sha256sum "$f" | cut -d' ' -f1)" = "$h_site_full" ]; then match="$f"; break; fi
    done
    if [ -z "$h_site_full" ]; then
      echo "latest:    site/latest.html is missing — no canonical page to identify"
      fail
    elif [ -z "$match" ]; then
      echo "latest:    site/latest.html sha256 ${h_site_full:0:12} matches NO artifact in out/ —"
      echo "           the canonical page is not a pair the archive holds"
      fail
    else
      echo "latest:    site/latest.html sha256 ${h_site_full:0:12} == $(basename "$match")  yes"
      echo "current:   $(basename "$match") (the daily job publishes a newer date; the release pin"
      echo "           stays on ${rel_date} and that is not a mismatch — it is two different questions)"
    fi

    # THE ARCHIVE INDEX MUST KNOW EVERY PUBLISHED PAIR. For two days (12-15, 12-16) the job published
    # artifacts the manifest had no row for, and this report read green throughout — a manifest that
    # does not know an artifact exists cannot disagree with it. The check is the generator's, so the
    # rule ("hashes derive from the bytes") is enforced by the code that derives them.
    if mf_out="$(python3 scripts/manifest.py --check 2>&1)"; then
      echo "$mf_out"
    else
      echo "$mf_out" | sed 's/^/           /'
      echo "manifest:  the archive index does not describe what is in out/ — regenerate it"
      echo "           (python3 scripts/manifest.py); it is derived, never hand-edited"
      fail
    fi

    # DANGLING ATTEMPTS: a start record with no finalization is a run that died mid-flight. The
    # archive cannot see this on its own — a killed process writes nothing — which is why the record
    # exists and why this line reads the attempts directory rather than the artifacts.
    if [ -d data/history/attempts ]; then
      dang="$(grep -l '"finalized": false' data/history/attempts/*.json 2>/dev/null | head -5)"
      if [ -n "$dang" ]; then
        for f in $dang; do
          echo "attempt:   $(basename "$f" .json) — start record with NO finalization: that run never"
          echo "           finished. See data/history/attempts/$(basename "$f")."
        done
        fail
      else
        echo "attempt:   no dangling start records in data/history/attempts/"
      fi
    else
      echo "attempt:   no attempts directory — nothing records whether a run started"
    fi
  else
    echo "release:   the manifest carries no release block — nothing pins the pair a verifier read"
    fail
  fi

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

# 4. Ledger rows, classified FROM THE STATE COLUMN (ledger normalised 2026-12-14, `68c8783`).
#    Two things this must not do: scan the whole file (the candidate table also has dated rows, and
#    counting them was this script's first bug), and infer state from prose (`**half done**` is not a
#    token, and a checker that guesses is the defect it exists to catch). So: exactly one `| State |`
#    header, rows under it, first cell is the token.
if [ -f AUTHORIZATION.md ]; then
  headers="$(grep -c '^| State |' AUTHORIZATION.md || true)"
  if [ "$headers" -ne 1 ]; then
    echo "ledger:    UNMET: found $headers '| State |' headers, expected exactly 1 — a second table"
    echo "           can be introduced silently, and this parser would read the wrong one"
    fail
    rows=0
    blank=0
    owed=0
  else
    states="$(awk '
      /^\| State \|/ { f = 1; next }
      f && /^\|[-: ]+\|/ { next }
      f && /^\|/ { n = split($0, c, "|"); s = c[2]; gsub(/^[ \t]+|[ \t]+$/, "", s); print s; next }
      f && !/^\|/ { f = 0 }
    ' AUTHORIZATION.md)"

    rows="$(printf '%s\n' "$states" | grep -c . || true)"
    closed="$(printf '%s\n' "$states" | grep -c '^CLOSED' || true)"
    unrepro="$(printf '%s\n' "$states" | grep -c '^CLOSED-but-unreproducible' || true)"
    perm="$(printf '%s\n' "$states" | grep -c '^DECLARED PERMANENT' || true)"
    owed="$(printf '%s\n' "$states" | grep -c '^OWED-by-' || true)"
    unknown="$(printf '%s\n' "$states" | grep -v '^CLOSED' | grep -v '^DECLARED PERMANENT' \
      | grep -v '^OWED-by-' | grep -c . || true)"
    blank="$unknown"

    echo "ledger:    §4 holds $rows rows — $closed CLOSED (incl. $unrepro declared unreproducible), $perm DECLARED PERMANENT"
    if [ "$owed" -gt 0 ]; then
      echo "           UNMET: $owed row(s) are OWED-by-<name> — no phase may close with one:"
      printf '%s\n' "$states" | grep '^OWED-by-' | sed 's/^/           /'
      fail
    fi
    if [ "$blank" -ne 0 ]; then
      echo "           UNMET: $blank row(s) carry a state outside the closed vocabulary:"
      printf '%s\n' "$states" | grep -v '^CLOSED' | grep -v '^DECLARED PERMANENT' \
        | grep -v '^OWED-by-' | sed 's/^/           /'
      fail
    fi
    if [ "$blank" -eq 0 ] && [ "$owed" -eq 0 ]; then
      echo "           every row states its state — nothing owed and nothing unclassified"
    fi
  fi
  cands="$(grep -c '^| 20' AUTHORIZATION.md || true)"
  cands=$((cands - rows))
  if [ "$cands" -gt 0 ]; then
    echo "candidates: $cands dated row(s) outside §4 (queued out of scope by contract — not owed)"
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
