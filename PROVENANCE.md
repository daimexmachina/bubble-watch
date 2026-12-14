# PROVENANCE — published outputs whose meaning changed

Every field this project publishes is a claim about *now*. Some of them have meant different things
at different times, and a reader with no marker at the seam will average across it without knowing.

This file registers each such change: what moved, when, over what blast radius, and what a reader
must not compare across it. It is not a changelog — commit messages cover those. It exists because a
column that changes definition silently is worse than a column that disappears loudly.

**Rule (forward):** changing what a published field *means* is `AUTHORIZATION.md` row 7 — owner,
computed effect, and a `definition_epoch` or `schema_version` bump in the artifact. Adding a field is
free. Renaming or redefining one is not, and it gets a row here before it ships.

---

## 1. `confidence` — two definitions in one word (2026-11-11)

**Commit:** `f27c670` — "fix(report): the five honesty defects left after the review".

**Before:** `confidence` was a band on coverage alone (`low_below 0.60`, `high_above 0.85`).
**After:** `confidence_with_freshness` downgrades `high → medium` when `live_share < 0.60`, so the
same word now depends on two inputs — and only one of them is published.

**Observed, not inferred:** predicting all 85 archived runs from `(coverage, live_share)` using the
post-commit code leaves **9 mismatches, all dated on or before 2026-11-11**, all in one direction
(recorded `high`, predicted `medium`), and **zero mismatches across the 55 runs after it**. The word
changed meaning on a date, not gradually. Prediction run: forensic_analyst.

**Blast radius, measured — and smaller than first stated.** `site/series.csv` is
`date,composite,coverage,phase`: it carries **no confidence column** (verified: zero occurrences of
the string), and no `site/*.json` carries one either. So the two definitions coexist only in
`out/*.json` and the rendered HTML. **Nothing downstream currently joins on `confidence`**, which is
why this needs a marker rather than a data repair: there is no existing consumer to migrate.

**What a reader must not do:** compare `confidence` across 2026-11-11 as though it were one field.

**Fix, split in two:**

- going forward, `confidence_inputs { coverage, live_share, fresh_enough, downgrade_fired }` on every
  run — so a single artifact is auditable without the archive;
- a `definition_epoch` stamped on the field — so two artifacts can be told apart. The first is
  forensic's, the second is what makes the *series* honest; publishing confidence into `series.csv`
  without starting at an epoch would bake the seam into a machine-readable file.

## 2. Instrument identity — service run vs hand-launched run (2026-12-13)

Not a field that changed; two instruments that share a name.

`COURTLISTENER_TOKEN` reaches the process only via `EnvironmentFile=%h/.config/bubble-watch/env`,
which a service unit loads and an agent-launched `cargo run` does not. Without it, `distress_events`
(w 6) and `opposition_pressure` (w 8) return HTTP 401 — **14 of 225 weight, 6.22%, dark by
construction**.

Measured: two hand-launched probes printed a `6.22%` gap and read coverage 94% / 87%; production on
the same day read coverage **1.0**; with the env file loaded, an independent run matched production
to **1.2e-08** (float summation order — name it so nobody chases it).

**Consequence:** any gap figure from a hand-launched run is a fact about the launcher, not about the
world. `CONTRIBUTING.md` now requires the env file and a coverage assert against production before a
gap figure may be published. A 401 that reads as "the channel is down" was reported as an outage for
two rounds on exactly this confusion.

## 3. `as_of` is a date, not a payload identity (2026-12-13)

Two artifacts of the same archive, three minutes apart, same channel, same `as_of`:

```
breadth   as_of 2026-12-11                              (both)
          retrieved_at 2026-12-13T19:05:05Z  value 5.198590992126895   stress 9.869954351703914
          retrieved_at 2026-12-13T19:06:24Z  value 5.198590917693924   stress 9.869954525380845
```

Δ`value` ≈ 7.4e-8 — roughly 10⁸ ulps on a two-term expression, which rules out summation order and
points at the source series itself differing between fetches. The consequence is larger than the
number: **`as_of` cannot be used as a reproducibility key**, and "two runs of the same archive" is
not a well-formed identity until a payload hash exists. It also means no byte-comparison across runs
is safe without quantisation, which is why the 2dp rule is load-bearing rather than cosmetic.

**And the artifact cannot identify itself.** No report carries a commit, a binary hash, or a cache
identity — a grep for `build|commit|tree|fingerprint` keys returns only indicator names. So when two
artifacts disagree on a single channel, neither file can establish that the same code produced them,
and a determinism control run on today's binary cannot be extended backwards to yesterday's. A run
can currently be *described*; it cannot be *identified*.

**What a cache state is worth, measured.** Same day, same archive, two artifacts whose difference is
which cache entries existed when they ran:

```
bb9920fe   43.916346   0.9378      (CourtListener entries absent)
1c9b9150   42.910751   0.9867      (entries present)
```

A **~1.0-point swing** — about 12% of the band margin, and roughly six orders of magnitude larger
than the 1.7e-7 quantisation defect that started the investigation. Quantising to 2dp makes a
*rendered* comparison sane; only a pinned cache plus a build stamp make a *reported* comparison
meaningful. The fix is additive: `build { commit, binary_sha256, cache_dir, cache_digest }`, where
`cache_digest` is derived from the **content** of the responses actually read (hash each payload, sort
the hashes, combine), never from `(path, mtime, size)` — a stat-based digest cannot see a changed
value at constant size, and would certify as identical the very pair it exists to distinguish.

**Related, and accurate but undefined:** `frozen` means `as_of` unchanged, not value pinned.
Measured across two runs three minutes apart, all ten channels on the frozen list were byte-identical
and the only drifting channel (`breadth`) was not on it. A third reader's control run reproduced the
same ten ids. The label is not lying — the artifact simply never says what it means, so a reader will
infer the stronger claim.

## 4. Tracked elsewhere, deliberately not duplicated

- **`methodology_version` / phase bands.** The `drift` block already machine-records every epoch with
  its first and last composite, and states that model change — not market change — accounts for most
  of the archive's movement. Adding a prose copy here would give it two places to go stale.
- **`schema_version`.** Does not exist yet. It is the mechanism this file's forward rule depends on,
  and its absence is why §1 is prose instead of a field.
