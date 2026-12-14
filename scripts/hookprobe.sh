#!/usr/bin/env bash
# hookprobe v2 — the pre-push CONTENT arm, both push paths, and the red-first fixture.
#
# v1 could not fail: its "clean" branch had no firing literal in its ancestry, so a broken
# whole-history scan and a correctly scoped one returned the same answer. v2 fixes that,
# and asserts its own fixture actually matches the guard's HEXRUN (a 31-char literal is
# invisible to it, which is how the first revision of this probe silently passed).
#
#   ARM 1  new branch, literal only in ancestry     PASS fixed | BLOCK broken
#   ARM 4b new branch, literal only in ancestry     PASS fixed | BLOCK broken   <- red-first
#   ARM 5b new branch, literal introduces itself    BLOCK both                  <- control
#   ARM 6  update push, literal only in ancestry    PASS both
#   ARM 7  update push, ADDS a new literal          BLOCK both
#
# Usage: bash hookprobe.sh [hooks-dir | path-to-pre-push | ref]
#   ref = current hook + the per-commit diff-tree rewrite, to prove the green arm is reachable.
set -u

# REFUSE, DON'T DEFAULT. Deriving the hooks dir from this checkout would point at a clone that
# contains no `pre-push` (the guard lives outside every repo), so the probe would run its arms
# against an empty directory and print "all arms as expected" about nothing — a green that means
# less than a green on the wrong machine. So: the target is a REQUIRED argument, a missing hook
# exits 2, and the sandbox is a mktemp directory rather than a path inside another agent's
# prunable profile cache.
#
#   Usage: bash hookprobe.sh <hooks-dir | path-to-pre-push> [ref]
ARG="${1:?usage: hookprobe.sh <hooks-dir | path-to-pre-push> [ref]}"
if [ "$ARG" = "ref" ]; then
    echo "usage: hookprobe.sh <hooks-dir | path-to-pre-push> [ref]" >&2
    echo "  'ref' is the second argument; it names the target, it does not replace it." >&2
    exit 2
fi
MODE=""; [ "${2:-}" = "ref" ] && MODE=ref
if [ -f "$ARG" ]; then LIVE="$(dirname "$ARG")"; HOOKSRC="$ARG"; else LIVE="$ARG"; HOOKSRC="$ARG/pre-push"; fi
[ -f "$HOOKSRC" ] || { echo "no pre-push at $HOOKSRC — refusing to probe an empty hook directory" >&2; exit 2; }
S="$(mktemp -d "${TMPDIR:-/tmp}/hookprobe.XXXXXX")" || exit 2
trap 'rm -rf "$S"' EXIT

case "$MODE" in
    ref)
        mkdir -p "$S/hooks-ref"
        awk '
          /diff_text=\$\(git log -p --format= --unified=0 --root \$_new_commits/ {
            print "            diff_text=\"\""
            print "            for _c in $_new_commits; do"
            print "                diff_text=\"$diff_text$(git diff-tree -p --root --no-commit-id -r --unified=0 \"$_c\" 2>/dev/null || true)\""
            print "            done"
            next
          }
          { print }
        ' "$HOOKSRC" > "$S/hooks-ref/pre-push"
        chmod +x "$S/hooks-ref/pre-push"
        HOOKDIR="$S/hooks-ref" ;;
    *)
        if [ -f "$ARG" ]; then
            mkdir -p "$S/hooks-custom" && cp "$ARG" "$S/hooks-custom/pre-push" && chmod +x "$S/hooks-custom/pre-push"
            HOOKDIR="$S/hooks-custom"
        else
            HOOKDIR=$ARG
        fi ;;
esac
echo "hook: $HOOKDIR/pre-push"
[ -f "$HOOKDIR/pre-push" ] || { echo "no hook there"; exit 1; }
bash -n "$HOOKDIR/pre-push" || { echo "hook has a syntax error"; exit 1; }

cd "$S" || exit 1

