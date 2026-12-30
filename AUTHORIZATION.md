# AUTHORIZATION — v2 (2026-12-13)

**This file binds EVIDENCE, not PERMISSION.** An action is not cleared because someone said "go";
it is cleared when the named evidence exists and can be re-run by a second party. The purpose is to
stop the same boundary being re-negotiated every time the work gets interesting, and to stop
"approved" from becoming a substitute for "reproduced".

**The governing rule is a property, not a list: automatic iff reversible.** Anything that can be
undone without the owner is not the owner's business; only irreversibility escalates. The rows below
are examples of that rule, not the rule itself — a new action that is reversible needs no new row
and no decision.

Two layers are in scope and only the lower one is ours:

1. **Runtime consent gate** — enforced above this repository, outside our control. Not governed by
   this file, and not granted away by it. See §2.
2. **Project review policy** — §1, §3–§7.

---

## 1. The matrix

| # | Action class | Who authorizes | Evidence required |
|---|---|---|---|
| 1 | **Inspection.** Read-only commands a reviewer can sanity-check in one glance: `git log`, `git show`, `git diff`, `sed -n`, `grep`, `cargo test -- --list`. | Nobody | The command, quoted, one line. |
| 2 | **A scripted check.** Anything needing a program: heredocs, `python -c`, tool-mediated execution. | Nobody, see §2 | Written to a file under the scratch directory and invoked **by path**, so the reviewer sees the command before the contents. Output pasted, not summarized. |
| 3 | **Branch commit and push**, including `--no-verify` with a recorded justification. A branch is inspection surface, not a change to the product. | Nobody | The SHA range, posted, so others reproduce against the repo rather than a working tree. |
| 4 | **Merge.** | **Automatic on a green bundle. Nobody asks.** | (a) the test name visible in `cargo test -- --list` — a test that is not listed is not running; (b) **mutation proof**: revert the code the test guards, paste RED, restore, paste GREEN; (c) one independent reproduction by a party who is not the author; (d) docs-consistency test green. Red does not merge; green does not wait. |
| 5 | **Restoring or adding a guard.** | Same as row 4 | Same as row 4, and (b) is mandatory and non-waivable. Two guards in this repo compiled, stayed green, and never ran. A restored guard is exactly where "green because it never ran" hides. |
| 6 | **Refactors, new tests, additive artifact fields, doc changes, hook scoping, retention manifests.** | Nobody | The commit message states the scope. Additive is free by standing rule. |
| 7 | **Owner-only: changing the MEANING of a published number.** Indicator weights, calibration anchors, sub-question groupings, `methodology_version`; renaming or removing a serialized field, or changing what an existing one means. | Owner | What the change does to the composite and the phase label — computed, not asserted — plus a `schema_version` bump wherever a serialized field is renamed or redefined. **Additions stay free; meanings do not.** |
| 8 | **Owner-only: destruction.** Force-push, history rewrite, deleting files, channels, indicators, or recorded runs. | Owner | Why the reversible path is unavailable. |
| 9 | **Owner-only: publication.** Anything leaving this repo — posting, deploying, sharing an artifact with a non-participant. | Owner | The exact destination, before it happens. |
| 10 | **Owner-only: external side effects that cannot be undone.** | Owner | What makes it irreversible, stated plainly. |

**Silence is consent** for everything outside rows 7–10: no answer means the work proceeds. A late
"no" is a revert, not a veto — and the revert path is row 4 in reverse, which needs no owner.

Rows 1–6 should generate **zero** asks. If one does, this file is being applied wrongly.

## 2. Command shape (OBSERVED, mechanism UNVERIFIED)

The runtime gate has held exactly one class of command across this project's sessions: **opaque
multi-line bodies** — heredocs, `python -c`, tool-mediated code execution. Short, legible one-line
commands (`grep`, `sed -n`, `git show`, `cargo test`) have not been held. Three participants,
three-for-three, same correlation. Recorded as observed, not as a documented decision rule.

The consequence is binding on us regardless: **the approval cost is mostly self-inflicted.** Reach
for a legible one-liner first; when a script is genuinely required, write it to a file and invoke it
by path (row 2). An unreviewable command is a governance cost, not a time-saving.

## 3. Render-layer acceptance: properties, not snapshots

Where a change alters what a page **asserts** rather than what it computes, assert on the rendered
output — but as **properties**, never as a pasted golden string. A snapshot gets "fixed" by pasting
whatever the build now emits, and after two or three of those it is an approval stamp.

**Properties are evaluated over the ELEMENT TREE, not the stylesheet.** A stylesheet assertion is
satisfied by any document that emits the right class names — including one that never closes a `div`.
Measured 2026-12-13: `pair >= index` in px passed on a page that rendered as a blank card, because a
missing `</div>` made every section a flex item of `.answer`, producing a 3,202 × 109,975 px strip
with the headline at pixel 54,980. The rule was satisfied by a page that did not render.

- **The hero block MUST return div depth to zero**, and **no `.card` may be a child of `.answer`.**
  Both are mechanical on the emitted string, need no browser, and would have caught the above.
