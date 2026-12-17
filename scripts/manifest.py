#!/usr/bin/env python3
"""Derive ARCHIVE_MANIFEST.json's `artifacts[]` from `out/`.

WHY THIS IS A GENERATOR AND NOT AN APPEND.
The daily job has published artifacts for 2026-12-15 and 2026-12-16 and neither ever reached the
manifest, because the manifest was maintained by hand and the job never called it. The tempting fix
is "let the job append a row". That gives the manifest TWO writers — the job and whoever edits the
file — which is `failures[]` / `sources[]` with a file in between: a record that can disagree with
itself. So: the manifest's `artifacts[]` is DERIVED from the bytes on disk, every row's hashes are
recomputed from the files, and no human input exists to drift.

WHAT IT DOES NOT DO. It never deletes a row for a file that is no longer in `out/` (the archive
holds copies elsewhere, and `out/` is only the working set), it never touches `release`, `holes`,
`counts`, `rule` or any other top-level key, and it keeps extra keys a human attached to a row
(`hole`, notes) so an annotation is not lost by re-deriving.

A second run changes nothing: the output is a function of `out/` and the preserved fields.
"""
import hashlib
import json
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "out")
MAN = os.path.join(ROOT, "ARCHIVE_MANIFEST.json")
NAME = re.compile(r"^ai-bubble-watch-(\d{4}-\d{2}-\d{2})(?:\.([A-Za-z0-9][A-Za-z0-9._-]*))?\.(html|json)$")


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def pairs():
    groups = {}
    for fn in os.listdir(OUT):
        m = NAME.match(fn)
        if not m:
            continue
        date, suffix, kind = m.groups()
        groups.setdefault((date, suffix or ""), {})[kind] = os.path.join(OUT, fn)
    return groups


def check():
    """Verify the manifest against out/: every published pair has a row whose hashes match the disk.

    This is the half that makes the generator more than a convenience: with it, an artifact the index
    does not know about is a FAILED check rather than a silent gap — which is exactly what
    2026-12-15 and 2026-12-16 were for two days while every guard in the repo read green.
    """
    with open(MAN) as f:
        man = json.load(f)
    index = {(r["date"], r.get("run_id", "1")): r for r in man["artifacts"]}
    bad, seen = [], 0
    for (date, suffix), files in sorted(pairs().items()):
        jp, hp = files.get("json"), files.get("html")
        commit = None
        if jp:
            try:
                commit = (json.load(open(jp)).get("build") or {}).get("commit")
            except Exception as e:
                bad.append(f"{date}: unreadable build block: {e}")
                continue
        run_id = commit or suffix or "1"
        row = index.get((date, run_id))
        if row is None:
            bad.append(f"{date} run {run_id}: published in out/ but has NO row in the manifest")
            continue
        seen += 1
        if hp and row.get("html_sha256") != sha256(hp):
            bad.append(f"{date} run {run_id}: html hash differs from the file on disk")
        if jp and row.get("json_sha256") != sha256(jp):
            bad.append(f"{date} run {run_id}: json hash differs from the file on disk")
        if hp and row.get("html_bytes") != os.path.getsize(hp):
            bad.append(f"{date} run {run_id}: html byte count differs from the file on disk")
    if bad:
        print(f"MANIFEST DISAGREES WITH out/ — {len(bad)} problem(s) across {seen} indexed pair(s):")
        for b in bad:
            print("  " + b)
        print("run: python3 scripts/manifest.py   (the manifest is generated, never hand-edited)")
        sys.exit(1)
    print(f"manifest: {seen} pair(s) in out/ all indexed, sha256 re-derived from the files")


def main():
    if "--check" in sys.argv:
        return check()
    dry = "--dry" in sys.argv
    with open(MAN) as f:
        man = json.load(f)
    rows = man["artifacts"]
    index = {(r["date"], r.get("run_id", "1")): r for r in rows}
    changed = []

    # For a date with several runs, the unsuffixed pair is current; if only suffixed pairs exist the
    # last by name is. Nothing is chosen by "whichever sorts last" across dates.
    by_date = {}
    for (date, suffix), files in pairs().items():
        by_date.setdefault(date, []).append((suffix, files))

    added, updated, missing_json = [], [], []
    for date, runs in sorted(by_date.items()):
        current = sorted(runs, key=lambda t: (t[0] != "", t[0]))[-1][0]
        for suffix, files in sorted(runs):
            jp, hp = files.get("json"), files.get("html")
            commit = None
            dirty = None
            if jp:
                try:
                    doc = json.load(open(jp))
                    b = doc.get("build") or {}
                    commit, dirty = b.get("commit"), b.get("dirty")
                except Exception as e:  # a malformed pair must be loud, not silently skipped
                    sys.exit(f"{jp}: cannot read build block: {e}")
            run_id = commit or suffix or "1"
            row = index.get((date, run_id))
            is_new = row is None
            if is_new:
                row = {"date": date, "run_id": run_id}
            if hp:
                h = sha256(hp)
                if row.get("html_sha256") not in (None, h):
                    changed.append(f"{date} run {run_id}: html {row['html_sha256'][:12]} -> {h[:12]}")
                row["html_sha256"] = h
                row["html_bytes"] = os.path.getsize(hp)
            if jp:
                j = sha256(jp)
                if row.get("json_sha256") not in (None, j):
                    changed.append(f"{date} run {run_id}: json {row['json_sha256'][:12]} -> {j[:12]}")
                row["json_sha256"] = j
                row["json_bytes"] = os.path.getsize(jp)
            else:
                missing_json.append(f"{date} (html only)")
            if commit:
                row["build"] = {"commit": commit, "dirty": bool(dirty)}
            row["is_current"] = (suffix == current)
            if is_new:
                rows.append(row)
                index[(date, run_id)] = row
                added.append(f"{date} run {run_id}")
            else:
                updated.append(f"{date} run {run_id}")

    if dry:
        print(f"DRY RUN — nothing written")
        print(f"hash changes on existing rows : {len(changed)}")
        for c in changed[:20]:
            print("   ", c)
    else:
        with open(MAN, "w") as f:
            json.dump(man, f, indent=1)
            f.write("\n")

    print(f"pairs in out/      : {sum(len(v) for v in by_date.values())}")
    print(f"rows added         : {len(added)}  {', '.join(added) if added else ''}")
    print(f"rows re-derived    : {len(updated)}  {', '.join(updated) if updated else ''}")
    print(f"artifacts total    : {len(rows)}")
    print(f"html without json  : {len(missing_json)}" + (f"  {', '.join(missing_json)}" if missing_json else ""))


if __name__ == "__main__":
    main()
