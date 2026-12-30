//! Start records: what a run leaves behind BEFORE it does any work.
//!
//! WHY THIS EXISTS. On 2026-12-17 the 13:30 job was killed by systemd at `TimeoutStartSec=900`
//! after 15 minutes with 1.3 s of CPU and no output: it hung on I/O. A killed process writes
//! nothing, so the archive could not tell *this run failed* from *this run never happened* — the
//! two look identical (twelve days earlier, 2026-12-21 has no artifact at all for exactly that
//! reason, and no guard noticed because nothing recorded an expectation of a run).
//!
//! So a run writes a start record first, with the deadline it promised to finish by, and marks it
//! finalized only when the pair is published. A start record with no finalization IS the failure
//! record. The next successful run finalizes any dangling one as abandoned, naming its date — so a
//! failure is recorded without a wrapper script and without `ExecStartPost`.

use chrono::{DateTime, Utc};
use std::io;
use std::path::{Path, PathBuf};

/// The whole-run deadline the binary promises, in seconds.
///
/// MUST stay strictly below the unit's `TimeoutStartSec` (deploy/bubble-watch-refresh.service,
/// currently 900). A process that exits on its own deadline can say WHAT it was waiting for; a
/// process SIGTERM'd by systemd cannot. The invariant is asserted by a test that parses the unit
/// file, so raising the unit's timeout without raising this fails the suite instead of passing
/// quietly.
pub const RUN_DEADLINE_SECS: u64 = 780;

pub fn dir(history_dir: &Path) -> PathBuf {
    history_dir.join("attempts")
}

/// Write (or overwrite) today's start record. Returns the path and the dates of any DANGLING
/// records — previous runs that wrote a start record and never finalized it — which this call
/// finalizes as abandoned.
pub fn begin(
    history_dir: &Path,
    commit: &str,
    now: DateTime<Utc>,
) -> io::Result<(PathBuf, Vec<String>)> {
    let d = dir(history_dir);
    std::fs::create_dir_all(&d)?;
    let date = now.format("%Y-%m-%d").to_string();
    let mut abandoned = Vec::new();
    for e in std::fs::read_dir(&d)?.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let done = v.get("finalized").and_then(|f| f.as_bool()).unwrap_or(false);
        let this_date = v.get("date").and_then(|s| s.as_str()).unwrap_or("").to_string();
        if done || this_date == date {
            continue;
        }
        // A previous run's record with no finalization: it never finished. Mark it here rather
        // than deleting it, because the absence is the evidence.
        v["finalized"] = serde_json::json!(true);
        v["outcome"] = serde_json::json!("abandoned");
        v["abandoned_by_run"] = serde_json::json!(date);
        v["note"] = serde_json::json!(
            "no finalization was ever written: the process that started this attempt did not finish \
             it. Recorded by the next run rather than inferred from a missing artifact."
        );
        std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap_or_default())?;
        abandoned.push(this_date);
    }

    let path = d.join(format!("{date}.json"));
    let rec = serde_json::json!({
        "date": date,
        "commit": commit,
        "started_at": now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "deadline_at": (now + chrono::Duration::seconds(RUN_DEADLINE_SECS as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "deadline_secs": RUN_DEADLINE_SECS,
        "finalized": false,
    });
    std::fs::write(&path, serde_json::to_string_pretty(&rec).unwrap_or_default())?;
    Ok((path, abandoned))
}

/// Mark the attempt finalized, naming what it published.
pub fn finish(path: &Path, published: &[String], now: DateTime<Utc>) -> io::Result<()> {
    let text = std::fs::read_to_string(path)?;
    let mut v: serde_json::Value = serde_json::from_str(&text)?;
    v["finalized"] = serde_json::json!(true);
    v["outcome"] = serde_json::json!("published");
    v["finished_at"] = serde_json::json!(now.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
    v["published"] = serde_json::json!(published);
    std::fs::write(path, serde_json::to_string_pretty(&v).unwrap_or_default())
}

/// Dangling attempts: start records with no finalization, as (date, started_at, deadline_at).
pub fn dangling(history_dir: &Path) -> Vec<(String, String, String)> {
    let d = dir(history_dir);
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&d) else { return out };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let done = v.get("finalized").and_then(|f| f.as_bool()).unwrap_or(false);
        if !done {
            out.push((
                v.get("date").and_then(|s| s.as_str()).unwrap_or("?").to_string(),
                v.get("started_at").and_then(|s| s.as_str()).unwrap_or("?").to_string(),
                v.get("deadline_at").and_then(|s| s.as_str()).unwrap_or("?").to_string(),
            ));
        }
    }
    out.sort();
    out
}
