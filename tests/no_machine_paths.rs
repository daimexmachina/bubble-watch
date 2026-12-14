//! NOTHING UNDER `scripts/` MAY NAME A PATH THAT ONLY EXISTS ON THIS MACHINE.
//!
//! Written 2026-12-14, after the ledger's fourth rule ("re-runnable, not remembered") certified a
//! probe as the precedent — `scripts/hookprobe.sh` — whose cited command read `LIVE` from an
//! absolute path, wrote its sandbox into another agent's prunable profile cache, and would have
//! printed `RESULT: all arms as expected` about a clone's *empty* hooks directory. Promotion into
//! `scripts/` is not evidence of re-runnability; derivation is.
//!
//! The rule this asserts, in one line: **derive from the checkout the script lives in, or require
//! the argument — never from the caller's cwd, never from `$HOME`, never silently.**
//!
//! v1 blocked two shapes — `/home/` literals and profile-cache workspaces — which is a blocklist of
//! the idioms that had already bitten us, i.e. a guard that stops working at the next idiom. v2
//! blocks the families, and every family has an adversarial fixture under
//! `tests/fixtures/machine_paths/` that must be caught: a detector nobody has aimed at is a comment
//! with syntax.
//!
//! Blocked shapes: (1) absolute `/home/…`; (2) a profile cache as a workspace; (3) the caller's cwd,
//! `$(pwd)` / `` `pwd` ``; (4) a `~/` or `$HOME` default, including `cd ~/…` and `:-${HOME}…`;
//! (5) `$0`-based derivation without `BASH_SOURCE` — under `source`, `$0` is the caller, so the
//! script silently acts on the wrong tree; (6) cwd-relative derivation, `dirname … && pwd`, instead
//! of `rev-parse --show-toplevel`.
//!
//! Scoping decisions, each of which was the difference between a guard and a note:
//!
//! 1. **Tracked files only** (`git ls-files scripts/`). A working-tree scan reds on
//!    `scripts/__pycache__/*.pyc`, which no clone has — a guard that fails on the author's build
//!    residue is measuring the author, not the artefact.
//! 2. **Comment lines are exempt, with the exemption stated**: `reading_queue.py` cites
//!    `/home/daim/workspace/typesafe-lab/` in prose as provenance for a measurement. Documenting
//!    where evidence lives is the opposite of depending on where it lives, and this repo has
//!    already paid for the other reading — the pre-push guard carries an allowlist because
//!    "documenting a defect blocks the next push".
//! 3. **The list may not be empty.** A scan that finds zero files passes vacuously; this test
//!    requires the five scripts it was written about to be present in it. That is the
//!    "green because nothing ran" failure, and it is the one this cycle produced four times.

use std::path::Path;
use std::process::Command;

