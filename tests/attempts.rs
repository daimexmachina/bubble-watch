//! The attempt record: a run must leave a trace BEFORE it does any work.
//!
//! On 2026-12-17 the 13:30 run hung on I/O and systemd killed it at `TimeoutStartSec=900`. A killed
//! process writes nothing, so the archive could not say whether the run had failed or never started —
//! and on 2026-12-21 a whole day has no artifact at all, which nothing noticed because nothing
//! recorded an expectation of a run.

use chrono::{TimeZone, Utc};

fn tmp(tag: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "bw-attempts-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// THE DEADLINE INVARIANT, ASSERTED AGAINST THE UNIT FILE RATHER THAN A COPIED CONSTANT.
///
/// The binary promises to finish by `RUN_DEADLINE_SECS` so that a run which is going nowhere exits
/// and names what it was waiting for. If someone raises `TimeoutStartSec` in the unit and not this,
/// the process is killable again and the failure is silent again — the exact hole this closes. So the
/// test parses the deployed unit: raising one side alone fails here.
#[test]
fn the_runs_own_deadline_is_strictly_below_the_units_timeout() {
    let unit = std::fs::read_to_string("deploy/bubble-watch-refresh.service")
        .expect("the refresh unit must be in the repo — the deadline is only meaningful against it");
    let secs: u64 = unit
        .lines()
        .find_map(|l| l.trim().strip_prefix("TimeoutStartSec="))
        .and_then(|v| v.trim().parse().ok())
        .expect("the unit must state TimeoutStartSec; the invariant needs a number to compare");
    let ours = bubble_watch::attempts::RUN_DEADLINE_SECS;
    assert!(
        ours < secs,
        "the binary's whole-run deadline ({ours}s) must be STRICTLY BELOW the unit's \
         TimeoutStartSec ({secs}s): a process that exits on its own deadline can say what hung, a \
         process SIGTERM'd by systemd cannot, and the archive cannot tell failed from never-ran"
    );
    assert!(
        secs - ours >= 60,
        "leave at least a minute between the binary's deadline and the unit's kill ({ours}s vs \
         {secs}s) so the process has time to write its failure line before SIGTERM"
    );
}

/// A start record with no finalization IS the failure record; the next run marks it abandoned rather
/// than deleting it, because the absence is the evidence.
#[test]
fn a_start_record_with_no_finalization_is_abandoned_by_the_next_run() {
    let d = tmp("dangling");
    let day1 = Utc.with_ymd_and_hms(2026, 12, 17, 13, 30, 0).unwrap();
    let (p1, none) = bubble_watch::attempts::begin(&d, "abc1234", day1).unwrap();
    assert!(none.is_empty(), "a first run has nothing to abandon");
    assert!(p1.exists(), "the start record must exist before any work is done");
    let text = std::fs::read_to_string(&p1).unwrap();
    assert!(text.contains("\"finalized\": false"), "{text}");
    assert!(text.contains("deadline_at"), "the promised deadline must be written down: {text}");
    assert!(
        bubble_watch::attempts::dangling(&d).len() == 1,
        "an unfinalized start record is dangling"
    );

    // The run never finalizes. The next day's run begins and must name it.
    let day2 = Utc.with_ymd_and_hms(2026, 12, 18, 13, 30, 0).unwrap();
    let (_p2, abandoned) = bubble_watch::attempts::begin(&d, "def5678", day2).unwrap();
    assert_eq!(abandoned, vec!["2026-12-17".to_string()], "the next run abandons the dangling one");
    let after = std::fs::read_to_string(&p1).unwrap();
    assert!(after.contains("\"outcome\": \"abandoned\""), "{after}");
    assert!(
        bubble_watch::attempts::dangling(&d).len() == 1,
        "only the new run's own record is dangling now"
    );

    // A run that DOES finalize leaves nothing dangling.
    bubble_watch::attempts::finish(&_p2, &["out/x.json".into()], day2).unwrap();
    let done = std::fs::read_to_string(&_p2).unwrap();
    assert!(done.contains("\"finalized\": true"), "{done}");
    assert!(done.contains("\"outcome\": \"published\""), "{done}");
    assert!(
        bubble_watch::attempts::dangling(&d).is_empty(),
        "a finalized run leaves no dangling attempt"
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// Finalizing the same day twice must not erase a dangling earlier day, and re-running on the same
/// date reuses that date's record rather than stacking a second file.
#[test]
fn a_same_day_rerun_reuses_its_own_record_and_does_not_call_itself_abandoned() {
    let d = tmp("same-day");
    let t1 = Utc.with_ymd_and_hms(2026, 12, 17, 13, 30, 0).unwrap();
    let (p1, _) = bubble_watch::attempts::begin(&d, "aaaaaaa", t1).unwrap();
    bubble_watch::attempts::finish(&p1, &[], t1).unwrap();
    let t2 = Utc.with_ymd_and_hms(2026, 12, 17, 15, 0, 0).unwrap();
    let (p2, abandoned) = bubble_watch::attempts::begin(&d, "bbbbbbb", t2).unwrap();
    assert_eq!(p1, p2, "one record per date");
    assert!(abandoned.is_empty(), "a rerun on the same date does not abandon itself");
    let _ = std::fs::remove_dir_all(&d);
}