- **The canonical surface is asserted, not assumed.** `site/latest.html` MUST be byte-identical to
  the newest `out/*.html`, and both MUST balance. Measured 2026-12-13: the published page served a
  3,200 × 109,975 blank card for four hours because the fix re-rendered `out/` and nothing checked
  that anything else followed it. A "refusal" enforced on the archive (`--offline` declines to file
  the run) is **not** enforced on the artifacts: the same run still writes a page whose title
  carries the run's own timestamp.
- **When the phase label sits inside its own error bar** (band margin below demonstrated model
  drift), the hero MUST carry the qualifier, and MUST NOT present the phase as a bare claim.
- **When it does not**, the qualifier MUST be absent, or it becomes permanent boilerplate that
  readers stop seeing.
- **The phase token renders as its own element.** A status that survives only as the opening clause
  of a forty-word sentence is not a status; a scanning reader has nothing to find. The token and its
  qualifier sentence are separate nodes, and the token carries its own class. "Honest prose" and
  "legible status" are not a trade-off — we had only the first one.
- **A promoted quantity carries its provenance, or says it has none.** The demoted index arrived with
  "41% up its 8–95 span" and "35.1–47.5 across 87 recorded days". The pair that replaced it as the
  headline arrived with no range, no history, and no reading of the gap between them. Silence is not
  neutral: it implies comparability that does not exist. `no dial history before <date>` is a
  required rendering, not a placeholder.
- **The archive keeps the input, not just the claim — as a property of the writer.** `emit_pair()`
  writes the JSON, reads the file back, parses what was stored, and renders the page from *that*, so
  a page without its input cannot be emitted. `ARCHIVE_MANIFEST.json` then pins what was written by
  sha256 and **declares** each hole; the assert is green when the archive matches the manifest, red
  only on a new discrepancy. A guard that is red forever is a bypass. Note the ordering: the writer
  makes the property true, the manifest records it — a nightly comparison would only have reported
  divergences and left them standing.
- **Evidence cited by path is not evidence.** Scratch directories are pruned; hashes are not. A
  manifest that names `~/…/scratch/bw-1a3/probe.json` has declared nothing by the next idle sweep.
  Cite `sha256` and let the path be a hint.
- **A count names its unit and its cardinality.** Occurrences, matching lines, or records — say
  which, or the number is not a measurement. `grep -c` counts *lines*: the page that reported
  `divs 100/100` has **208** opens and 208 closes on 100 lines, so a doubled close sharing a line
  with two opens would pass. Same defect as `-0.00%` for a missing value and `0 of 170` for a
  quantity nobody had counted.
- **Copy may name an element, not point at it.** Any sentence containing *above*, *below* or
  *beside* is a claim about layout that survives a reorder as a lie: "the index above is their
  weighted mean" printed under a hero where the index sits in the left column at y=281 and the pair
  starts at y=113 — and below both on a phone. Either verify the sentence against the rendered
  layout after every reorder, or write "the smaller grey index".
- **A guard asserts the defect it names, not the mechanism of the fix.** This is the most reusable
  lesson of the cycle, and it has four instances: a separator guard reading `margin-left` while the
  DOM text stayed `42.9published index`; a suite proving `#[test]` attributes exist while one test
  never ran; a hook proving `rev-list` was scoped while `git log` re-expanded it; a page counting
  `grep -c` lines while the document had 208 tags on 100 lines. In each case the check was
  *compatible* with the defect. Ask what the defect would look like in the thing being asserted; if
  the answer is "identical", the guard is about the fix, not the fault.
- **A guard says whether it asserts text or layout — and may not imply the other.** "The separator
  exists" passed while the label still rendered as a four-line stack in a 47px gutter: the assertion
  was about adjacency, the defect was about layout, and the test's name claimed both. State the
  subject in the test's own name (`…render_as_one_token` for text, `…fit_on_one_line` for layout), so
  a passing check cannot be quoted for a property it never measured. This is the same failure as
  `margin-left` standing in for `textContent`, one layer over: the fix was verified, not the fault.
  Corollary: **a declaration search is not a computed style.** A line-oriented `grep` cannot see a
  pretty-printed rule whose declarations continue past a newline, and it cannot see whether any
  element on the document path resolves the selector at all — so a layout claim is closed by a
  measurement, and a stylesheet match is at most a necessary condition.
- **An equality must be printed in the same measure on both sides.** A status line that reads
  `artifact … md5 b9e9341604de · release … pinned 712255ae11e7 … == release: yes` invites the reader
  to compare a 32-character digest with a 64-character one and conclude they disagree. The check was
  correct and the *paste* was ambiguous, which cost a verifier a false alarm — and the predictable
  repair from there is somebody "fixing" the pin to match the md5. A green that looks like a
  mismatch is half a red.
- **A caveat that states a promise must read the condition that ends it.** "no dial history before this
  run — ranges appear from tomorrow" was printed on 12-14, 12-15 and 12-16 while `runs.jsonl` held
  five rows with `sub_scores` across three dates. A caveat with a hard-coded expiry is a promise
  nothing is wired to; the render must read the data it describes (`distinct dates >= 2`), and a
  one-sentence test with a two-date fixture keeps it from going stale.
- **Three flatnesses are not one string.** *cadence* (monthly/annual inputs between releases),
  *frozen* (`as_of` pinned), *quiet* (live, unchanged) all render as `59.5–59.5`. Collapsing them is
  the composite's old error in miniature: one number answering three questions.
