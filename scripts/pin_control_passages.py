#!/usr/bin/env python3
"""pin_control_passages.py — freeze the 14 control passages to a local file.

WHY THIS EXISTS. The reading queue validates every run against 14 edges whose
truth a human established by reading the primary filing. Until 2026-11-19 those
controls were read out of the live scan: if EDGAR did not return an edge that
night, the control was simply absent, and an absent control was reported as
"incomplete control" — a FAILED run caused by a flaky endpoint, not by the
model. On 2026-11-19 a single HTTP 500 (AAPL x NVIDIA) opened the host circuit
breaker, every later query was skipped, and the refutation control (ORCL x
OpenAI) never entered the corpus: the queue judged 9 edges instead of 67.

A control that depends on tonight's network is not a control. These passages are
facts about filings that were already read; they do not change. Pinning them
means the control can be evaluated every run, whatever the scan managed to
fetch — and the scan's own coverage is then reported separately, where it
belongs (as coverage, not as validation).

THIS SCRIPT IS A GENERATOR, not part of the nightly path. Re-run it only when a
control's underlying filing is amended or a control is added. It reads the
project's own caches, so it makes no network request unless --edgar is given.

    python3 scripts/pin_control_passages.py            # from cache only
    python3 scripts/pin_control_passages.py --edgar    # allow live lookups

Window note: cache keys embed the window dates, so the window below must be the
one the cached responses were written with (see the --end used when the scan was
run). A mismatch here is not an error — it is a silent cache MISS that produces
an empty passage, which this script refuses to write.
"""
from __future__ import annotations

import json
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import reading_queue as rq  # noqa: E402  (path set above)

# The window the cached scan responses were written with.
WINDOW_START = "2024-01-01"
WINDOW_END = "2026-11-15"
OUT = os.path.join(HERE, "control_passages.json")

# (filer, counterparty, label, provenance). Label is the human-established truth,
# copied from reading_queue.py's KNOWN_* sets — never inferred from a model.
CONTROLS = [
    ("MSFT", "OpenAI", "real", "ASC 850 revenue disclosure (tool-read: verified_passage)"),
    ("AMD", "OpenAI", "real", "warrant / 8-K (tool-read: verified_passage)"),
    ("SPCX", "Tesla", "real", "related-party purchase (tool-read: verified_passage)"),
    ("SPCX", "xAI", "real", "merger with absorbed debt (tool-read: verified_passage)"),
    ("ORCL", "OpenAI", "refuted", "REFUTATION: the name appears only in a model-integration list"),
    ("INTC", "NVIDIA", "real", "215M shares / $5.0B to NVIDIA, Sep 2025 (lab-adjudicated)"),
    ("SMCI", "Crusoe", "real", "credit-agreement schedule: holds 0.24% of Crusoe (lab-adjudicated)"),
    ("CRM", "Anthropic", "real", "XBRL axis member + privately-held equity securities note (lab-adjudicated)"),
    ("APLD", "CoreWeave", "real", "15-yr lease, ~$5.2B contracted revenue (lab-adjudicated)"),
    ("AMZN", "Anthropic", "real", "nonvoting preferred stock (lab-adjudicated)"),
    ("CRWV", "OpenAI", "real", "Mar 2025 MSA inside a credit-agreement definition (lab-adjudicated)"),
    ("NVDA", "OpenAI", "real", "\"finalizing an investment and partnership agreement\" (lab-adjudicated)"),
    ("CRWV", "NVIDIA", "real", "Jan 2026: NVIDIA invested $2B in Class A common (lab-adjudicated)"),
    ("APLD", "NVIDIA", "real", "NVIDIA was a PIPE purchaser in the Sep 2024 placement (lab-adjudicated)"),
]


def main() -> int:
    allow_edgar = "--edgar" in sys.argv
    ciks = rq.load_ciks()
    cache = os.path.join(rq.REPO, "data", "cache")
    doc_cache = os.path.join(rq.REPO, "data", "doc-cache")

    out = {
        "note": ("Pinned control passages for the Jev reading queue. Truth labels were "
                 "established by a human reading the primary filing; passages are the "
                 "exact excerpt Jev is shown. Regenerate only when a filing is amended "
                 "or a control is added."),
        "window": {"start": WINDOW_START, "end": WINDOW_END},
        "generated": time.strftime("%Y-%m-%d %H:%M %Z"),
        "controls": [],
    }

    failures = []
    for filer, cp, label, provenance in CONTROLS:
        cik = ciks.get(filer)
        if not cik:
            failures.append(f"{filer} x {cp}: no CIK for {filer}")
            continue
        filing, (_, _) = rq.locate_filing(cik, cp, WINDOW_START, WINDOW_END, cache, allow_edgar)
        if not filing:
            failures.append(f"{filer} x {cp}: filing not locatable")
            continue
        doc, _, _ = rq.fetch_document(filing["url"], cache, doc_cache, allow_edgar)
        if not doc:
            failures.append(f"{filer} x {cp}: document not retrievable")
            continue
        passage = rq.passage_around(rq.strip_html(doc), cp)
        if not passage or len(passage.strip()) < 200:
            # An empty or tiny passage is the silent cache-miss symptom. Never pin it.
            failures.append(f"{filer} x {cp}: passage empty/too short ({len(passage)} chars)")
            continue
        out["controls"].append({
            "filer": filer,
            "counterparty": cp,
            "label": label,
            "provenance": provenance,
            "form": filing.get("form"),
            "filing_date": filing.get("date"),
            "url": filing.get("url"),
            "passage_chars": len(passage),
            "passage": passage,
        })
        print(f"  pinned {filer} x {cp:<11} {label:<7} {len(passage):>5} chars  [{filing.get('form')}]")

    if failures:
        print("\nFAILED to pin:")
        for f in failures:
            print("  -", f)
        print("\nnothing written: a partial control set is worse than none, because it looks complete.")
        return 1

    with open(OUT, "w", encoding="utf-8") as fh:
        json.dump(out, fh, indent=1)
    n_real = sum(1 for c in out["controls"] if c["label"] == "real")
    n_ref = sum(1 for c in out["controls"] if c["label"] == "refuted")
    print(f"\nwrote {OUT}: {len(out['controls'])} controls ({n_real} real, {n_ref} refuted)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
