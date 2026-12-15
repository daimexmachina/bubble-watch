#!/usr/bin/env python3
"""One-shot migration: give ARCHIVE_MANIFEST.json per-date run identity and a release block.

Before this, the manifest was one entry per date with no notion of a rerun, and the pin lived in
RELEASE.json — two homes for one fact, and a manifest that goes lossy the moment a date has a second
candidate. Additive only: every hash and byte count already recorded is preserved verbatim.
"""
import json
import sys

PATH = "ARCHIVE_MANIFEST.json"
with open(PATH) as f:
    m = json.load(f)

# ALREADY APPLIED — REFUSE TO RUN AGAIN. This script derives `run_id` from position and hard-codes the
# 2026-12-14 release, so a second run would renumber every date and reset the pin. A migration that can
# silently undo its own result is worse than no migration.
if "release" in m:
    sys.exit(f"{PATH} already has a release block; this migration has been applied — refusing to run")

arts = m["artifacts"]
# Per-date sequence. Dates with one entry get run_id "1"; the entry that is the date's current pair
# gets is_current true. Nothing else about an existing row changes.
seen = {}
for a in arts:
    d = a["date"]
    seen[d] = seen.get(d, 0) + 1
    a["run_id"] = str(seen[d])
    a["is_current"] = True  # every recorded date has exactly one pair today

# The 2026-12-14 pair is the clean emit from 6c36f68; name the run by the commit that produced it,
# because "1" would not distinguish it from a hypothetical rerun of the same date.
for a in arts:
    if a["date"] == "2026-12-14":
        a["run_id"] = a.pop("build_commit", "1")
        a["build"] = {"commit": a["run_id"], "dirty": False}

m["release"] = {
    "date": "2026-12-14",
    "run_id": "6c36f68",
    "html_sha256": "712255ae11e7780a330914e9ef5d006b99c795b8cb4bd1609eae32172bc644d6",
    "html_bytes": 159531,
    "json_sha256": "edcc025c60d1a917f87e36ca5409b1cdb8c38e8890ea8fb3dc4c8f43f008fba8",
    "json_bytes": 251155,
    # A NAME, not a status word. "pending-…" was the same defect as "-dirty": a value that encodes
    # state and must be parsed to be understood. The check happened; the field names who ran it.
    "verified_by": "@forensic_analyst",
    "verified_at": "2026-12-14T23:18:00Z",
    "verified_check": "hero-span identity against the pinned file: hero bytes differ by exactly one element, <span class='answer-ref'>, which is C's fix #1; div balance 7/7 both sides; caveat applicability confirmed by computed style (@jester).",
    "read_target_sha256": "1af525c1d53e80d22f5711e164fd663f9fd398f6b312357eff94cd4c23ab4e4a",
    "read_target_note": "data/history/reports/2026-12-14.html, the archive copy of the pair @jester read — the only reason that read still has a subject after out/ was overwritten.",
}

with open(PATH, "w") as f:
    json.dump(m, f, indent=1)
    f.write("\n")

print("entries:", len(arts), "dates:", len(seen), "release:", m["release"]["date"], m["release"]["run_id"])
