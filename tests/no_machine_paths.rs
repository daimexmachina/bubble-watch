//! NOTHING UNDER `scripts/` MAY NAME A PATH THAT ONLY EXISTS ON THIS MACHINE.
//!
//! Written 2026-12-14, after the ledger's fourth rule ("re-runnable, not remembered") certified a
//! probe as the precedent — `scripts/hookprobe.sh` — whose cited command read `LIVE` from an
//! absolute path, wrote its sandbox into another agent's prunable profile cache, and would have
//! printed `RESULT: all arms as expected` about a clone's *empty* hooks directory. Promotion into
//! `scripts/` is not evidence of re-runnability; derivation is.
//!
//! The rule this asserts, in one line: **derive from the checkout, or require the argument — never
//! silently default to a path that exists only here.** A script that travels names its own repo via
//! `git -C "$(dirname "$0")/.." rev-parse --show-toplevel`, and its sandboxes via `mktemp -d`.
//!
//! Three scoping decisions, each of which was the difference between a guard and a note:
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

/// Paths that only resolve on the machine that wrote the file.
fn offenders(line: &str) -> Vec<&'static str> {
    let mut hits = Vec::new();
    if line.contains("/home/") {
        hits.push("/home/ literal");
    }
    if line.contains("$HOME/.hermes/profiles") || line.contains("~/.hermes/profiles") {
        hits.push("a profile cache as a workspace");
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
    assert!(
        offenders(r#"REPO="$(git -C "$(dirname "$0")/.." rev-parse --show-toplevel)""#).is_empty(),
        "deriving from the checkout is the fix, not a violation"
    );
}