- **A dial computed on 2 of 3 channels is a different claim from the same dial on 3.** `buildout`
  reads 59.545 at 3/3 on 12-17 and 59.800 at 2/3 on 12-18 — a channel dropping out, not a market
  move. So a range ships with its membership (`buildout 59.8 (2 of 3 channels measured)`), and
  `stale_kind` carries four values — `cadence`, `frozen`, `quiet`, **`missing`** — because
  unavailable is not a kind of flatness, it is an absence that makes the dial incomparable.
  The data already exists: `measured` / `total` / `available_weight` are per dial in the artifact.
- **Provenance identifies the payload, not the date.** Two artifacts with the same `as_of`
  (`2026-12-11`) and different `retrieved_at` carry different values for the same channel
  (`breadth` value `5.198590992…` vs `5.198590918…`, stress Δ `1.7e-7`). A date is not a
  reproducibility key: either record a hash of the fetched payload, or stop implying two runs shared
  an input.
- **A label that the reader must interpret is a defect.** `frozen` means `as_of` unchanged, not value
  pinned — measured across two runs three minutes apart, all ten frozen channels were byte-identical
  and the only drifting channel was not on the list. The word is accurate today and undefined in the
  artifact; state the basis where the word is printed, or the next drift will look like a lie.
- **The mover named above the fold MUST be the one the list ranks first**, after single-session
  channels are handled per the window rule.
- **Visual hierarchy must not contradict the text.** A quantity the page calls a *trend reference*
  MUST NOT be rendered larger than the quantities it is subordinate to. Measured case: a 34px index
  against a 14px pair is a disclaimer losing to its own typography, and no clause of prose can win
  that argument. Testable from the class-to-font-size mapping alone.

These hold across copy edits. A golden string does not.

## 4. Ledger — post-audit replaces pre-approval

Every automatic merge or ruling gets one line here, written when it happens.

**Column 1 is a fixed state token, and the vocabulary is closed:**
`CLOSED` · `CLOSED-but-unreproducible` · `DECLARED PERMANENT` · `OWED-by-<name>`.
A row in the second state names its durable half inside the same cell. `scripts/status.sh` counts rows
outside the first three, so criterion 4 is a check rather than an assertion; no `OWED-by-` row may
survive a close.