# 36 hex: inside HEXRUN (32..39). 40 is deliberately excluded by the guard (git SHAs).
LIT="9f3c2ab7d41e58c60d7b2e91a4f80c3d5e6a"
echo "literal: ${#LIT} hex chars"
case ${#LIT} in 32|33|34|35|36|37|38|39|41|42|43|44|45|46|47|48) ;;
    *) echo "FATAL: the probe's own literal cannot match the guard"; exit 2 ;; esac

git init --bare -q remote.git
git init -q work
cd work || exit 1
git config user.email probe@localhost
git config user.name probe
git config commit.gpgsign false
git remote add origin ../remote.git

push() { git -c core.hooksPath="$HOOKDIR" push "$@"; }

FAILED=0
arm() { # name want(PASS|BLOCK) command...
    local name=$1 want=$2; shift 2
    "$@" >"$S/$name.log" 2>&1
    local rc=$? got=PASS
    [ $rc -ne 0 ] && got=BLOCK
    if [ "$got" = "$want" ]; then echo "  $name: $got (as expected)"
    else echo "  $name: $got  <<< UNEXPECTED (wanted $want)"; FAILED=1; fi
}

# ── setup: an ancestor carrying the literal, published to the remote ──
printf 'api_key = "%s"\n' "$LIT" > fixtures.txt
git add fixtures.txt && git commit -q -m "land the fixture"
git push -q --no-verify origin HEAD:refs/heads/master
echo "setup: master carries the literal, already on the remote"

# ── setup: a branch that IS on the remote, so arm 6 is a genuine update push ──
git checkout -q -b published
printf 'kept\n' > kept.md && git add kept.md && git commit -q -m kept
git push -q --no-verify origin published:refs/heads/published
echo "setup: published branch exists on the remote"

# ── ARM 1: new branch whose ancestry carries the published literal ──
git checkout -q master && git checkout -q -b branch1
printf 'a\n' > a.txt && git add a.txt && git commit -q -m a
arm 1-new-branch-ancestor PASS push -q origin branch1:refs/heads/branch1

# ── ARM 4b: the case v1 omitted — benign branch off a published literal ──
git checkout -q master && git checkout -q -b ancestor-branch
printf 'unrelated\n' > unrelated.md && git add unrelated.md && git commit -q -m unrelated
arm 4b-published-ancestor PASS push origin ancestor-branch:refs/heads/ancestor-branch

# ── ARM 5b: the guard's actual job — a literal that introduces itself ──
git checkout -q master && git checkout -q -b newlit
printf 'api_key = "%s9e"\n' "$LIT" > more.txt && git add more.txt && git commit -q -m "more"
arm 5b-new-literal BLOCK push origin newlit:refs/heads/newlit

# ── ARM 6: update push, literal only in ancestry ──
git checkout -q published && printf 'second\n' > second.md && git add second.md && git commit -q -m second
arm 6-update-ancestry PASS push -q origin published:refs/heads/published

# ── ARM 7: update push that ADDS a new literal ──
printf 'api_key = "%sa7"\n' "$LIT" > third.txt && git add third.txt && git commit -q -m third
arm 7-update-new-literal BLOCK push origin published:refs/heads/published

# ── algorithm check: what a correctly scoped content arm sees ──
# Per-commit extraction — the shape the FILENAME arm already uses at pre-push:101-103.
count_lit() {
    local out=0 n c
    for c in $(git rev-list "$1" 2>/dev/null); do
        n=$(git diff-tree -p --root --no-commit-id -r --unified=0 "$c" 2>/dev/null \
            | grep -E '^\+' | grep -vE '^\+\+\+' | grep -Eci '[0-9a-f]{32,39}' || true)
        out=$((out + n))
    done
    echo "$out"
}
echo "algorithm check (per-commit diff-tree over the INTRODUCED commits only):"
echo "  master..ancestor-branch : $(count_lit 'master..ancestor-branch') lines -> 0 == PASS"
echo "  master..newlit          : $(count_lit 'master..newlit') lines -> >0 == BLOCK"
[ $FAILED -eq 0 ] && echo "RESULT: all arms as expected" || echo "RESULT: see UNEXPECTED above"
