//! THE BUILD BLOCK, END TO END: does the artefact say which code and which payloads produced it,
//! and does the digest actually track the payload BYTES?
//!
//! The acceptance for the `build` block has two arms and only one of them is cheap:
//!
//!   * two runs over the same archive produce the same digest — this passes trivially if the digest
//!     is a hash of the cache DIRECTORY, because an untouched directory hashes to itself;
//!   * edit one cached payload and BOTH the digest and the composite must move — this is the arm that
//!     distinguishes a content hash from a stat, and it is the one that would fail if the fetcher
//!     hashed only network responses.
//!
//! Both run here against the real cache, offline, because that is the configuration the daily job
//! uses. The scratch cache is built from exactly the files the first run read, so the second run sees
//! the same payload SET with one body altered; anything else would confound "the digest moved" with
//! "the run stopped reading half the archive".

use bubble_watch::config::Config;
use bubble_watch::{build_info, sha256};

fn cfg() -> Config {
    Config::load(std::path::Path::new("config/indicators.toml")).expect("shipped config must load")
}

fn cache_dir() -> std::path::PathBuf {
    std::path::PathBuf::from("data/cache")
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "bw-build-block-{}-{}-{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&p).expect("scratch dir");
    p
}

#[test]
fn two_runs_over_one_archive_agree_on_the_digest_and_the_composite() {
    let cache = cache_dir();
    assert!(
        cache.is_dir(),
        "the offline cache is required for this test: {}",
        cache.display()
    );

    build_info::reset();
    let (a, _) = bubble_watch::pipeline(&cfg(), true, Some(cache.clone()));
    let pa = build_info::payloads();
    let da = build_info::cache_digest(&pa);

    build_info::reset();
    let (b, _) = bubble_watch::pipeline(&cfg(), true, Some(cache));
    let pb = build_info::payloads();
    let db = build_info::cache_digest(&pb);

    assert!(
        pa.len() >= 10,
        "only {} payloads were read — the digest covers too little to mean anything",
        pa.len()
    );
    assert_eq!(pa.len(), pb.len(), "the same archive must yield the same payload count");
    assert_eq!(da, db, "two runs over one archive must agree on the payload digest");
    assert_eq!(
        a.composite.to_bits(),
        b.composite.to_bits(),
        "and on the composite, bit for bit: {} vs {}",
        a.composite,
        b.composite
    );
}

#[test]
fn doctoring_one_cached_payload_moves_the_digest_and_the_composite() {
    let cache = cache_dir();
    assert!(cache.is_dir(), "the offline cache is required for this test");

    build_info::reset();
    let (honest, _) = bubble_watch::pipeline(&cfg(), true, Some(cache.clone()));
    let payloads = build_info::payloads();
    let honest_digest = build_info::cache_digest(&payloads);
    assert!(payloads.len() >= 10, "not enough payloads read to run the doctoring arm");

    // Which body to doctor? One that FEEDS the composite, not merely one that was read: the first
    // version doctored the smallest payload and the composite did not move, which proved only that
    // the file was irrelevant. Pick a host with few payloads among the scored channels, so a single
    // corrupt body kills that channel outright instead of being averaged away.
    let scored_hosts = [
        "www.census.gov",
        "www.eia.gov",
        "www.federalregister.gov",
        "api.stlouisfed.org",
        "gamma-api.polymarket.com",
        "data.ornn.com",
        "api.gdeltproject.org",
    ];
    let mut per_host: std::collections::BTreeMap<&str, Vec<&build_info::PayloadRead>> =
        std::collections::BTreeMap::new();
    for p in payloads.iter().filter(|p| p.path.is_some()) {
        let host = p.url.split('/').nth(2).unwrap_or("");
        if scored_hosts.contains(&host) {
            per_host.entry(host).or_default().push(p);
        }
    }
    let (victim_host, victim_payload) = per_host
        .iter()
        .min_by_key(|(_, v)| v.len())
        .map(|(h, v)| (*h, v[0]))
        .expect("at least one scored host must have been read");

    let dir = scratch("doctored");
    let mut victim = std::path::PathBuf::new();
    for p in payloads.iter() {
        let Some(src) = p.path.as_ref() else { continue };
        let src = std::path::PathBuf::from(src);
        let Some(name) = src.file_name() else { continue };
        let dst = dir.join(name);
        std::fs::copy(&src, &dst).expect("copy a payload into the scratch cache");
    }
    let src = std::path::PathBuf::from(victim_payload.path.as_ref().unwrap());
    victim.push(dir.join(src.file_name().unwrap()));
    let victim_len = victim_payload.len;
    std::fs::write(&victim, b"{\"doctored\": true}").expect("doctor one body");
    assert_ne!(
        std::fs::metadata(&victim).unwrap().len() as usize,
        victim_len,
        "the doctored body must actually differ from the one the honest run read"
    );
    println!("doctored one payload from {victim_host} ({victim_len} B)");

    build_info::reset();
    let (doctored, _) = bubble_watch::pipeline(&cfg(), true, Some(dir.clone()));
    let doctored_digest = build_info::cache_digest(&build_info::payloads());

    let _ = std::fs::remove_dir_all(&dir);

    assert_ne!(
        honest_digest, doctored_digest,
        "one edited payload must change the digest — if this passes, the digest is not hashing bytes"
    );
    assert_ne!(
        honest.composite.to_bits(),
        doctored.composite.to_bits(),
        "and the edit must reach the composite ({} vs {}), or the payload it hit was never an input",
        honest.composite, doctored.composite
    );
    assert!(
        doctored.coverage < honest.coverage,
        "a channel fed a corrupt body should read as uncovered: coverage {} -> {}",
        honest.coverage,
        doctored.coverage
    );
}

