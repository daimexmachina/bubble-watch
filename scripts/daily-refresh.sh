#!/usr/bin/env bash
# Daily refresh: fetch live sources, record the run, regenerate the site.
#
# Run from systemd (bubble-watch-refresh.timer) rather than as an agent cron
# turn: the job is deterministic, so it costs zero model tokens and cannot
# hallucinate. The tool itself refuses to impute a missing source, so a FRED
# outage degrades to a reported gap rather than a wrong number.
#
# Exit codes are the tool's own (2 config, 3 all sources failed, 4 coverage below
# floor, 5 asked to record and did not) plus 5 from this script when the binary
# cannot be made to account for the source tree. They are propagated so systemd
# records a failed unit instead of a silent success.
set -euo pipefail

REPO="${BUBBLE_WATCH_REPO:-$(git -C "$(dirname "${BASH_SOURCE[0]:-$0}")/.." rev-parse --show-toplevel 2>/dev/null)}"
if [ -z "$REPO" ] || [ ! -d "$REPO/.git" ]; then
  echo "daily-refresh: cannot resolve the repo root from this script's location" >&2
  exit 2
fi
# ^ the tree this script acts on. Overridable ONLY so the build guard BELOW can be
# exercised end-to-end against a COPY of the repo (with its target/ directory) — running
# this script against the live tree appends a row to data/history/runs.jsonl, which is
# why the guard had no end-to-end test while it was hard-coded. The default is the real
# tree, and a `BUBBLE_WATCH_REPO` value that is not a bubble-watch checkout fails the
# `cd` below or the `artifact-check` after it, not silently.
cd "$REPO"

# Live run: this is the point of the daily refresh. --offline is deliberately
# NOT used here.
BIN="$REPO/target/release/bubble-watch"

# REBUILD WHEN THE BINARY CANNOT ACCOUNT FOR THE SOURCE TREE, not only when it is
# missing — the old `[ ! -x "$BIN" ]` test is why this hazard existed.
#
# `scripts/falsify.sh` mutates a source file, runs `cargo test --release` (which builds
# the BINARY target from the mutated source too), then restores and hash-verifies the
# SOURCE. Restoring the source leaves the mutation PRESENT IN THE THING THAT RUNS and
# ABSENT FROM THE THING THAT IS REVIEWED: the tree is clean, `--verify` passes, and the
# binary at this path is a mutant. Measured 2026-10-17: a binary left behind by a
# falsification printed "plus 5 things it cannot measure at all", offline from the same
# cache, where the committed source prints 2. The old check here rebuilt only when the
# binary was MISSING, so the next 13:32 run would have executed that binary and
# `site` would have RECORDED it.
#
# `artifact-check` compares the fingerprint of the source tree baked into the binary at
# build time with the tree on disk now, and exits non-zero when they differ — which is
# also what a source edit that was never built looks like. A missing binary is built, a
# binary that cannot account for the tree is rebuilt, and NOTHING is run until the check
# passes: a row written to `data/history/runs.jsonl` by a binary built from other source
# is a falsified measurement in the archive, and afterwards it is indistinguishable from
# a real one.
#
# The two plain builds below fail into `5` as well, and NOT into cargo's own code. The header
# above promises this script exits `5` when the binary "cannot be made to account for the source
# tree", and with `set -euo pipefail` at the top a bare `cargo build` that fails terminates the
# script with CARGO'S exit code instead — 101 for a compile error, 127 when cargo is not even on
# PATH. MEASURED 2026-10-17 (t_7b4362e7): a stand-in cargo exiting 101 drove the FIRST branch and
# then the SECOND to SCRIPT_EXIT=101, so a scheduler or an operator matching on the documented 5
# saw 101. The third guard below (the forced rebuild added by 9a5f4db) already exits 5 by hand;
# these two now agree with it, so the header sentence is true of every branch.
if [ ! -x "$BIN" ]; then
  echo "no binary at $BIN — building"
  cargo build --release || {
    echo "REFUSING TO RUN: $BIN could not be built, so it cannot be trusted." >&2
    exit 5
  }