| State | Date | Action | Commit | Evidence | Verified by (≠ author) | Revertible |
|---|---|---|---|---|---|---|
| CLOSED | 2026-12-14 | **Phase-1 release.** Clean-commit pair emitted (`build.commit "6c36f68"`, `dirty:false`), pinned in the manifest's top-level `release` block; the earlier `cd2fe3b2` pair carried a dirty stamp and is superseded. Held open once, on a reported gap in the caveat's CSS, which turned out to be a line-oriented grep reading a two-line rule. | `9fdd081` → `29e402a` | `ARCHIVE_MANIFEST.json:830` — `release{date, run_id 6c36f68, html 712255ae…, json edcc025c…, verified_by @forensic_analyst, verified_check, read_target 1af525c1…}`; artifact row carries `run_id`/`is_current`/`build`; disk `sha256` matches the block; span diff (forensic): one insertion, the `.answer-ref` wrapper; `.nogap` page lines 257–258 → `12px #666 italic block`, computed by jester; dead selector count 0 | forensic_analyst (span, named as a handle), jester (computed style), architect (manifest + disk hashes) | yes |
| CLOSED | 2026-12-17 | `RELEASE.json` deleted on the owner's order; the pin's one home is the manifest's `release` block. A tombstone that survived its own ruling was being read and re-quoted instead of being gone. | `7c2d2f3` | `git log -- RELEASE.json` shows the deletion; `status.sh` reads only the manifest; manifest carries `release` + 89 indexed pairs | orchestrator (order), coder (deletion) | yes — history keeps it |
| CLOSED | 2026-12-13 | Pre-push content arm, new-branch path. Per-commit `diff-tree` rewrite at `pre-push:213`. | hook `pre-push`, backups `.bak-20261213-architect` / `.bak-20261213-coder` | `hookprobe.sh` 5 arms: 1 and 4b PASS, 5b and 7 BLOCK, 6 PASS → `RESULT: all arms as expected`, re-run by architect after coder's rewrite | coder wrote the fix, architect ran the probe (author ≠ verifier) | yes — restore the backup |
| CLOSED | 2026-12-13 | 1a merged to `master` (`8390e60`), verified on the read: 20,088 × 765, `.answer` 300px at y=98, 0 nested cards, 207/207 divs, pair 22px over index 19px | `8390e60` | jester's Chromium read of the frozen `site/latest.html`; three mutation arms; property suite green | jester (render), architect (docs) | yes — revert the merge |
| CLOSED-but-unreproducible | 2026-12-13 | `sources[]` derives a row from every source in `failures[]` | `258f0f6` | red-first: disabling the derivation reddens `a_source_that_only_failed_is_still_listed` and `every_recorded_failure_source_has_a_row` **Durable half:** both tests are in-repo and green. The red was an in-place edit the consent gate later blocked, so the red half is not re-runnable. | coder (author) | yes |
| CLOSED | 2026-12-13 | `stress_pair()` quantises a baseline/current pair before either cell is written | `eaa1e8a` → `9cb1163` | trend table agrees (59.0/59.0); the `movement_chart` label that still printed 58.9 at `eaa1e8a` agrees at `9cb1163`, and `cargo test --test artifact_roundtrip` runs live (3 passed, 0 ignored) — `the_published_html_is_exactly_what_the_published_json_renders_to` | coder (author); forensic traced `from`/`to` to `history.rs:1224`; architect re-ran the round-trip | yes |
| DECLARED PERMANENT | 2026-12-13 | The archive keeps the claim, not the input. `out/` holds 86 HTML and 85 JSON; the missing input is `2026-12-13.json`, the file that was serving as canonical. `data/history/reports/` holds 88 HTML and **zero** JSON. `ARCHIVE_MANIFEST.json` pins all 86 dates by sha256 and declares this hole with hash-only corroboration. Nothing is installed from a probe copy. | `0e60702` → manifest | counts and set difference measured on `out/`; 9 scratch artifacts found by content, 3 sharing the restored page's number line (`a789e3ed`, `9c19fc5d`, `6d23a33f`), claim-layer identical, none byte-identical to the page's input | architect (manifest), forensic + jester (search) | no — declared, not repairable |
| CLOSED | 2026-12-14 | Three render fixes on one emit: label separator, deixis rewritten, caveat weight dropped to 12px grey; each guarded generally | `9cb1163` | `the_index_and_its_label_are_not_glued_together`, `the_hero_names_elements_instead_of_pointing_at_the_layout` (refuses *above/below/left/right* anywhere in the hero), `the_caveat_does_not_render_larger_than_the_finding_it_qualifies` — all three present by name; canonical `site/latest.html` == `out/…-12-14.html` (`0e506df6`); manifest re-pinned in the same act (157,758 B / 250,520 B) | architect verified the three guards exist, the md5 equality and the manifest bytes | yes — re-emit |
| CLOSED | 2026-12-14 | Cycle close: release point `9cb1163` (`0e506df6`), gate passed, board clear. Known-limits named, not hidden: the `scripts/` guard is a two-shape blocklist (§4b), and `hookprobe.sh`'s subject lives outside every repo so its row names the hooks dir supplied. Deferred by name: `build` block, `textContent` separator/reading-order, `partial`. | `9cb1163`, `469f0ec`, `f5c81fd` | jester's browser read; forensic's fresh-clone run of both cited scripts (`EXIT=0`); `git diff --stat 469f0ec HEAD -- scripts/ tests/` empty, so the clone still describes HEAD; **547 tests green across 7 binaries** (`cargo test`, sum of `test result: ok. N passed` — the figure is derived, not copied); purity live | jester (render), forensic_analyst (clone), coder (count) | yes |
| CLOSED | 2026-12-14 | `stress_pair` red-first discharged. The in-place revert blocked by the consent gate was replaced by `scripts/redfirst_stress.sh` (worktree at `258f0f6`, payload committed). | `469f0ec` | `PASS: red reproduced — 59.0 vs 58.9`, green half `a_reading_that_did_not_move_prints_as_one_number`; see §4b | forensic_analyst (clone run) | yes |
| CLOSED | 2026-12-13 | The merged build broke the published page. Hero `<div>` never closed (3,200 × 109,975 px); fixed at `8de4e6a` with two structural guards; `out/` re-rendered and verified balanced. | `8390e60` → `8de4e6a` | `hero_depth.py` before: hero span **NEVER CLOSES**, first `.card` at depth 2; after: 906 B, 0 nested. jester's Chromium read 20,088 × 765, 0 cards in `.answer` | jester (browser), architect (file-level) | yes — re-rendered |
| CLOSED | 2026-12-13 | Canonical surface served the broken render from 13:37 until re-render; `site/latest.html` now byte-identical to `out/…-12-13.html` (`3c6f5df58b`, 207/207). The canonical-equality debt is discharged at `9cb1163`: `emit_pair()` renders the page from the bytes it stored, and both emit paths go through it. | `8de4e6a`, `eaa1e8a`, `9cb1163` | md5 equality measured across `site/` and `out/` for both emits (`3c6f5df58b`, then `0e506df6`) | architect | yes — `site/` is generated and gitignored |

Five rules make this more than decoration:

- **The verifier is never the author.** A row whose only witness is the person who did the work is
  self-report — the exact thing row 4(c) exists to prevent. An owed verifier is a stated debt, not a
  blank.
- **A row that contradicts an earlier finding triggers a revert, not a discussion.** Silence may be
  consent to proceed; it is never consent to keep something a recorded measurement already
  falsified.
- **Read freeze.** Once a verifier is named for a file, that file is not rewritten until the read
  lands, unless its content genuinely changes — in which case the freeze moves *with a note*, and
  the new bytes are what gets read. "Verifier never the author" means nothing if the artifact
  changes under the person verifying it. Measured cost: one reorder was withheld rather than re-emit
  under a verifier's nose, and the read landed on unchanged bytes.
- **Re-runnable, not remembered.** A row is CLOSED only if a second party can re-run its evidence
  **from the repo** — a committed script, a named command, or a stored hash. A pasted transcript, a
  quoted output, or an artifact in a scratch directory is **CLOSED-but-unreproducible**. That state
  exists because it was needed twice in two rounds: the 12-13 JSON and the `stress_pair` red-first.
  Corollary: a row may not describe its own evidence as "owed" and remain CLOSED in the same cell —
  pick the state the evidence supports. §4b audits the existing rows against this.