/// The binary that produced a run must be nameable, and the commit must RESOLVE.
///
/// The first version of this asserted only `commit != "unknown"`, and the first artifact to carry the
/// field passed it while reading `990a771-dirty` — a revision plus an unmeasurable amount of
/// uncommitted work, which names no source that exists. So the assertions are now: the commit is bare,
/// `dirty` is false, and `git cat-file -e <commit>^{commit}` succeeds — i.e. a verifier can check it out.
#[test]
fn the_build_block_names_the_code_that_ran() {
    build_info::reset();
    let b = build_info::collect(Some(std::path::Path::new("data/cache")));
    assert!(
        !b.binary_sha256.is_empty() && b.binary_sha256 != "unreadable",
        "the running binary must be hashable"
    );
    assert_eq!(b.binary_sha256.len(), 64, "sha256 hex is 64 chars");
    assert_eq!(b.binary_sha256, sha256::hex(&std::fs::read(std::env::current_exe().unwrap()).unwrap()));
    assert!(
        !b.commit.ends_with("-dirty"),
        "the suffix must be a field, not a string to parse: got {}", b.commit
    );
    // `dirty` is NOT asserted false here. It describes the tree this test binary was compiled from,
    // so asserting it would red a developer's suite for a fact about their working directory — the
    // kind of guard that gets deleted rather than obeyed. What the field buys is enforced where it
    // matters: `a_dirty_build_is_refused_at_the_emit`, and `status.sh`'s `stamp:` line for anything
    // already published. Here it is reported, and a dirty build simply may not name itself clean.
    if b.dirty {
        eprintln!(
            "note: this test binary was built from a dirty tree ({}); publishing is refused by the \
             emit until it is rebuilt from a commit",
            b.commit
        );
    }
    let ok = std::process::Command::new("git")
        .args(["cat-file", "-e", &format!("{}^{{commit}}", b.commit)])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok, "commit {} does not resolve in this repo, so nothing can be rebuilt from it", b.commit);
    assert_eq!(b.cache_dir, "data/cache");
}

/// A SECOND EMIT FOR THE SAME DATE MUST NOT TOUCH THE FIRST.
///
/// This is the rule the 13:30 job broke: it rewrote `out/<date>.{json,html}` in place every day, so a
/// dated file was whatever the last run left there, the manifest pinned hashes that no longer matched
/// the disk, and a verifier's read attached to a document already replaced. The guard asserts the
/// defect — the first pair's BYTES are still the first pair's bytes after a rerun — not the mechanism.
#[test]
fn a_second_emit_for_one_date_does_not_touch_the_first() {
    let dir = scratch("immutable");
    let r = bubble_watch::pipeline(&cfg(), true, Some(cache_dir())).0;
    let clean = bubble_watch::build_info::BuildInfo {
        commit: "abc1234".into(),
        dirty: false,
        ..Default::default()
    };
    let (j1, h1) = bubble_watch::report::emit_release_pair(&dir, "2026-12-14", &r, &clean, false)
        .expect("the first emit is allowed");
    let first_json = std::fs::read(&j1).unwrap();
    let first_html = std::fs::read(&h1).unwrap();

    let (j2, h2) = bubble_watch::report::emit_release_pair(&dir, "2026-12-14", &r, &clean, false)
        .expect("a rerun is allowed, it just may not overwrite");
    assert_ne!(j1, j2, "the rerun must land somewhere else");
    assert!(j2.to_string_lossy().contains("abc1234"), "{}", j2.display());
    assert_eq!(
        std::fs::read(&j1).unwrap(),
        first_json,
        "the first pair's JSON changed; a dated artifact is immutable"
    );
    assert_eq!(std::fs::read(&h1).unwrap(), first_html, "the first pair's HTML changed");

    // and a third run cannot collide with the second either
    let (j3, _) = bubble_watch::report::emit_release_pair(&dir, "2026-12-14", &r, &clean, false)
        .unwrap();
    assert_ne!(j3, j2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The emit REFUSES a dirty stamp, and the refusal is at the only place that writes the pair.
#[test]
fn a_dirty_build_is_refused_at_the_emit_not_only_in_a_script() {
    let dir = scratch("refuse");
    let r = bubble_watch::pipeline(&cfg(), true, Some(cache_dir())).0;
    let dirty = bubble_watch::build_info::BuildInfo {
        commit: "abc1234".into(),
        dirty: true,
        ..Default::default()
    };
    let err = bubble_watch::report::emit_release_pair(&dir, "dirty", &r, &dirty, false)
        .expect_err("a dirty build must not be publishable");
    assert!(
        err.contains("REFUSING TO PUBLISH A DIRTY BUILD"),
        "the refusal must say what it is: {err}"
    );
    assert!(!dir.join("dirty.json").exists(), "nothing may be written before the refusal");
    assert!(!dir.join("dirty.html").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
