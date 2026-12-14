//! Bake the source tree's fingerprint into the binary at compile time.
//!
//! WHY. `scripts/falsify.sh` mutates a source file, runs `cargo test --release`
//! (which builds the BINARY target too), then restores and hash-verifies the
//! SOURCE. The restore is proved; the BINARY is not, and it is left built from the
//! mutated source. `scripts/daily-refresh.sh` rebuilt only when the binary was
//! MISSING, so the next timer run would have executed that binary and RECORDED its
//! numbers into `data/history/runs.jsonl` — a falsified measurement in the archive,
//! with a clean tree and `--verify` passing.
//!
//! THAT IS THE HAZARD IN THE PAST TENSE. This file exists because the guard no
//! longer behaves that way: `scripts/daily-refresh.sh` rebuilds whenever
//! `artifact-check` fails, not only when the binary is missing, and REFUSES with
//! exit 5 when the binary still cannot be made to account for the tree — so the
//! mutant is never run and no falsified row is ever recorded.
//!
//! This script is the only place the *build* can know what it was built from, so
//! the digest goes in here and `src/build_id.rs` compares it against the tree at
//! run time.
//!
//! The walk and the hash live in `src/build_fingerprint.rs`, included verbatim from
//! there so the build-time and run-time fingerprints cannot drift apart. The file
//! is pure std; it has no crate dependencies, which is what makes it includable in
//! a build script.

// NOTE: no `use std::path::...` here. The included file imports exactly what it needs, and a
// second import of the same type in the same module is E0252. `PathBuf` below comes from it.

include!("src/build_fingerprint.rs");

fn main() {
    let root =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));

    // Re-run this script when any tracked FILE changes, and when any DIRECTORY in
    // the walk changes (a directory's mtime moves when a file is added or removed).
    // Emitting only the files would miss a newly added source file: cargo would
    // compile it, and the fingerprint would not know it exists.
    for f in tracked_files(&root).unwrap_or_default() {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    for d in tracked_dirs(&root).unwrap_or_default() {
        println!("cargo:rerun-if-changed={}", d.display());
    }
    // A change to this script changes what the binary claims about itself.
    println!("cargo:rerun-if-changed=build.rs");

    // THE COMMIT, baked in beside the fingerprint. `build_id` already answers "was this binary built
    // from the tree on disk?"; that is a different question from "which revision is this?", and an
    // artefact that cannot name its revision cannot be compared with one emitted a week earlier.
    // Read from git at build time, with `-dirty` when the tree was modified, because a binary built
    // from uncommitted work is not any commit and must not claim to be one.
    let commit = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());
    let dirty = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["status", "--porcelain", "--untracked-files=no"])
        .output()
        .ok()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false);
    let commit = match commit {
        Some(c) => c,
        None => {
            println!("cargo:rustc-env=BW_COMMIT=unknown");
            println!("cargo:rustc-env=BW_DIRTY=1");
            println!("cargo:rerun-if-changed=.git/HEAD");
            return;
        }
    };
    println!("cargo:rustc-env=BW_COMMIT={commit}");
    println!("cargo:rustc-env=BW_DIRTY={}", if dirty { "1" } else { "0" });
    println!("cargo:rerun-if-changed=.git/HEAD");

    match fingerprint_with_count(&root) {
        Ok((digest, files)) => {
            println!("cargo:rustc-env=BUBBLE_WATCH_SOURCE_DIGEST={}", digest);
            // The count travels with the binary so a mismatch report can say how
            // much of the tree it read rather than only that it differed.
            println!("cargo:rustc-env=BUBBLE_WATCH_SOURCE_FILES={}", files);
        }
        Err(e) => {
            // NO SILENT FALLBACK. An empty digest means "this binary cannot account
            // for its source", which `build_id::Status` treats as UNKNOWN and
            // refuses to record from — deliberately not as "matches".
            println!(
                "cargo:warning=bubble-watch: the source tree could not be fingerprinted ({e}); \
                 the binary will refuse to record a measurement until it is rebuilt from a \
                 complete checkout"
            );
            println!("cargo:rustc-env=BUBBLE_WATCH_SOURCE_DIGEST=");
            println!("cargo:rustc-env=BUBBLE_WATCH_SOURCE_FILES=0");
        }
    }
}