elif ! "$BIN" artifact-check >/dev/null 2>&1; then
  echo "binary does not account for the source tree — rebuilding"
  cargo build --release || {
    echo "REFUSING TO RUN: $BIN could not be rebuilt, so it cannot be trusted." >&2
    exit 5
  }
fi

# ... AND REBUILD AGAIN, HARDER, IF THAT DID NOT REPAIR IT.
#
# `cargo build` decides whether to recompile by MTIME, and the restore classes this guard
# exists for PRESERVE mtimes: `cp -p`, `rsync -a`, `tar -x`, `git archive`+extract, or a
# restored backup bring the source back with its ORIGINAL timestamp, which is OLDER than
# the mutant artifact already in target/. Cargo then reports "Finished in 0.08s" and the
# mutant survives the plain rebuild. MEASURED on this tree 2026-10-17: after a `cp -p`
# restore a plain `cargo build --release` finished in 0.07s, left
# target/release/bubble-watch byte-identical (still built from the mutated source,
# artifact-check MISMATCH, exit 5), and the same content with only a `touch` recompiled
# for 25.9s and read VERIFIED. So "the tree is clean, `--verify` passes and `cargo build`
# finished" is consistent with a mutant binary — and without the fallback below this
# script would have run the no-op build and then REFUSED, exit 5, at every 13:32 run from
# then on, while the archive developed the hole `doctor` exists to report.
#
# `--release` IS NOT OPTIONAL HERE. MEASURED: `cargo clean -p bubble-watch` (no --release)
# cleans the DEV profile and leaves the release artifact exactly where it was — it removed
# 4026 files / 2.0 GiB and the mutant binary did not move, so the rebuild that followed
# was still a no-op. With `--release` the crate's release artifacts go (30 files /
# 36.9 MiB in the measured leak) INCLUDING its build-script output, so build.rs re-runs
# and re-bakes the source fingerprint; the forced rebuild then reads VERIFIED.
if ! "$BIN" artifact-check >/dev/null 2>&1; then
  echo "the rebuild did not repair the artifact — removing this crate's release artifacts and rebuilding" >&2
  # A FAILED `cargo clean` MUST NOT SKIP THE REBUILD. `if ! clean || ! build; then`
  # is `(!clean) || (!build)`: a clean that fails short-circuits the OR, so the
  # fallback build below is never attempted and the script exits 5 saying "could not
  # be rebuilt" — which is not what happened. MEASURED (t_64baf423) with a stand-in
  # cargo failing only on `clean`: two cargo calls, `build` then the failing `clean`,
  # and no rebuild attempt — and when a rebuild WOULD have repaired the artifact the
  # old form still exited 5, so the defect is a FALSE REFUSAL of a repairable daily
  # run, not only a skipped repair and a misleading message.
  # So the clean WARNS instead of failing here, and the rebuild's own exit status
  # decides the refusal. If the clean failed and the rebuild was itself a no-op, the
  # artifact-check below still catches it and exits 5 — the safety property is the
  # check's, not the clean's, so the documented exit-code contract is unchanged.
  if ! cargo clean -p bubble-watch --release; then
    echo "WARNING: could not remove this crate's release artifacts; rebuilding anyway." >&2
  fi
  if ! cargo build --release; then
    echo "REFUSING TO RUN: this crate could not be rebuilt, so $BIN cannot be trusted." >&2
    exit 5
  fi
fi

if ! "$BIN" artifact-check; then
  echo "REFUSING TO RUN: $BIN is not this tree's build, so a run from it would record a" >&2
  echo "measurement this source never produced. Nothing was recorded." >&2
  exit 5
fi