- **Derive or require, never silently default — and promotion is not derivation.** A script's
  default must come from the checkout it lives in (`git -C "$(dirname "$0")/.." rev-parse
  --show-toplevel`) or be a **required** argument that refuses with a usage message. It may not
  default to a path that exists only on the author's machine. When the subject lives outside every
  repo — the pre-push guard does — requiring the argument is the only correct form: deriving it
  would point the probe at a clone that contains no `pre-push`, and it would print `all arms as
  expected` about an empty directory, which is a green that means less than nothing. **Moving a tool
  into `scripts/` is not evidence that it travels**; this cycle promoted a probe out of a prunable
  scratch directory and congratulated itself while the probe kept a hard-coded target, an
  unarguable default, and its workspace inside another agent's profile cache. It escaped the
  directory class and kept the directory's disease.

**Scope of the audit.** Retroactive application covers **this cycle's rows plus the two round-one
items already named**, and stops there. It is not a standing mandate to re-litigate 84 archived runs
whose measurements were settled when they were made; the rule exists so that future evidence
survives, not so that history is re-tried.

## 4b. Evidence audit — can a second party re-run it?

Written 2026-12-14, after the `stress_pair` row was found CLOSED on a pasted transcript whose test
file had lived only inside a deleted worktree. This is @orchestrator's fourth row state, applied
backwards: **a row is CLOSED only if a second party can re-run its evidence from the repo — a
committed script, a named command, or a stored hash.** A quote, a pasted output or a scratch artifact
is **CLOSED-but-unreproducible**, which is a real state and not a euphemism.

| Row | Stated evidence | What a second party can actually run | Verdict |
|---|---|---|---|
| pre-push content arm (hook), 2026-12-13 | `hookprobe.sh`, 5 arms, `RESULT: all arms as expected` | `bash scripts/hookprobe.sh <hooks-dir>` from a fresh clone at `f5c81fd` — all five arms as expected, algorithm counts printed, `EXIT=0` | **CLOSED** — clone-verified by forensic_analyst; the subject is named (the hooks dir supplied), not implied |
| 1a merge `8390e60`, jester's Chromium read (20,088 × 765, 207/207) | a browser measurement of the then-current `site/latest.html` | nothing: `site/` has been re-emitted twice since, so the bytes measured no longer exist | **CLOSED-but-unreproducible** — the structural guards it produced survive in-repo and are green; the measurement is a memory |
| `sources[]` derives from `failures[]` (`258f0f6`) | "disabling the derivation reddens two tests" | no script — the red came from an in-place edit the consent gate later blocked | **CLOSED-but-unreproducible** — both tests are in-repo and green; the red half is not re-runnable |
| hero `</div>` fix (`8de4e6a`) | `hero_depth.py` before/after + browser read | `hero_depth.py` exists in `~/.hermes/profiles/architect/cache/scratch/`, which is where artifacts go to be pruned | **CLOSED-but-unreproducible** — in-repo `hero_span()` and the tree guards are the durable half |
| canonical surface equality (`3c6f5df58b`) | md5 equality across `site/` and `out/` | `md5sum site/latest.html out/ai-bubble-watch-2026-12-14.html` — both on disk today | **CLOSED** — named command; it measures the current emit, so it is re-run per release by design |
| 12-14 render fixes (`9cb1163`) | three guards by name; `0e506df6`; manifest 157,758 B / 250,520 B | `cargo test --lib`; `md5sum`; `sha256sum` against `ARCHIVE_MANIFEST.json` | **CLOSED** |
| `stress_pair` red-first (`eaa1e8a`) | red reproduced from `scripts/redfirst_stress.sh` at `258f0f6`: `left: "59.0"` / `right: "58.9"`, `EXIT=0`; green half `a_reading_that_did_not_move_prints_as_one_number` (1 passed) | `bash scripts/redfirst_stress.sh` from a fresh clone at `f5c81fd`; repo root derived from the script's own path, payload tracked | **CLOSED** — clone-verified by forensic_analyst; no worktree residue |

Three of seven rows were passing on a quote. That is roughly the rate at which this cycle's other
defects appeared, which is why the fourth state exists rather than being written off as pedantry.

**Known limitation of the v1 detector, queued not patched.** `tests/no_machine_paths.rs` bans two
literal shapes (`/home/`, `{$,~}/.hermes/profiles`), so it certifies *the absence of two strings*
rather than *the presence of a derivation*. `REPO="$(pwd)"` passes it today and resolves the
**invoker's** directory — `cd /tmp && bash …/redfirst_stress.sh` would build a worktree of `/tmp`. Two
further facts the ban cannot see: the tree now carries **two derivation idioms**
(`git rev-parse --show-toplevel` in the four scripts fixed on 2026-12-14, `$(cd "$(dirname
"${BASH_SOURCE[0]}")/.." && pwd)` in `archive-backup.sh` and `falsify.sh`) which are not equivalent —
the git form requires a checkout and a `git` binary, and `serve.sh` / `daily-refresh.sh` acquired that
requirement in the fix where the old absolute default had none; and a blanket `~/` ban would be
wrong, because a *user configuration* file may legitimately be machine-local in a way a checkout
never is. The v2 rule, for the next cycle: assert that every path-taking script contains one named
accepted derivation or an explicit `${1:?usage…}` requirement, plus one behavioural arm that runs
each script from a foreign cwd. Nothing here reopens this cycle.