fn tracked_scripts() -> Vec<String> {
    let root = env!("CARGO_MANIFEST_DIR");
    let out = Command::new("git")
        .args(["-C", root, "ls-files", "scripts/"])
        .output()
        .expect("git must be runnable: this guard reads the index, not the working tree");
    assert!(
        out.status.success(),
        "git ls-files failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

/// True when the line carries no executable path: a `#` comment, or a line inside a Python
/// module/function docstring. A shebang is code — it is the interpreter contract, not prose.
///
/// `reading_queue.py` documents the lab corpus in a module docstring. That is provenance for a
/// measurement, and it is the opposite of depending on where the measurement lives; redding it
/// would make honest documentation the thing to delete. The state machine is deliberately dumb —
/// an odd number of triple quotes toggles — because a full Python parser would be a dependency and
/// this guard only needs to know "prose or not".
fn is_documentation(line: &str, in_docstring: &mut bool) -> bool {
    let t = line.trim_start();
    let trips = line.matches("\"\"\"").count() + line.matches("'''").count();
    if *in_docstring {
        if trips % 2 == 1 {
            *in_docstring = false;
        }
        return true;
    }
    if trips > 0 {
        if trips % 2 == 1 {
            *in_docstring = true;
        }
        return true;
    }
    t.starts_with('#') && !t.starts_with("#!")
}

/// Every path shape that resolves somewhere other than the checkout this file lives in.
fn offenders(line: &str) -> Vec<&'static str> {
    let mut hits = Vec::new();
    if line.contains("/home/") {
        hits.push("/home/ literal");
    }
    if line.contains(".hermes/profiles") {
        hits.push("a profile cache as a workspace");
    }
    if line.contains("$(pwd)") || line.contains("`pwd`") {
        hits.push("the caller's cwd ($(pwd))");
    }
    // A `$HOME` default is only a violation when it is locating a CHECKOUT. A backup destination or
    // a config file in the user's home is legitimately machine-local — `archive-backup.sh` writes to
    // `"${HERMES_HOME:-$HOME/.hermes}/knowledge/…"`, and that line is honest. Flagging it would make
    // the guard's first act the deletion of correct code, which is how guards become allowlists.
    let home_default = line.contains(":-~/")
        || line.contains(":-\"~/")
        || line.contains(":-$HOME")
        || line.contains(":-\"$HOME")
        || line.contains(":-${HOME")
        || line.contains(":-\"${HOME");
    let looks_like_checkout = line.contains("bubble-watch")
        || line.contains("workspace")
        || line.contains("REPO")
        || line.contains("ROOT")
        || line.contains("SRC")
        || line.contains("HERE");
    if (home_default && looks_like_checkout) || line.contains("cd ~/") || line.contains("cd ~ ") {
        hits.push("a $HOME-derived default");
    }
    let derives_dir = line.contains("dirname");
    if derives_dir && line.contains("$0") && !line.contains("BASH_SOURCE") {
        hits.push("$0 under source() — use ${BASH_SOURCE[0]:-$0}");
    }
    // `cd "$(dirname …)" && pwd` is the portable derivation and is CORRECT when it reads
    // BASH_SOURCE: it resolves the script's real directory, not the caller's. It is only a
    // cwd-relative bug when the path it starts from is `$0`.
    if derives_dir
        && line.contains("&& pwd")
        && !line.contains("rev-parse")
        && !line.contains("BASH_SOURCE")
    {
        hits.push("cwd-relative derivation — use rev-parse --show-toplevel");
    }
    hits
}

#[test]
fn no_script_names_a_path_that_only_exists_on_this_machine() {
    let scripts = tracked_scripts();
    assert!(
        scripts.len() >= 5,
        "the scan found {} tracked files under scripts/ — a guard over an empty list certifies \
         nothing. Expected at least five.",
        scripts.len()
    );
    for required in [
        "scripts/redfirst_stress.sh",
        "scripts/hookprobe.sh",
        "scripts/daily-refresh.sh",
        "scripts/serve.sh",
        "scripts/status.sh",
    ] {
        assert!(
            scripts.iter().any(|p| p == required),
            "{required} must be tracked: this guard exists because its cited command was machine-bound"
        );
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found: Vec<String> = Vec::new();
    for rel in &scripts {
        let path = root.join(rel);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue; // binary or unreadable: not a script we can reason about
        };
        let mut in_docstring = false;
        for (n, line) in text.lines().enumerate() {
            if is_documentation(line, &mut in_docstring) {
                continue;
            }
            for what in offenders(line) {
                found.push(format!("{rel}:{}: {what}\n    {}", n + 1, line.trim()));
            }
        }
    }

    assert!(
        found.is_empty(),
        "{} machine-bound line(s) under scripts/ — a verifier's clone would run against this \
         machine, or crash. Derive from the checkout (`git -C \"$(dirname \"$0\")/..\" rev-parse \
         --show-toplevel`) or REQUIRE the argument; never silently default:\n\n{}",
        found.len(),
        found.join("\n")
    );
}

/// One adversarial fixture per blocked shape, and the legitimate forms. A detector that has only
/// been run against clean input certifies the fix it was written beside, not the defect it names.
#[test]
fn every_blocked_shape_has_a_fixture_and_is_caught() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/machine_paths");
    let cases: [(&str, &str); 5] = [
        ("pwd_default.sh", "the caller's cwd ($(pwd))"),
        ("tilde_cd.sh", "a $HOME-derived default"),
        ("home_default.sh", "a $HOME-derived default"),
        ("sourced_dollar0.sh", "$0 under source() — use ${BASH_SOURCE[0]:-$0}"),
        (
            "cwd_relative.sh",
            "cwd-relative derivation — use rev-parse --show-toplevel",
        ),
    ];
    // The sixth shape — an absolute `/home/…` literal — is asserted inline in
    // `the_guard_itself_would_catch_the_line_that_bit_the_precedent`, deliberately NOT as a fixture
    // file: shipping one would put a `/home/<user>/…` line in the repo, and the pre-push content arm
    // exists to stop exactly that. A guard's own test data is not an exemption from the guard.
    for (file, expected) in cases {
        let text = std::fs::read_to_string(root.join(file))
            .unwrap_or_else(|e| panic!("fixture tests/fixtures/machine_paths/{file}: {e}"));
        let mut in_docstring = false;
        let mut hits: Vec<&'static str> = Vec::new();
        for line in text.lines() {
            if is_documentation(line, &mut in_docstring) {
                continue;
            }
            hits.extend(offenders(line));
        }
        assert!(
            hits.contains(&expected),
            "fixture {file} must be caught as \"{expected}\"; it produced {hits:?}"
        );
    }

    // The legitimate forms must stay clean, or the fix is indistinguishable from the defect.
    for good in [
        r#"REPO="${REPO:-$(git -C "$(dirname "${BASH_SOURCE[0]:-$0}")/.." rev-parse --show-toplevel 2>/dev/null)}""#,
        r#"REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)""#,
        r#"DEST_DIR="${HERMES_HOME:-$HOME/.hermes}/knowledge/obsidian_vault""#,
        r#"S="$(mktemp -d "${TMPDIR:-/tmp}/hookprobe.XXXXXX")""#,
    ] {
        assert!(
            offenders(good).is_empty(),
            "this form is correct and must pass: {good}\n  produced {:?}",
            offenders(good)
        );
    }
}

