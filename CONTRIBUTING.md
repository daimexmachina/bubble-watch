# CONTRIBUTING

**A check that has never been seen to fail is not a check, it is a comment with syntax.**

That is the first rule here because it has been rediscovered five times independently on this
project, and every instance failed **open**:

1. a `#[test]` with no attribute — compiled, never ran;
2. a `#[test]` with two attributes — registered twice, inflating the published count so the count
   test stayed green;
3. a refusal test whose fixture carried a fallback path, so it could not refuse;
4. a probe fixture of 31 characters against a 32-character threshold — the guard could not possibly
   fire, and the probe reported a clean sweep of a broken control;
5. a `--not --remotes` constraint applied to a `rev-list` and then discarded by the `git log` that
   consumed it, re-expanding to the history it was meant to exclude;
6. a hierarchy test that parsed `font-size` out of the stylesheet and passed on a page whose hero
   `<div>` never closed — the document shipped 3,200 × 109,975 px, one blank strip, headline at pixel
   54,980. Every class name was present. Nothing rendered.

Five of the six were written by people who knew the rule. Instance 4 was written in this repository
by the person who wrote this file, minutes after writing the rule down. Assume it will happen again
and design for it.

## What satisfying the rule looks like

- **A guard ships with a demonstrated red.** Revert the code it guards, paste the failure, restore,
  paste the pass. One targeted revert per arm; no framework required.
- **A fixture must be shown to reach its own threshold.** Assert the length, the shape, the value —
  whatever the matcher needs — instead of trusting that it looks right.
- **A probe must be shown to go both ways.** Arm A must pass, arm B must block. A probe that cannot
  go green is as useless as one that cannot go red; it just fails differently.
- **A renderer with two branches must have both exercised.** The same struct printed `nothing —
  all 225 weight answered` in HTML and `-0.0 of that weight is missing (-0.00%)` in JSON, because
  one renderer had a branch nobody had run.
- **A property about a page is evaluated on the element tree, not the stylesheet.** Class names can
  all be present in a document that never closes a `div`; the page then ships as one 110,000-pixel
  strip and every CSS assertion still passes. Assert structure (depth returns to zero, no `.card`
  inside `.answer`) before asserting style.
- **The record goes in the ledger** (`AUTHORIZATION.md` §4), verified by someone who is not the
  author. An unverified row is self-report, which is the failure the rule exists to prevent.

## Reproducing a run

Two people reproducing "the same day" produced composites 1.3 points apart, which is larger than a
week of market movement. The cause was not the data and not cache warmth: an agent-launched process
does not load `EnvironmentFile=%h/.config/bubble-watch/env`, so `COURTLISTENER_TOKEN` was unset and
two channels (14 of 225 weight) were dark **by construction**. With the file loaded, an independent
run matched production to `1.2e-08` (float summation order, not data).

So a reproducer is pinned on four things, in this order:

1. **commit** — the SHA being reproduced;
2. **cache directory** — pinned, not implicit;
3. **environment** — `set -a; . ~/.config/bubble-watch/env; set +a` before any hand-launched run;
4. **coverage assert** — the run must report the same coverage as production, or refuse to publish a
   gap figure. A gap you manufactured by launching the binary yourself is indistinguishable from a
   source outage, and one was reported as an outage for two rounds.

**A service run and a hand-launched run are two different instruments that share a name** until (3)
holds. Say which one a number came from, or the number is not comparable to anything.

## Where the rest of it lives

`AUTHORIZATION.md` — who may do what, what evidence is required, and the ledger. This file does not
restate it. Nothing here is a rule about the model; for that, read `SPEC.md`.
