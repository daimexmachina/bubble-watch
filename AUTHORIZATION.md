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

Where a change alters what a page **asserts** rather than what it computes, assert on rendered
output — but as **properties**, never as a pasted golden string. A snapshot gets "fixed" by pasting
whatever the build now emits, and after two or three of those it is an approval stamp.

- **When the phase label sits inside its own error bar** (band margin below demonstrated model
  drift), the hero MUST carry the qualifier, and MUST NOT present the phase as a bare claim.
- **When it does not**, the qualifier MUST be absent, or it becomes permanent boilerplate that
  readers stop seeing.
- **The mover named above the fold MUST be the one the list ranks first**, after single-session
  channels are handled per the window rule.

These hold across copy edits. A golden string does not.

## 4. Ledger — post-audit replaces pre-approval

Every automatic merge or ruling gets one line here, written when it happens.

| Date | Action | Commit | Evidence | Verified by (≠ author) | Revertible |
|---|---|---|---|---|---|
| 2026-12-13 | Pre-push guard rescoped to introduced commits | hook `pre-push`, backup `.bak-20261213-architect` | `hookprobe.sh` arms 1/2/3: base passes, synthetic secret BLOCKS (filename + content arms), clean branch passes | architect wrote the probe — **second reader owed** | yes — restore the backup |

Two rules make this more than decoration:

- **The verifier is never the author.** A row whose only witness is the person who did the work is
  self-report — the exact thing row 4(c) exists to prevent. An owed verifier is a stated debt, not a
  blank.
- **A row that contradicts an earlier finding triggers a revert, not a discussion.** Silence may be
  consent to proceed; it is never consent to keep something a recorded measurement already
  falsified.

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

## 6. Record: the guard that was blocking new branches

Measured 2026-12-13, first push of `fix/velocity-session-channels`. The pre-push guard's
**new-branch** path built its diff with `git log -p --root "$local_sha"` — the branch's *entire*
history — instead of the commits the remote does not have. Every first push therefore re-read every
commit ever made, and blocked on content already public on the default branch: four `.env`-parser
test fixtures (a synthetic 40-hex placeholder, repeated) introduced by commits that are ancestors of
`origin/master`. Scanning only the unpushed commits returned **zero** matches.

The fix scopes the diff to `git rev-list "$local_sha" --not --remotes`, which still covers every
commit being introduced and degrades to all reachable commits when no remotes are fetched — the
fail-closed direction, unchanged. Proven with a fire/no-fire pair, per row 5: a synthetic secret in a
new branch still BLOCKS, on both the filename arm and the content arm; a clean new branch PASSES.

It mattered more than the false positive: a guard that blocks routine work teaches the bypass, and a
bypass used routinely is a control nobody reads.

## 7. What this file deliberately does not do

It does not describe the model, the weights, or the current output. Those live in `SPEC.md`,
`README.md` and the run artifacts, and are asserted against the build by the docs-consistency test.
This file states who may do what and what must be shown first — nothing else, so it does not go
stale the next time the model moves.