#[test]
fn the_guard_itself_would_catch_the_line_that_bit_the_precedent() {
    // The defect, as a value: if this test passes while the one above passes, the detector is
    // measuring the fix rather than the defect. Asserted directly, because a detector that has
    // only ever been run against clean input is the "margin-left" mistake with a different noun.
    assert_eq!(
        offenders(r#"LIVE=/home/daim/.hermes/scripts/git-hooks"#),
        vec!["/home/ literal"],
        "a hard-coded hooks directory must be caught"
    );
    assert_eq!(
        offenders(r#"S="$HOME/.hermes/profiles/architect/cache/scratch/hookprobe2""#),
        vec!["a profile cache as a workspace"],
        "a sandbox in another agent's prunable cache must be caught"
    );
    assert!(
        offenders(r#"S="$(mktemp -d "${TMPDIR:-/tmp}/hookprobe.XXXXXX")""#).is_empty(),
        "a mktemp sandbox is the fix, not a violation"
    );
    // v2 tightened this: `$0` is the caller under `source`, so the derived form must read
    // BASH_SOURCE. The old spelling is now itself a defect, and asserting that keeps the guard from
    // being quietly relaxed back to what it used to accept.
    assert!(
        offenders(r#"REPO="$(git -C "$(dirname "${BASH_SOURCE[0]:-$0}")/.." rev-parse --show-toplevel)""#)
            .is_empty(),
        "deriving from the checkout, read through BASH_SOURCE, is the fix"
    );
    assert_eq!(
        offenders(r#"REPO="$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)""#),
        vec!["$0 under source() — use ${BASH_SOURCE[0]:-$0}"],
        "the same line reading $0 is a defect: sourced, it derives the caller's tree"
    );
}