# ONE pipeline run with THREE consumers: it records the measurement, rebuilds the
# dashboard, and writes the dated per-run report.
#
# THIS USED TO BE THREE SEPARATE INVOCATIONS -- `site` to record and rebuild the site,
# `score --json` purely to read a date out of the run, and `report` to write the dated
# files -- and EACH one re-fetched every source from scratch, because most sources have
# no TTL and an online fetch always hits the network. Measured 2026-10-17: the three
# fetches pushed the job past its 900 s TimeoutStartSec and systemd killed it mid-`report`
# ("start operation timed out"), so that day's per-run report was NEVER WRITTEN. The
# dashboard and the archive row still landed, which is what made it quiet.
#
# The DATE COMES FROM THE RUN, NOT THE SHELL. `date +%F` takes the LOCAL date while the
# archive records runs in UTC, so after 17:00 Pacific the two disagree and a report gets
# filed under yesterday's name beside an archive entry dated tomorrow. That is now
# STRUCTURAL -- the binary derives the filename from its own generated_at -- rather than
# a rule this script has to remember, which is why the RUN_DATE block is gone rather than
# rewritten.
"$BIN" site --out "$REPO/site" --history-dir "$REPO/data/history" --report-out "$REPO/out"
rc=$?

# ------------------------------------------------------------- manifest ----
#
# THE MANIFEST IS GENERATED FROM WHAT WAS JUST PUBLISHED, NOT APPENDED BY HAND.
# For two days (2026-12-15, 2026-12-16) this job published artifacts that never reached
# ARCHIVE_MANIFEST.json, because the manifest was maintained by hand and nothing here called it —
# and every guard in the repo read green, since a manifest that doesn't know about an artifact
# doesn't disagree with anything. One writer: `scripts/manifest.py` derives each row's hashes from
# the bytes on disk. Running it is idempotent; `--check` fails when out/ and the manifest disagree.
#
# IT RUNS WHETHER OR NOT THE RUN EXITED 0. The first version was gated on `rc == 0`, and from
# 2026-12-18 to 2026-12-29 the job exited 6 on a credential refusal (eia-860m) AFTER publishing the
# pair — so eleven days of artifacts were written and never indexed, and this step quietly never
# ran. The pair is on disk or it isn't; that is the only condition the manifest cares about.
python3 "$REPO/scripts/manifest.py" || {
  echo "ERROR: the manifest could not be regenerated after this run." >&2
  rc=1
}
python3 "$REPO/scripts/manifest.py" --check || rc=1

# AND THE CHECK RUNS ON THE TIMER TOO. status.sh has been right every day for twelve days and
# nobody read it, because it is a thing a human pastes into a chat. Its exit goes to the journal
# with the run, where a stale archive, an unindexed artifact or a dangling attempt shows up as a
# dated line instead of a thing noticed by eye weeks later. It does NOT set the unit's exit code:
# the ledger can carry an OWED row for an afternoon without the publisher having done anything
# wrong, and a unit that fails for that teaches people to ignore failed units.
bash "$REPO/scripts/status.sh" 2>&1 | sed 's/^/[status] /'

# ---------------------------------------------------------------- gap check ----
#
# A daily series with a hole in it fails SILENTLY: nothing errors, and `trend` spans
# the gap as though the missing days never existed. On 2026-09-24 this host was off
# across the 13:30 timer slot and `Persistent=true` did not fire a catch-up, so that
# day vanished with no trace anywhere. This runs the check every day so a missed run
# announces itself instead of being found by hand weeks later.
#
# It is a WARNING, not a failure: the run above may have succeeded perfectly, and a
# non-zero exit here would mark a healthy unit as failed and hide the real signal.
# Checked over 7 days, which is long enough to catch a one-day gap promptly.
if ! "$BIN" doctor --history-dir "$REPO/data/history" --days 7; then
  echo "WARNING: the archive has a gap. The run above may still have succeeded; see the list." >&2
fi

exit $rc