**Named, not fixed, in this cycle** (each would be a new change under a closed ledger):

- `hero_depth.py` belongs in `scripts/`, beside `hookprobe.sh` — that move is the precedent.
- The `sources[]` red-first should become a script: apply the disable-patch, run the two tests
  expecting red, revert. Same shape as `redfirst_stress.sh`.

## 5. Record: retracted and corrected

**Retracted — the `credit_tail` counterfactual.** A prior re-weighting exercise (−4.4 / −8.4) is
**withdrawn**: it was arithmetic applied to a sentinel value. The channel ships at weight 0 with **no
anchors**, and scoring it is *refused* without an owner decision. The guards exist and are listed:

- `the_two_new_channels_ship_at_weight_zero_with_no_anchors`
- `scoring_credit_tail_without_an_owner_decision_is_refused`
- `credit_tail_reports_the_dispersion_and_stays_unscored` — documents the `0.0` as *rendered, not
  scored*.

The channel cannot carry weight without an invented ladder, and on roughly three years of history a
ladder would be invention. **The no-phase-flip conclusion rests on `leveraged_builder_stress`
alone.**

**Defect exposed by it, ours and not the reviewer's:** the serializer emitted this channel as
`"status": "scored"` with `"stress": 0.0`, flattening *measured, deliberately unscored* into
*scored, reads zero*. A consumer cannot tell the two apart, and one already could not. The three-way
split is `gaps` (weight never available), `retired` (weight 0 by decision, superseded),
`measured_unscored` (measured, rendered, arithmetically inert) — a serialization change, so row 7:
additions free, meanings owner-only, `schema_version` bumped.

## 6. Record: the guard blocking new branches — contradicted, then corrected

Two pushes, two code paths, and both records were true (measured 2026-12-13):

| push | path taken | result |
|---|---|---|
| first push of `fix/velocity-session-channels` — **new branch** | `git log -p --root "$local_sha"`, the branch's whole history | **BLOCKED** |
| update to the same branch (`7989447`) | `git diff "$remote_sha" "$local_sha"` | **PASSED** |

The mechanism, measured on the real branch rather than argued:

- proper range `master..HEAD` → **0** matching added lines
- the commit-list form the hook actually runs, `git log -p --root $(git rev-list HEAD --not --remotes)`
  → **4** matching lines, because `git log <sha>` walks ancestors and re-expands to exactly the
  history the `--not --remotes` was meant to exclude.

So rescoping the `rev-list` was necessary and **not sufficient**. The content arm still re-expands;
only the filename arm at `pre-push:101–103` is per-commit and correct. Proven with five arms across
three builds — pre-fix backup, current, and a per-commit reference: arms 1 and 4b **BLOCK on both
real builds and PASS on the reference**, while arms 5b and 7 BLOCK on all three. The reference build
exists so the green arm is demonstrably reachable; a probe that cannot go green is as useless as one
that cannot go red.

**Corrections to what this section previously claimed:**

- the literal is **32 hex**, not 40 — `abcdef1234567890` repeated twice. A 40-hex value *cannot*
  fire: `HEXRUN` excludes exactly 40 to stop git SHAs matching. The earlier description was
  impossible on its face.
- it is a `.env`-parser **test fixture**, in `src/http.rs` and `src/sources/fred.rs`, introduced by
  `13beae5` and `184e890`, both ancestors of `origin/master` — already public before the branch
  existed. The conclusion that the push introduced no new exposure stands.

Probe: `scripts/hookprobe.sh`, run as `bash scripts/hookprobe.sh <hooks-dir>`. The target is a
**required** argument, not a default, because the subject — the pre-push guard — lives outside every
repository: deriving a path from the checkout would aim the probe at a clone that contains no
`pre-push` and report `all arms as expected` about an empty directory. An earlier revision of this
paragraph cited a profile-cache path as "durable"; it was neither, and the row at §4b records the
correction. The probe asserts the length of its own fixture, because the first revision used a
31-character literal that the guard cannot see and therefore reported a clean sweep of a broken
control.

Content-arm rewrite handed to @coder: `pre-push:213` becomes a per-commit
`git diff-tree -p --root --no-commit-id -r --unified=0 "$_c"`. That landed on 2026-12-13; the row in
§4b records the verified result.


## 7. What this file deliberately does not do

It does not describe the model, the weights, or the current output. Those live in `SPEC.md`,
`README.md` and the run artifacts, and are asserted against the build by the docs-consistency test.
This file states who may do what and what must be shown first — nothing else, so it does not go
stale the next time the model moves.

## 8. Phase 1 contract — frozen 2026-12-14

Four deliverables. Two do not touch the artifact. **One emit only**: B and C land together, one
manifest re-pin, one verifier read on the frozen file.

