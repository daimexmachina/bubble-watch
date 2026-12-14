//! THE BUILD BLOCK: which code produced this number, and what it read to produce it.
//!
//! The question this answers was asked in the plainest possible way and the artefact could not
//! answer it: two runs of the same archive, same binary, gave the same composite — and neither
//! `probe.json` nor the page said WHICH binary, and nothing said whether the cache they consulted
//! was the same cache. Cache state alone is worth ~1.0 point on the composite (42.90 at 100%
//! coverage vs 43.92 at 93.8% on one measured pair), which is 12% of the width of the band this
//! instrument calls its own accuracy. A number whose provenance is "this machine, sometime" is not
//! auditable, so four facts now travel with every emitted pair:
//!
//!   * `commit`         — the source revision the binary was compiled from, baked in at build time
//!   * `binary_sha256`  — the bytes that executed
//!   * `cache_dir`      — where payloads were read from, or `none`
//!   * `cache_digest`   — a CONTENT hash over the payloads actually read this run
//!
//! WHY THE DIGEST IS NOT A STAT OF THE CACHE DIRECTORY. A directory hash is stable when the
//! directory is untouched, so it would pass the "two runs agree" test while telling a verifier
//! nothing about what the run looked at — and it would change when an unrelated file is written.
//! This is instead `sha256( sort("url sha256 len" for every payload the fetcher returned) )`,
//! recorded at the HTTP boundary, on a CACHE HIT as well as on a fetch. A cache hit therefore
//! contributes the hash of the bytes it served, which is what makes the doctoring test meaningful:
//! edit one cached body and the digest changes without any file metadata changing.
//!
//! `cache_payloads` is carried beside the digest for one reason: the digest of an empty list is a
//! valid hash (of nothing), and "no payloads read" must be distinguishable from "the digest
//! computation broke". A count of 0 is a fact; an empty string is a bug.

// no imports needed: the recorder is thread-local

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildInfo {
    /// The commit the binary was compiled from, bare — no `-dirty` suffix. A suffix on the commit is
    /// a quantity nobody can parse: `990a771-dirty` names a revision PLUS an unknown amount of
    /// uncommitted work, so it resolves to no source that exists in the repo. Split, the pair is
    /// honest and machine-readable: a commit and a boolean.
    pub commit: String,
    /// True when the working tree had uncommitted changes to tracked files at build time. A run
    /// stamped `dirty` may be evidence, but it cannot be a release: it cannot be rebuilt from any
    /// commit.
    pub dirty: bool,
    /// sha256 of the executable that produced the run.
    pub binary_sha256: String,
    /// Where payloads were read from this run, or `none` for a network-only or offline-miss run.
    pub cache_dir: String,
    /// Content hash over the payloads actually read, sorted; see the module comment.
    pub cache_digest: String,
    /// How many payloads the digest covers. 0 means nothing was read — not that hashing failed.
    pub cache_payloads: usize,
}

#[derive(Clone, Debug)]
pub struct PayloadRead {
    pub url: String,
    pub sha256: String,
    pub len: usize,
    /// The cache file the bytes came from, when they came from one. Carried so a verifier can
    /// reconstruct exactly the payload set a run consumed — copying that set into a scratch cache
    /// and editing one body is the doctoring arm, and it needs the file, not just its hash.
    pub path: Option<String>,
}

// THREAD-LOCAL, not process-global. The first version used a `Mutex` and the two-run test failed with
// 552 payloads against 520 on the same archive — not a fetch nondeterminism, a collision: cargo runs
// test functions in parallel threads and each pipeline appended to the same list. A payload list is a
// property of ONE run, and a run happens on one thread, so the type says so.
thread_local! {
    static READS: std::cell::RefCell<Vec<PayloadRead>> = std::cell::RefCell::new(Vec::new());
}

/// Called from the HTTP boundary for every payload the run actually obtains — on a cache hit with
/// the bytes the cache served, and on a successful fetch with the bytes that arrived.
pub fn record_payload(url_redacted: &str, bytes: &[u8], path: Option<&std::path::Path>) {
    let entry = PayloadRead {
        url: url_redacted.to_string(),
        sha256: crate::sha256::hex(bytes),
        len: bytes.len(),
        path: path.map(|p| p.display().to_string()),
    };
    READS.with(|v| v.borrow_mut().push(entry));
}

/// Clear the recorder between runs in one process. A pipeline in `main` runs `collect` once, so this
/// exists for tests and for a future second run; without it two pipelines in one process would share
/// a payload list and the second digest would describe both runs.
pub fn reset() {
    READS.with(|v| v.borrow_mut().clear());
}

pub fn payloads() -> Vec<PayloadRead> {
    READS.with(|v| v.borrow().clone())
}

/// `sha256` over the sorted `url sha256 len` lines. Sorting makes the value independent of the
/// order channels happened to fetch in; the URL is part of each line so two payloads cannot be
/// swapped between endpoints without changing the digest.
pub fn cache_digest(payloads: &[PayloadRead]) -> String {
    let mut lines: Vec<String> = payloads
        .iter()
        .map(|p| format!("{} {} {}", p.url, p.sha256, p.len))
        .collect();
    lines.sort();
    crate::sha256::hex(lines.join("\n").as_bytes())
}

pub fn collect(cache_dir: Option<&std::path::Path>) -> BuildInfo {
    let payloads = payloads();
    let (commit, dirty) = build_stamp();
    BuildInfo {
        commit,
        dirty,
        binary_sha256: std::env::current_exe()
            .ok()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| crate::sha256::hex(&b))
            .unwrap_or_else(|| "unreadable".to_string()),
        cache_dir: cache_dir
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "none".to_string()),
        cache_digest: cache_digest(&payloads),
        cache_payloads: payloads.len(),
    }
}

/// The build stamp, baked in by `build.rs` as `BW_COMMIT` / `BW_DIRTY`.
///
/// `dirty` is read from the constant rather than from git at run time on purpose: it describes the
/// tree the binary was COMPILED from. Recomputing it at run time would say "clean" the moment someone
/// committed, about a binary that still contains the uncommitted work — which is the falsification
/// hazard `build_id` exists for, one layer over.
fn build_stamp() -> (String, bool) {
    let commit = option_env!("BW_COMMIT").unwrap_or("unknown").to_string();
    let dirty = matches!(option_env!("BW_DIRTY"), Some("1"));
    (commit, dirty)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(url: &str, body: &str) -> PayloadRead {
        PayloadRead {
            url: url.to_string(),
            sha256: crate::sha256::hex(body.as_bytes()),
            len: body.len(),
            path: None,
        }
    }

    #[test]
    fn the_digest_does_not_depend_on_fetch_order() {
        let a = [read("https://x/1", "one"), read("https://y/2", "two")];
        let mut b = a.clone();
        b.reverse();
        assert_eq!(
            cache_digest(&a),
            cache_digest(&b),
            "two runs that read the same payloads in a different order must agree"
        );
    }

    #[test]
    fn doctoring_one_payload_changes_the_digest() {
        let honest = [read("https://x/1", "one"), read("https://y/2", "two")];
        let doctored = [read("https://x/1", "one"), read("https://y/2", "two ")];
        assert_ne!(
            cache_digest(&honest),
            cache_digest(&doctored),
            "one edited body must change the digest even when the file's size and mtime do not"
        );
    }

    #[test]
    fn an_empty_run_is_a_count_of_zero_not_a_broken_hash() {
        assert_eq!(cache_digest(&[]), crate::sha256::hex(b""));
        assert_eq!(collect(None).cache_payloads, 0);
        assert_eq!(collect(None).cache_dir, "none");
    }
}