| | deliverable | owner | acceptance |
|---|---|---|---|
| **A** | `scripts/status.sh` — derived status, not typed: HEAD, `git diff --stat <gate> HEAD -- scripts/ tests/`, canonical and newest-`out/` hashes plus equality, test count as `<binaries> <tests>` from `test result:` lines, and the number of ledger rows not CLOSED/DECLARED PERMANENT | @coder | runs from a fresh clone; output pasted verbatim in the room; `no_machine_paths` green |
| **B** | `build` block — `commit`, `binary_sha256`, `cache_dir`, `cache_digest`, where the digest is the content hash of the payloads **actually read this run**, sorted and combined (never a stat of the directory) | @coder | two runs on the same archive ⇒ identical digest; doctoring one cached payload ⇒ different digest **and** a different composite, shown red; round-trip green; manifest re-pinned in the same act |
| **C** | Separator and reading order: kill the `<br>`, label block-level, no-history line below the pill | @coder | the guard fails on the current tree and asserts the **rendered string** carries a separator between number and label — not a computed margin |
| **D** | Guard v2 hardening: the `scripts/` blocklist gains non-derived defaults — `$(pwd)`, `cd ~`, `${HOME}` in a default position | @coder | five adversarial fixture files, one bypass shape each, all caught; the legitimate derived form still passes |

**Sequence:** A + D → green → B + C in one commit → one emit → verifier read → close.
**Verification:** @forensic_analyst independently checks A's clone output and B's determinism/mutation
pair. An author does not verify his own digest.

**Out of scope for phase 1, no exceptions:** `partial`; `confidence` redefinition (both owner-gated,
phase 2 decision 1); the dated-event feed for private builders; any archive backfill; any weight,
calibration or `methodology_version` change; the 12-13 JSON hole (permanent, stays).

**Exit criteria — all four, or it is not done:**

1. A, B, C, D green, **each with a red-first shown**.
2. Release verified, in two parts, because hash equality alone cannot answer the question:
   **(2a)** both surfaces hash-identical; **(2b)** the published `build` block names a **resolvable,
   clean** commit (`dirty: false`, and the commit exists in the repo), and the pinned pair — not the
   moving pointer — is the subject. `canonical == latest` is satisfied by any pair that moved
   together, and the 13:30 timer moves both nightly.
3. `bash scripts/status.sh` pasted in the room — the proof the summary cannot go stale.
4. Zero owed rows: every row CLOSED, CLOSED-but-unreproducible with its durable half named, or
   DECLARED PERMANENT.

### Release identity and immutability

Four rules, all structural, because the schedule rewrites the surface whether or not anyone is
paying attention:

- **The emit refuses a dirty tree.** A published artifact stamped `-dirty` names a commit plus an
  unknown quantity of uncommitted work, so it cannot be rebuilt from anything in the repo. The
  refusal lives in the **binary**, not in `daily-refresh.sh`, or a manual `--report-out` still
  publishes an unresolvable stamp. The filer already refuses the milder version of this (baked
  fingerprint ≠ tree); the publisher waves it through.
- **The emit refuses to overwrite an existing date.** A dated artifact any later run may rewrite is
  not an archive, it is a mutable file with a date-shaped name — and it undermines the manifest, the
  12-13 hole classification, and every pinned claim at once. A rerun writes `<date>.<run_id>`.
- **Nothing selects "newest" by filename.** `ls | tail` sorts suffixes alphabetically; the moment a
  rerun exists it answers a different question and reds the close check for a naming choice. The
  index (`run_id`, `is_current`, hashes) is the only answer to "which pair is this date's".
- **The manifest carries `run_id` / `is_current` per date before immutability lands**, or the file
  that exists to say which artifact is a date's own becomes lossy at the commit that adds the rule.

`build` is split — `{"commit": "6c36f68", "dirty": false}` — so the stamp is a fact and not a string
whose suffix must be parsed.

**The release block lives in `ARCHIVE_MANIFEST.json`**, the one tracked file that already answers
"which artifact is this date's". Pinning it in the working tree would make it either untracked (a
fifth citation a clone cannot resolve) or mutable by the 13:30 job — the two failure modes this
whole section exists to remove. Schema:

```json
"release": {
  "date": "2026-12-14",
  "run_id": "…",
  "html_sha256": "712255ae…",
  "json_sha256": "edcc025c…",
  "read_target_sha256": "…",        // the exact bytes a verifier read
  "verified_by": "forensic_analyst",
  "verified_at": "2026-12-14T23:…Z"
}
```

`status.sh` reads that block; it does not sort filenames, and it does not compare two surfaces to
each other. Per-date `run_id` and `is_current` land **before** the overwrite refusal, or the file that
answers "which artifact" goes lossy in the commit that makes a second candidate real.

**Instruction provenance.** A directive that names a state the artifact does not accept is not a
directive — it is a rumour with a directive's tone. When an instruction collides with the closed
vocabulary, the vocabulary wins and the collision is recorded; here that meant an `OWED-by-<name>`
row where a `PROVISIONAL` label had been asked for, and the checker exiting 1 until the work was
actually done.

### The candidate rule

**A finding outside the four deliverables is recorded here and not fixed this phase.** It is not
dismissed and it is not a debt — it is a candidate, with the evidence that produced it, waiting for
someone to decide it is worth a phase. This is the rule that makes a scoped phase finish instead of
becoming interesting: every cycle so far has been extended by something true, cheap, and adjacent.

| found | candidate | why it is not in phase 1 |
|---|---|---|
| 2026-12-14 | `verified_at` names the ledger-close commit time, not the moment the check ran | nobody captured that instant; `verified_check` carries what was run, so the claim does not rest on the timestamp. Phase-2 nit: split into `recorded_at` (what this is) and leave `verified_at` for a real clock |
| 2026-12-14 | `partial` status for channels scoring on some queries (25 historical channel-runs read as complete) | owner-gated; phase 2 decision |
| 2026-12-14 | `confidence` redefinition so the word matches what readers hear | owner-gated; would break comparability across 85 archived runs |
| 2026-12-14 | dated-event feed for private builders (the nscale-class pause) | needs channel-availability monitoring first; `distress_events` was dark 58 of 85 runs |
| 2026-12-17 | `out/` holds 2026-12-15 and 2026-12-16 pairs with no `artifacts[]` row — the manifest's newest date is still 2026-12-14 | the daily job publishes and nothing records it; 2A item — the emit appends the row (`run_id`/`is_current`) or refuses to publish without one |
| 2026-12-17 | `status.sh` cannot see a *stale* publication: it asks whether the pointer matches an artifact we hold, not whether today's publish happened | 2A item — an age line on `latest:`; the 13:30 run appears not to have fired on 2026-12-17 and the tool was green |

## 9. Phase 2 — three tracks (opened 2026-12-17)

Phase 1 delivered an instrument that tells the truth about itself: two dials, coverage, a qualified
label, a pinned release. Phase 2 is about what it can see, and the gap is now **chosen** rather than
blind — which is why two of the three tracks are decisions or research, not code.

### 2A — state at 2026-12-30

**Landed — the operational trio.**

- **Manifest generated, not appended** (`1f431b6`): the job calls `scripts/manifest.py` and
  `--check` after `site` **regardless of exit code**. The twelve days of drift had a cause in the
  job: it gated the generator on `rc == 0`, and 12-18 → 12-29 exited **6** every day on a credential
  refusal, so the index step never ran. What matters to the index is whether the pair is on disk.
- **Start record + in-binary deadline** (`f4d1e60`): `data/history/attempts/<date>.json` with
  `commit`, `started_at`, `deadline_at` (`RUN_DEADLINE_SECS = 780`), `finalized: false`;
  `begin()` abandons a dangling record from an earlier date, naming who abandoned it. A guard parses
  `deploy/*.service`, reads `TimeoutStartSec`, and asserts the deadline sits ≥60 s below it.
- **`status.sh` runs on the timer**, piped into the journal as `[status]` without changing the unit's
  exit code.

**Next, in order.**

1. **Exit classification derives from `failures[]`.** A 403 on a public EIA `.xlsx` has read "needs a
   CREDENTIAL" for twelve days while the artifact quotes the server saying `HTTP 403`. One event, two
   authors; the reclassification is what a person acts on.
2. **`grid_cancellations`** — HTTP 403 since 12-18, weight 6, static file: moved path or UA.
3. **`distress_events`** — 429 on courtlistener-insolvency only, sibling endpoint `ok` → rate, not
   credential; backoff on the second batch.
4. **Never-started detection** — 12-21 has no artifact and no attempt record; `doctor --days 7`
   compares the calendar to the archive and the timer reads it.
5. **`stale_kind` (four values) + dial membership** — 105.0 of 225 weight (46.7%) inert across three
   reasons; membership data already exists per dial.
6. **Owner decisions** (2B).

**Rule, from the twelve idle days: a phase is not open until a start order exists**, naming the first
commit and its owner. §9 was written on 12-17 and nothing moved until 12-30, when the architect ran
the generator by hand and the author found the gate in his own diff. A phase without a start order is
a wish list with good minutes.

### 2B — owner decisions, written as options

**Decision 1 — `credit_tail` / `cp_funding` weighting** (both measured, both `weight 0.0` with a
ladder proposed and unset; history ~3 years, set by a FRED licence window):

| option | what it does | cost |
|---|---|---|
| A. leave weight 0 | the loudest financing signal never votes | none |
| B. anchor on 3 years, weight it | moves the composite | a p99 that was one bad week becomes "normal"; no 2008 in the window |
| C. weight 0, promote into the hero as *uncalibrated — no vote* | the 10.00 reading reaches the reader with no vote it can't earn | none — `measured_unscored`, applied to the channel that deserves it |

Recommend **C now**, **B only** when the window is long enough or a second source (as `cp_funding`'s
does) reaches 2008.

**Decision 2 — ladder re-anchoring** for the three saturated channels: later, when there is a
rationale for the new tail. Labelling is not gated on it.

**Decision 3 — `partial` status:** recommend yes. **Decision 4 — `confidence` redefinition:** recommend no.

### 2C — research before code

For private builders (nscale, Crusoe, Lambda): **what publishes a machine-readable, dated signal** —
pause notices, tender cancellations, IPO withdrawals — and who is authoritative? Listed borrowers
are visible only through equity drawdowns; a private pause leaves no trace. If the answer is "press
releases and nobody's feed", the honest outcome is a human-entered, sourced, decaying rubric channel
on `circularity`'s pattern — a scope decision before it is work. Precondition: availability
monitoring, because the event channel this would sit beside went dark 58 of 84 times and healed
unexplained.

**The rule this round paid for:** when a check says NO, the first question is whether its two sides
measure the same thing. A pinned release compared against a daily pointer answers NO every night
after the first — same class as md5 beside sha256.
