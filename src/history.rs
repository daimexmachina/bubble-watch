//! Run history and direction of travel.
//!
//! Why this module exists: the tool's own credit rationale says the informative
//! signal is the DIRECTION OF TRAVEL, not the level. A point-in-time scorer
//! cannot see direction, because nothing persists between runs.
//!
//! Three rules govern everything here.
//!
//! 1. **The trend never enters the composite.** It is derived FROM the composite,
//!    so scoring it inside the composite would make the score partly a function
//!    of its own past. Adding it as an indicator would also silently change a
//!    published, audited number. `report::build` is required to produce a
//!    byte-identical composite with or without history, and a test asserts it.
//!
//! 2. **Comparing runs of unequal coverage is invalid, so it is refused.** The
//!    composite is renormalized over available weight (see `score.rs`), so a run
//!    at 100% coverage and one at 62% are not on the same scale; their
//!    difference is partly an artefact of which sources answered. Unless a
//!    baseline exists within the configured coverage tolerance, NO delta is
//!    reported and the reason is printed instead. There is deliberately no
//!    "use the previous run anyway" fallback — that would manufacture a
//!    directional claim out of a definitional difference.
//!
//! 3. **A delta is never shown without its elapsed time.** A +4 change over 3
//!    days and a +4 change over 400 days are different facts.
//!
//! The archive is append-only, so nothing is ever destroyed; the *series* used
//! for display keeps at most one point per calendar date, so re-running the tool
//! three times in an afternoon cannot masquerade as three days of history.

use crate::config::TrendCfg;
use crate::model::{
    Direction, IndicatorReading, IndicatorTrend, Reading, Trend, TrendDelta, TrendPoint,
};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Default archive location, relative to the working directory.
pub const DEFAULT_HISTORY_DIR: &str = "data/history";
pub const ARCHIVE_FILE: &str = "runs.jsonl";

pub fn archive_path(dir: &Path) -> PathBuf {
    dir.join(ARCHIVE_FILE)
}

/// Where per-run report pages are archived, so the site can link to the full
/// report for any past day rather than only the newest one.
pub fn reports_dir(dir: &Path) -> PathBuf {
    dir.join("reports")
}

/// Persist one run's rendered report page. Called when a run is recorded, so
/// that every archived date has a page behind it and the dashboard never links
/// to a file that does not exist.
pub fn save_report_html(dir: &Path, date: &str, html: &str) -> Result<PathBuf, String> {
    let rd = reports_dir(dir);
    std::fs::create_dir_all(&rd).map_err(|e| format!("cannot create {}: {}", rd.display(), e))?;
    let path = rd.join(format!("{}.html", date));
    std::fs::write(&path, html).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(path)
}

/// Reduce a report's current state to the record that gets archived.
///
/// Unavailable indicators are simply absent from `stresses` — never written as
/// 0.0. Zero is a legitimate stress reading, so defaulting a gap to zero would
/// corrupt the series in a way that looks like real data.
pub fn point_from(
    readings: &[IndicatorReading],
    composite: f64,
    coverage: f64,
    phase: &str,
    generated_at: &str,
    methodology_version: &str,
    sub_scores: &[crate::score::SubScore],
) -> TrendPoint {
    let mut stresses = BTreeMap::new();
    for r in readings {
        if r.weight <= 0.0 {
            continue; // declared blind spot, never scored
        }
        if let Reading::Scored { stress, .. } = &r.reading {
            stresses.insert(r.id.clone(), *stress);
        }
    }
    TrendPoint {
        date: date_of(generated_at),
        generated_at: generated_at.to_string(),
        composite,
        coverage,
        phase: phase.to_string(),
        methodology_version: methodology_version.to_string(),
        stresses,
        // THE DIALS, ARCHIVED FROM THE DAY THEY BECAME THE HEADLINE. No backfill: see TrendPoint.
        sub_scores: sub_scores
            .iter()
            .filter_map(|s| s.score.map(|v| (s.key.clone(), v)))
            .collect(),
    }
}

/// Methodology version of an archived point, treating a missing field as "1.0"
/// so an archive written before the field existed is still classifiable rather
/// than silently unusable.
pub fn methodology_of(p: &TrendPoint) -> &str {
    if p.methodology_version.is_empty() {
        "1.0"
    } else {
        &p.methodology_version
    }
}

/// Extract the YYYY-MM-DD date from an ISO-8601 timestamp, defensively: any
/// string that does not start with a plausible date falls back to the whole
/// string, so a malformed timestamp degrades rather than panics.
pub fn date_of(timestamp: &str) -> String {
    let head = timestamp.split('T').next().unwrap_or(timestamp);
    if head.len() == 10 && head.as_bytes()[4] == b'-' && head.as_bytes()[7] == b'-' {
        head.to_string()
    } else {
        head.to_string()
    }
}

/// Parse one JSONL line into a point, returning a warning string on failure.
fn parse_line(idx: usize, line: &str) -> Result<TrendPoint, String> {
    serde_json::from_str::<TrendPoint>(line).map_err(|e| {
        format!(
            "archive line {} is malformed and was skipped: {}",
            idx + 1,
            e
        )
    })
}

/// Load the archive. Malformed lines are reported as warnings and skipped, so
/// one bad byte neither destroys the history nor passes silently.
pub fn load(dir: &Path) -> (Vec<TrendPoint>, Vec<String>) {
    let path = archive_path(dir);
    let mut warnings = Vec::new();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return (Vec::new(), warnings);
    };
    let mut points = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match parse_line(i, line) {
            Ok(p) => points.push(p),
            Err(w) => warnings.push(w),
        }
    }
    (points, warnings)
}

/// Collapse an append-only archive to at most one point per calendar date,
/// keeping the LAST entry written for each date (the most recent state of that
/// day), ordered oldest first.
///
/// This is a selection rule for display, not a deletion: the archive keeps
/// every run.
/// True when an ISO date falls on a Saturday or Sunday.
///
/// WHY THIS MATTERS HERE. The timer runs every day, so the archive contains a row for every calendar
/// day, but the market is shut at the weekend: Saturday and Sunday rows carry Friday's closes and are
/// byte-identical to it. Measured 2026-11-07: that row moved the composite -0.50, i.e. 68% of the
/// response to the 11-05 crash, on a closed market. Treating a carried row as an observation makes the
/// trend compare a number with itself, ages the freshness clock, and reports a flat day as calm.
///
/// LIMIT, STATED: this is a WEEKEND test, not a trading calendar. A weekday market holiday will still
/// be counted as a session. A full calendar would need a holiday list this project does not keep, and
/// six or seven wrong rows a year is a smaller error than silently treating a third of the archive as
/// market activity.
pub fn is_weekend(date: &str) -> bool {
    use chrono::{Datelike, NaiveDate};
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map(|d| d.weekday().num_days_from_monday() >= 5)
        .unwrap_or(false)
}

/// The series used for TREND, FRESHNESS and the per-indicator charts: one point per date, weekends
/// dropped because they are carried rows rather than observations.
pub fn observations(points: &[TrendPoint]) -> Vec<TrendPoint> {
    daily_series(points)
        .into_iter()
        .filter(|p| !is_weekend(&p.date))
        .collect()
}

pub fn daily_series(points: &[TrendPoint]) -> Vec<TrendPoint> {
    let mut by_date: BTreeMap<&str, &TrendPoint> = BTreeMap::new();
    for p in points {
        // Later entries overwrite earlier ones for the same date.
        by_date.insert(p.date.as_str(), p);
    }
    by_date.into_values().cloned().collect()
}

/// Append one run to the archive, creating the directory if needed.
///
/// Append-only by design: a re-run is part of the audit trail, not an edit.
pub fn append(dir: &Path, point: &TrendPoint) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {}", dir.display(), e))?;
    let path = archive_path(dir);
    let line = serde_json::to_string(point).map_err(|e| format!("cannot serialise run: {}", e))?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("cannot open {}: {}", path.display(), e))?;
    writeln!(f, "{}", line).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    Ok(())
}

/// One run's recording decision, with every reason a run was refused.
///
/// A STRUCT RATHER THAN A BOOLEAN because a refusal that nobody can hear is its own
/// defect: each reason travels with the decision and is pushed onto the report, so
/// it reaches the HTML, the JSON and the terminal. The offline refusal was once
/// silent on the terminal and cost most of a day of diagnosis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordDecision {
    pub record: bool,
    pub refusals: Vec<String>,
}

/// THE RULES THAT DECIDE WHETHER A MEASUREMENT MAY ENTER THE ARCHIVE.
///
/// PURE, and pulled out of `pipeline_with_history` on purpose. These are the two
/// rules that stand between the archive and a number that was never measured, and
/// a rule buried in the middle of an IO function can only be tested by running a
/// whole pipeline. Here each is exercised, and falsified, by name.
///
/// RULE 1 — an OFFLINE run never records. It read the local cache; it did not
/// consult the world. Appending it files a measurement that was never taken, under
/// today's date, where it cannot be told apart from the real daily run. Measured
/// 2026-10-16: the archive held FOURTEEN rows for that day against one for every
/// other day, several of them duplicates from offline diagnostic runs with
/// identical composites.
///
/// RULE 2 — a binary that cannot account for its own source never records. Its
/// numbers may come from code that is no longer in the tree, which is exactly the
/// state a leaked falsification leaves behind (mutant binary, restored source) and
/// the state an unbuilt edit leaves behind. See `crate::build_id`.
///
/// The rules are reported INDEPENDENTLY and not short-circuited, so a run that is
/// both offline and built from other source says so once for each fact rather than
/// naming the one that happened to be checked first.
pub fn decide_record(
    requested: bool,
    offline: bool,
    artifact: &crate::build_id::Status,
) -> RecordDecision {
    if !requested {
        // A display refresh is a read of the archive, not a write to it. It has
        // nothing to refuse, and it must stay silent about rules that did not apply.
        return RecordDecision {
            record: false,
            refusals: Vec::new(),
        };
    }
    let mut refusals: Vec<String> = Vec::new();
    if offline {
        refusals.push(
            "NOT RECORDED: this run was offline, so it read the local cache rather than the world. \
             Filing it would have put a measurement that was never taken into the archive, under \
             today's date, where it could not be told apart from the real daily run. Re-run without \
             --offline to record a measurement."
                .to_string(),
        );
    }
    if let Some(r) = artifact.refusal() {
        refusals.push(r);
    }
    RecordDecision {
        record: refusals.is_empty(),
        refusals,
    }
}

/// Whole days between two YYYY-MM-DD dates, or None if either is unparseable.
///
/// Returns a signed value: positive when `to` is later than `from`.
///
/// NOTE: this is a CALENDAR-DATE difference and must not be used to decide whether two
/// runs are far enough apart to compare. Two runs either side of midnight differ by one
/// calendar day while being minutes apart. Use `elapsed_days` for that.
/// Dates in the last `days` days (inclusive of today) that have NO archive row.
///
/// ## Why this exists
///
/// A daily series with a hole in it fails SILENTLY. Nothing errors, no test breaks,
/// and the trend simply spans the gap as though the missing days never happened. On
/// 2026-09-24 this host was off across the 13:30 timer slot and `Persistent=true` did
/// not fire a catch-up run, so that day is absent from the archive with no trace
/// anywhere in the output — the gap was only found by reading the archive by hand.
///
/// Returns `(missing, present_out_of_window)` — the second element is dates present
/// in the archive that fall OUTSIDE the window, which is deliberately not an error
/// but is reported so a caller can tell "no rows at all" from "window mis-set".
///
/// The `today` argument is passed in rather than read from the clock, so this is
/// deterministic and testable.
pub fn missing_dates(rows: &[TrendPoint], today: &str, days: i64) -> Vec<String> {
    let Some(end) = parse_date(today) else {
        return Vec::new();
    };
    let have: std::collections::HashSet<&str> = rows.iter().map(|r| r.date.as_str()).collect();
    let mut missing = Vec::new();
    for back in 0..days {
        let d = end - chrono::Duration::days(back);
        let key = d.format("%Y-%m-%d").to_string();
        if !have.contains(key.as_str()) {
            missing.push(key);
        }
    }
    missing
}

pub fn days_between(from: &str, to: &str) -> Option<f64> {
    let f = parse_date(from)?;
    let t = parse_date(to)?;
    Some((t - f).num_seconds() as f64 / 86_400.0)
}

fn parse_date(s: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

fn parse_ts(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&chrono::Utc))
}

/// True elapsed time between two runs, in fractional days.
///
/// WHY THIS EXISTS RATHER THAN A DATE DIFFERENCE. `min_gap_days` is documented as guarding
/// against "a re-run minutes later being presented as a trend". A calendar-date comparison
/// defeats that guard at exactly the moment it matters: two runs either side of UTC midnight
/// differ by one calendar day while being minutes apart. That was not hypothetical — this
/// host's archive contained two runs 17 minutes apart, on 2026-09-19 and 2026-09-20, which
/// the date-based rule accepted as a "1 day" baseline and reported a direction of travel
/// from. A guard that fails at midnight for a cron job that runs near midnight is not a
/// guard.
///
/// Prefers `generated_at` because it carries the real instant.
///
/// FALLBACK IS DELIBERATELY CONSERVATIVE. If either timestamp is unparseable (an archive
/// written before the field was populated, or a hand-edited row), the smallest elapsed time
/// CONSISTENT with the two calendar dates is used: `date_gap - 1` days, floored at zero.
/// Two timestamps on adjacent dates can be one second apart, so a one-calendar-day
/// difference credits ZERO days. Crediting a gap that cannot be demonstrated would be the
/// same mistake as scoring a missing indicator, and the refusal is reported with its reason.
fn elapsed_days(candidate: &TrendPoint, current: &TrendPoint) -> Option<f64> {
    if let (Some(a), Some(b)) = (
        parse_ts(&candidate.generated_at),
        parse_ts(&current.generated_at),
    ) {
        return Some((b - a).num_seconds() as f64 / 86_400.0);
    }
    let d = days_between(&candidate.date, &current.date)?;
    Some((d - 1.0).max(0.0))
}

/// Render an elapsed-days value at a scale a reader can act on.
///
/// "0.0 days" tells a reader nothing; "17 minutes" tells them the comparison was refused
/// because the two runs were minutes apart. Sub-day values are rendered in hours or minutes
/// precisely because those are the cases where the smallness IS the point.
fn fmt_elapsed(d: f64) -> String {
    let ad = d.abs();
    if ad >= 1.0 {
        return format!("{} day(s)", fmt_days(d));
    }
    let mins = d * 1_440.0;
    if mins.abs() >= 60.0 {
        format!("{:.1} hour(s)", d * 24.0)
    } else {
        format!("{:.0} minute(s)", mins)
    }
}

/// Why an archived run cannot serve as a baseline.
///
/// GROUPED BY CAUSE, and that is the whole point of the type. Every rejected run used to emit its
/// own full sentence including its own timestamps, so no two rejections were ever byte-identical
/// and the existing `unique.contains(&r)` dedup could not collapse them. A real archive of 59 runs
/// produced 20 near-identical paragraphs — 3,283 words of refusal text on the rendered page. The
/// causes are few and stable; the per-run details are what vary, so the cause is separated from the
/// detail and only the cause is deduplicated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    /// Recorded on the same calendar date as the current run.
    SameDay,
    /// Real elapsed time is below `min_gap_days`.
    GapTooShort,
    /// Computed under a different methodology version, so not comparable.
    Methodology,
    /// Weighted coverage differs by more than `coverage_tolerance_pp`.
    Coverage,
    /// The recorded date could not be parsed.
    Unparseable,
}

impl Cause {
    /// The cause-level sentence: what this refusal MEANS and why the rule exists.
    ///
    /// `distinct` is the deduplicated set of per-run labels for this cause. Some causes can name
    /// their values inline usefully (a methodology version change is only meaningful with both
    /// versions in it, and there are rarely many); others cannot, because a long list of elapsed
    /// times is exactly the bloat this type exists to prevent. `MAX_NAMED_VALUES` bounds the
    /// former so it can never become the latter.
    ///
    /// `current_version` is the current run's methodology, needed because a methodology refusal is
    /// only interpretable with both sides named.
    fn summary(self, t: &TrendCfg, distinct: &[String], current_version: &str) -> String {
        let named = if distinct.is_empty() || distinct.len() > MAX_NAMED_VALUES {
            String::new()
        } else {
            distinct.join(", ")
        };
        match self {
            Cause::SameDay => format!(
                "the most recent archive entry is from today, below the {} day minimum gap — a \
                 comparison against today would report 0.0 as though it measured market change, \
                 and the archive permits only one point per date",
                fmt_days(t.min_gap_days)
            ),
            Cause::GapTooShort => format!(
                "the baseline is below the {} day minimum elapsed gap — the configured minimum \
                 exists so that a re-run minutes or hours later cannot be presented as a trend, \
                 and the elapsed period is what makes a change interpretable. Measured from the \
                 recorded timestamps, not from the calendar dates, because two runs either side \
                 of midnight differ by a calendar day while being minutes apart",
                fmt_days(t.min_gap_days)
            ),
            Cause::Methodology if !named.is_empty() => format!(
                "the baseline was computed under methodology {} and this run under {} — the \
                 composite means something different across that change, so the two are not \
                 comparable; the difference would be partly a MODEL change rather than a market \
                 move",
                named, current_version
            ),
            Cause::Methodology => "the baseline was computed under an earlier methodology \
                 version — the composite means something different across that change, so the \
                 two are not comparable; the difference would be partly a MODEL change rather \
                 than a market move"
                .to_string(),
            Cause::Coverage => format!(
                "baseline coverage differs by more than the {:.1}pp tolerance — the difference \
                 would partly reflect WHICH SOURCES answered rather than a change in the market, \
                 so the two runs are not on the same scale",
                t.coverage_tolerance_pp
            ),
            Cause::Unparseable => {
                "at least one archived baseline has a date that could not be parsed".to_string()
            }
        }
    }

    /// A SHORT label identifying one rejected run, for the "(N: a, b, c +more)" clause.
    /// Kept short on purpose: distinct values here are what make the list grow.
    fn example(self, candidate: &TrendPoint, current: &TrendPoint) -> String {
        match self {
            Cause::Methodology => methodology_of(candidate).to_string(),
            Cause::GapTooShort => match elapsed_days(candidate, current) {
                Some(g) => format!("{} old", fmt_elapsed(g)),
                None => candidate.date.clone(),
            },
            Cause::Coverage => format!("{:.0}%", candidate.coverage * 100.0),
            Cause::SameDay | Cause::Unparseable => candidate.date.clone(),
        }
    }
}

/// One rejected baseline: which cause, and the per-run detail.
///
/// The detail is retained (it carries the actual timestamps) because it is the audit trail, but it
/// is rendered only inside a collapsed `<details>` block. The reader-facing text uses the cause.
/// The `example` label is computed at rejection time, where the candidate is in scope, so the
/// grouping code never has to reconstruct it.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub cause: Cause,
    pub detail: String,
    /// Short per-run label ("14.3 hour(s) old", "1.9"), already formatted.
    pub example: String,
}

/// How many distinct per-run examples to name before falling back to a "+N more" count. Three is
/// enough to show the shape of the problem without turning the sentence back into a list.
const MAX_EXAMPLES: usize = 3;

/// How many distinct values a cause may name INLINE before it stops naming them. Distinct from
/// `MAX_EXAMPLES`: this bounds the cause sentence, and only causes where the value is essential to
/// the meaning (methodology) use it.
const MAX_NAMED_VALUES: usize = 3;

/// Render the grouped refusal: one sentence per CAUSE, with a count and a bounded sample of the
/// runs that hit it. Replaces one full paragraph per rejected run.
///
/// MEASURED EFFECT: an archive of 59 runs previously rendered 3,283 words of refusal text because
/// no two rejections were byte-identical (each embedded its own timestamps) and the old
/// `unique.contains(&r)` dedup therefore collapsed nothing. This is the fix.
pub fn describe_refusals(refusals: &[Refusal], t: &TrendCfg, current_version: &str) -> String {
    // First-seen order, so the output is deterministic and reads newest-first as the archive does.
    let mut groups: Vec<(Cause, Vec<String>)> = Vec::new();
    for r in refusals {
        match groups.iter_mut().find(|(c, _)| *c == r.cause) {
            Some((_, exs)) => exs.push(r.example.clone()),
            None => groups.push((r.cause, vec![r.example.clone()])),
        }
    }

    let mut parts: Vec<String> = Vec::new();
    for (cause, examples) in &groups {
        // DISTINCT examples only: 22 runs rejected for "too short a gap" are all described by the
        // same handful of elapsed times, and repeating "14.3 hour(s) old" ten times is noise.
        let mut distinct: Vec<&String> = Vec::new();
        for e in examples {
            if !distinct.contains(&e) {
                distinct.push(e);
            }
        }
        let shown = distinct
            .iter()
            .take(MAX_EXAMPLES)
            .map(|e| e.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let extra = distinct.len().saturating_sub(MAX_EXAMPLES);
        let sample = if extra > 0 {
            format!("{}, +{} more", shown, extra)
        } else {
            shown
        };
        parts.push(format!(
            "{} [{} run(s): {}]",
            cause.summary(
                t,
                &distinct.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
                current_version
            ),
            examples.len(),
            sample
        ));
    }
    parts.join("; ")
}

/// Is this archived point usable as a baseline for the current run?
///
/// Both conditions are refusals, not preferences:
///   * the elapsed gap must reach `min_gap_days`, or a re-run minutes later
///     would be presented as a trend;
///   * weighted coverage must be within `coverage_tolerance_pp` of the current
///     run, or the difference partly reflects which sources answered rather than
///     a change in the market.
///
/// Each rejection carries its OWN rationale. It used to be that the report appended one
/// fixed explanation ("a change computed across runs of unequal coverage would mix a real
/// market move with the effect of which sources happened to answer") to every refusal
/// regardless of cause. That sentence is only true for the coverage case. Real archives
/// contained runs rejected purely for a methodology change at identical coverage, so the
/// report was explaining a cause that had not occurred — the same class of error as
/// inventing the number. State the reason and its rationale together, locally, so they
/// cannot drift apart.
pub fn is_eligible(
    candidate: &TrendPoint,
    current: &TrendPoint,
    t: &TrendCfg,
) -> Result<f64, String> {
    is_eligible_cause(candidate, current, t).map_err(|r| r.detail)
}

/// The same test as `is_eligible`, but returning the cause alongside the detail so the report can
/// state each cause once rather than repeating it per rejected run.
pub fn is_eligible_cause(
    candidate: &TrendPoint,
    current: &TrendPoint,
    t: &TrendCfg,
) -> Result<f64, Refusal> {
    let refuse = |cause: Cause, detail: String| {
        Err(Refusal {
            cause,
            detail,
            example: cause.example(candidate, current),
        })
    };
    // A run from the same day is never its own baseline, regardless of how
    // `min_gap_days` is configured: comparing today with today would report
    // 0.0 as if it were a measurement of market change.
    if candidate.date == current.date {
        return refuse(
            Cause::SameDay,
            format!(
                "the most recent archive entry is from today, below the {} day minimum gap — a \
                 comparison against today would report 0.0 as though it measured market change, \
                 and the archive permits only one point per date",
                fmt_days(t.min_gap_days)
            ),
        );
    }
    // Real elapsed time, from timestamps. NOT a calendar-date difference — see
    // `elapsed_days` for why the distinction is load-bearing.
    let gap = match elapsed_days(candidate, current) {
        Some(g) => g,
        None => {
            return refuse(
                Cause::Unparseable,
                format!("baseline date '{}' is unparseable", candidate.date),
            )
        }
    };
    if gap < t.min_gap_days {
        return refuse(
            Cause::GapTooShort,
            format!(
                "the most recent baseline is {} old, below the {} day minimum — the configured \
                 minimum exists so that a re-run minutes or hours later cannot be presented as a \
                 trend, and the elapsed period is what makes a change interpretable. Measured from \
                 the recorded timestamps ({} and {}), not from the calendar dates, because two \
                 runs either side of midnight differ by a calendar day while being minutes apart",
                fmt_elapsed(gap),
                fmt_days(t.min_gap_days),
                candidate.generated_at,
                current.generated_at
            ),
        );
    }
    // Methodology must match. Redefining an indicator changes what the composite
    // measures, so a difference across methodology changes is a difference in the
    // model, not in the market. This is a REFUSAL with a stated reason, not a
    // silent fallback: the alternative would be to report a market move that is
    // really an accounting change.
    let cm = methodology_of(candidate);
    if cm != current.methodology_version {
        return refuse(
            Cause::Methodology,
            format!(
                "baseline was computed under methodology {} and this run under {} — the composite \
                 means something different across that change, so the two are not comparable; the \
                 difference would be partly a MODEL change rather than a market move",
                cm, current.methodology_version
            ),
        );
    }

    let diff_pp = (candidate.coverage - current.coverage).abs() * 100.0;
    if diff_pp > t.coverage_tolerance_pp {
        return refuse(
            Cause::Coverage,
            format!(
                "coverage differs by {:.1}pp (baseline {:.0}% vs current {:.0}%), above the {:.1}pp \
                 tolerance — the difference would partly reflect WHICH SOURCES answered rather than \
                 a change in the market, so the two runs are not on the same scale",
                diff_pp,
                candidate.coverage * 100.0,
                current.coverage * 100.0,
                t.coverage_tolerance_pp
            ),
        );
    }
    Ok(gap)
}

fn fmt_days(d: f64) -> String {
    if (d - d.round()).abs() < 1e-9 {
        format!("{}", d.round() as i64)
    } else {
        format!("{:.1}", d)
    }
}

/// Compute the full trend: the daily series, plus a delta against the most
/// recent ELIGIBLE baseline, plus an explicit reason when there is none.
///
/// PURE — no IO, no clock. `today` is passed in, so this is fully testable and
/// deterministic.
pub fn compute(
    archive: &[TrendPoint],
    current: &TrendPoint,
    readings: &[IndicatorReading],
    t: &TrendCfg,
    recorded: bool,
    warnings: Vec<String>,
) -> Trend {
    // The displayed series includes today's run.
    let mut all = archive.to_vec();
    all.push(current.clone());
    let points = observations(&all);

    // Candidate baselines: every prior archived entry, newest first. Entries
    // from today are included so the refusal message can be accurate ("the most
    // recent entry is from today") rather than falsely claiming there is no
    // previous run at all.
    let mut candidates: Vec<&TrendPoint> = archive.iter().collect();
    candidates.sort_by(|a, b| a.date.cmp(&b.date));

    // Walk newest-first, taking the most recent baseline that satisfies BOTH
    // the gap and the coverage rule. Older runs are considered so that a run
    // recorded during a source outage does not permanently blind the feature —
    // but each one still has to pass the coverage test to be used.
    let mut rejections: Vec<Refusal> = Vec::new();
    for c in candidates.iter().rev() {
        match is_eligible_cause(c, current, t) {
            Ok(gap) => {
                let delta = build_delta(c, current, readings, gap, t);
                return Trend {
                    points,
                    delta: Some(delta),
                    reason: None,
                    warnings,
                    recorded,
                };
            }
            Err(r) => rejections.push(r),
        }
    }

    // GROUP BY CAUSE, not by message. The old code deduplicated the full message strings, which
    // could never collapse anything: every rejection embeds its own timestamps, so 22 runs
    // rejected for the same cause produced 22 distinct strings and the page carried ~3,300 words
    // of near-identical refusal text. Grouping on the cause (and rendering the per-run values as
    // a short bounded sample) reduces that to at most one sentence per cause.
    let reason = if candidates.is_empty() {
        "No previous run is recorded yet, so direction of travel cannot be computed. This is \
         expected on a first run. Run the tool again on a later day and a comparison will appear."
            .to_string()
    } else {
        format!(
            "No eligible baseline run: {}. A direction of travel is deliberately NOT reported \
             rather than computed against a run that is not comparable.",
            describe_refusals(&rejections, t, &current.methodology_version)
        )
    };

    Trend {
        points,
        delta: None,
        reason: Some(reason),
        warnings,
        recorded,
    }
}

fn build_delta(
    baseline: &TrendPoint,
    current: &TrendPoint,
    readings: &[IndicatorReading],
    elapsed_days: f64,
    t: &TrendCfg,
) -> TrendDelta {
    let composite_delta = current.composite - baseline.composite;

    // Per-indicator changes, only where BOTH runs scored that indicator.
    // Comparing a number against a gap would be comparing a number with a
    // non-number, so a gap on either side means the indicator is omitted here
    // (it is still reported as a gap in the main indicator table).
    let mut indicators = Vec::new();
    for r in readings {
        if r.weight <= 0.0 {
            continue;
        }
        let Reading::Scored {
            stress: current_stress,
            ..
        } = &r.reading
        else {
            continue;
        };
        let Some(baseline_stress) = baseline.stresses.get(&r.id) else {
            continue;
        };
        let delta = current_stress - baseline_stress;
        indicators.push(IndicatorTrend {
            id: r.id.clone(),
            label: r.label.clone(),
            current_stress: *current_stress,
            baseline_stress: *baseline_stress,
            delta,
            direction: Direction::classify(delta, t.flat_band),
        });
    }
    // Largest absolute movement first, so the reader sees what changed most.
    indicators.sort_by(|a, b| {
        b.delta
            .abs()
            .partial_cmp(&a.delta.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });

    TrendDelta {
        baseline_date: baseline.date.clone(),
        baseline_composite: baseline.composite,
        baseline_coverage: baseline.coverage,
        composite_delta,
        elapsed_days,
        direction: Direction::classify(composite_delta, t.flat_band),
        phase_now: current.phase.clone(),
        phase_then: baseline.phase.clone(),
        phase_changed: current.phase != baseline.phase,
        indicators,
    }
}

// ---------------------------------------------------------------------------
// Freshness
// ---------------------------------------------------------------------------

/// How recently an indicator must have moved to be counted as LIVE.
///
/// Seven days: the timer runs daily, so a week is long enough that a weekly-cadence source
/// still reads as live, and short enough that a quarterly source cannot. The threshold is
/// published rather than implied because the same data would be described differently at a
/// one-day or a thirty-day window, and a reader cannot audit a number whose cut-off is hidden.
pub const FRESHNESS_WINDOW_DAYS: i64 = 7;

/// How much of the composite reflects a change that actually happened recently, and how
/// far back the unchanged part of it reaches.
///
/// THE DEFECT THIS ADDRESSES. The composite is a weighted average over indicators with
/// very different CADENCES. Measured on 2026-10-15 it read 40.5/100 while 14 of 24
/// indicators — weight 100 of 183, i.e. **55%** — had not moved in weeks, because they are
/// fed by quarterly filings and the next vintage was not due until November. Two things
/// went wrong at once, and neither was visible:
///
///   * The headline presented a September constant, blended with a live market reading,
///     as though the whole number had been measured that day.
///   * Because more than half the weight was pinned, the score could move only a fraction
///     as fast as the information flowing into it. Across 2026-09-27 -> 2026-10-15 the
///     indicators moved a gross 2.80 composite points and the score moved a net -0.33,
///     so 88% of the movement was absorbed rather than reported.
///
/// The fix is disclosure, NOT reweighting: weighting frozen inputs differently would
/// change what a published, audited number means. CONTEXT ONLY — never an input to the
/// composite, and a test asserts the composite is byte-identical with and without it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Freshness {
    /// Indicators whose value differs from the previous recorded run.
    pub live_indicators: usize,
    /// Indicators whose value has not moved within the window.
    pub frozen_indicators: usize,
    /// Weight that moved within the window.
    pub live_weight: f64,
    /// Weight that did not move — the part of the score that is pinned to an older date.
    pub frozen_weight: f64,
    pub total_weight: f64,
    /// The window in days, so the threshold is STATED rather than implied by the wording.
    pub window_days: i64,
    /// The most recent date on which any indicator moved.
    pub newest_change: Option<String>,
    /// The oldest last-changed date among measured indicators: how far back the unchanged
    /// part of the score reaches. A reader needs this to judge whether the score describes
    /// this week or last month.
    pub oldest_change: Option<String>,
    /// Days from `oldest_change` to the run date.
    pub oldest_change_days: Option<i64>,
    /// Per-indicator last-changed date, for the ones that are frozen. Named so a reader can
    /// see WHICH inputs are old rather than only how much weight they carry.
    pub frozen_ids: Vec<String>,
}

/// Compute freshness for the run being reported.
///
/// `today` is the run's own date (YYYY-MM-DD). The comparison sequence is the archive's
/// daily series with the current run appended, so a change that happened today counts as
/// live.
///
/// An indicator that has NEVER changed across the whole archive is reported against the
/// earliest date in the archive rather than being dropped: "unchanged for as long as we
/// have records" is a real and important state, and silently omitting it would overstate
/// how live the score is.
pub fn freshness(
    archive: &[TrendPoint],
    readings: &[IndicatorReading],
    today: &str,
    window_days: i64,
) -> Freshness {
    // Current run's stresses and weights, from the same readings the composite used.
    let mut current: BTreeMap<String, f64> = BTreeMap::new();
    let mut weights: BTreeMap<String, f64> = BTreeMap::new();
    for r in readings {
        if r.weight <= 0.0 {
            continue; // declared blind spot, never scored
        }
        if let Reading::Scored { stress, .. } = &r.reading {
            current.insert(r.id.clone(), *stress);
            weights.insert(r.id.clone(), r.weight);
        }
    }

    let daily = observations(archive);
    let mut seq: Vec<&BTreeMap<String, f64>> = daily.iter().map(|p| &p.stresses).collect();
    let mut dates: Vec<String> = daily.iter().map(|p| p.date.clone()).collect();

    // A re-run whose date is already archived must not be compared against its own
    // identical twin.
    //
    // VALUE-WISE THIS IS MOSTLY HARMLESS, and the first version of this comment claimed
    // otherwise. The walk compares VALUES, so it continues past an equal neighbour and still
    // finds an earlier change; duplicating a row cannot fabricate a change, and the
    // never-changed floor does not move either. Falsification showed the claim was wrong.
    //
    // Where it DOES matter is the FIRST day of the archive: dropping the only prior point is
    // what lets the code report "no history yet" instead of dating an unchanged value to
    // today and calling a first run live.
    if dates.last().map(|d| d == today).unwrap_or(false) {
        seq.pop();
        dates.pop();
    }
    let prior_days = dates.len();
    seq.push(&current);
    dates.push(today.to_string());

    let mut live_weight = 0.0;
    let mut frozen_weight = 0.0;
    let mut live_indicators = 0usize;
    let mut frozen_ids: Vec<String> = Vec::new();
    let mut newest: Option<String> = None;
    let mut oldest: Option<String> = None;

    for (id, w) in &weights {
        // Walk back to the most recent index where this indicator's value differs from the
        // one before it. `None` means it has not changed anywhere in the archive.
        let mut last_change: Option<String> = None;
        let mut i = seq.len();
        while i >= 2 {
            i -= 1;
            let a = seq[i].get(id);
            let b = seq[i - 1].get(id);
            if a != b {
                last_change = Some(dates[i].clone());
                break;
            }
        }
        // Never moved: floor it at the earliest date we hold, so it cannot be counted live.
        let changed_at = last_change
            .clone()
            .unwrap_or_else(|| dates.first().cloned().unwrap_or_else(|| today.to_string()));

        let age = days_between(&changed_at, today).unwrap_or(0.0);
        if age <= window_days as f64 {
            live_weight += w;
            live_indicators += 1;
        } else {
            frozen_weight += w;
            frozen_ids.push(id.clone());
        }

        match &newest {
            None => newest = Some(changed_at.clone()),
            Some(n) if changed_at > *n => newest = Some(changed_at.clone()),
            _ => {}
        }
        match &oldest {
            None => oldest = Some(changed_at.clone()),
            Some(o) if changed_at < *o => oldest = Some(changed_at.clone()),
            _ => {}
        }
    }

    let total_weight: f64 = weights.values().sum();
    let oldest_change_days = oldest
        .as_ref()
        .and_then(|d| days_between(d, today))
        .map(|d| d as i64);

    // When the archive is brand new there is nothing to compare against, so every
    // indicator is reported at its own date and none is claimed to be live.
    if prior_days == 0 {
        return Freshness {
            live_indicators: 0,
            frozen_indicators: weights.len(),
            live_weight: 0.0,
            frozen_weight: total_weight,
            total_weight,
            window_days,
            newest_change: None,
            oldest_change: None,
            oldest_change_days: None,
            frozen_ids: weights.keys().cloned().collect(),
        };
    }

    Freshness {
        live_indicators,
        frozen_indicators: frozen_ids.len(),
        live_weight,
        frozen_weight,
        total_weight,
        window_days,
        newest_change: newest,
        oldest_change: oldest,
        oldest_change_days,
        frozen_ids,
    }
}

// ---------------------------------------------------------------------------
// Velocity — the change, not the level
// ---------------------------------------------------------------------------

/// The window over which "recent" is measured, in days.
///
/// Seven days: long enough that a weekly-cadence source contributes a real change, short enough that
/// a quarterly source contributes nothing and is visibly absent. Published rather than implied,
/// because the same data reads differently at one day and at thirty.
pub const VELOCITY_WINDOW_DAYS: i64 = 7;

/// One indicator's contribution to the recent movement.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mover {
    pub id: String,
    pub weight: f64,
    /// Stress at the start and end of the window.
    pub from: f64,
    pub to: f64,
    /// Change in stress points.
    pub delta: f64,
    /// Change in COMPOSITE points, i.e. weight x delta / total weight. This is the number that
    /// matters: a large stress move on a small weight is not a large move in the score.
    pub contribution: f64,
    /// HOW `from` and `to` WERE DERIVED, when it is not the default single reading.
    ///
    /// `None` is the ordinary case: the stress recorded on the baseline date against the stress
    /// measured today. `Some("window_mean")` means the channel scores a single session
    /// (`config::IndicatorCfg::session`), so both legs are the mean of an equal-length window and
    /// the pair is comparable. Carried on the mover rather than inferred by the reader, because the
    /// two bases look identical in the numbers and mean different things.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
}

/// How fast the measured inputs are moving, and in which direction.
///
/// THE DEFECT THIS ADDRESSES. Every indicator in this model scores a LEVEL, and the config says in
/// its own words that the level is not the signal:
///
///   `credit_hy`: "What matters is the DIRECTION OF TRAVEL from a tight base — widening is the early
///   warning, not the level. … watch its change."
///   `grid_cancellations`: "this is a LEVEL … NOT a rate of change — it does not show whether
///   cancellations are rising now. Catching the direction of travel … is not implemented."
///
/// So the model instructed its reader to watch the change while measuring none. Measured
/// consequence on 2026-10-16: `volatility` moved +19.61 stress points in seven days while the
/// composite moved +0.13, because a weighted MEAN absorbs opposing moves. Reporting only the level
/// therefore hid the single largest recent deterioration in the model.
///
/// `net` and `gross` are reported TOGETHER and deliberately: `net` alone is what hid the movement.
/// When gross is large and net is small, the message is that channels disagree — not that the world
/// is quiet.
///
/// CONTEXT ONLY. Never an input to the composite; a test asserts the composite is byte-identical
/// with and without it.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Velocity {
    pub window_days: i64,
    /// Weighted mean change, in composite points. This is what the headline level moved by.
    pub net: f64,
    /// Sum of ABSOLUTE contributions, in composite points. How much movement occurred.
    pub gross: f64,
    /// Date the window starts from. None when there is no usable earlier point.
    pub since: Option<String>,
    /// Largest risers and fallers by absolute contribution, so a reader sees WHO moved.
    pub movers: Vec<Mover>,
    /// Indicators that could not contribute because they had no value at the window start.
    pub absent: Vec<String>,
    /// Why no comparison was made, when one was refused rather than unavailable.
    ///
    /// Added 2026-11-11: the window now requires a baseline recorded under the SAME methodology, and a
    /// refusal is a different fact from "no history". Saying which is the difference between a
    /// deliberate gap and a bug report.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Mean stress of one indicator across the observations lying in `(older_than, at_most]` days
/// before `today`, or `None` when that window holds no reading for it.
///
/// Used only for single-session channels. A window with no readings is `None` rather than a
/// carried-forward value: an unmeasured window is not a stable one, and substituting the last known
/// reading would manufacture exactly the flat line this function exists to prevent.
fn window_mean(
    daily: &[TrendPoint],
    id: &str,
    today: &str,
    older_than: f64,
    at_most: f64,
) -> Option<f64> {
    let mut sum = 0.0;
    let mut n: usize = 0;
    for p in daily {
        let Some(d) = days_between(&p.date, today) else {
            continue;
        };
        if d > older_than && d <= at_most {
            if let Some(v) = p.stresses.get(id) {
                sum += *v;
                n += 1;
            }
        }
    }
    if n == 0 {
        None
    } else {
        Some(sum / n as f64)
    }
}

/// Recent movement across the measured inputs.
///
/// Returns `net = 0`, `gross = 0` and an empty `movers` when there is no earlier point to compare
/// against — never a fabricated zero-movement reading, which would look like calm.
pub fn velocity(
    archive: &[TrendPoint],
    readings: &[IndicatorReading],
    today: &str,
    window_days: i64,
    current_version: &str,
    session_ids: &[&str],
) -> Velocity {
    let mut current: BTreeMap<String, f64> = BTreeMap::new();
    let mut weights: BTreeMap<String, f64> = BTreeMap::new();
    for r in readings {
        if r.weight <= 0.0 {
            continue; // declared blind spot, never scored
        }
        if let Reading::Scored { stress, .. } = &r.reading {
            current.insert(r.id.clone(), *stress);
            weights.insert(r.id.clone(), r.weight);
        }
    }
    let total: f64 = weights.values().sum();

    let daily = observations(archive);
    // The baseline is the newest archived point at least `window_days` before today, so a re-run on
    // an already-archived date is measured against an earlier day rather than against itself.
    // THE BASELINE MUST BE THE SAME INSTRUMENT. `trend` already refuses to compute a direction of
    // travel across a methodology change; this window did not, so on 2026-11-11 the report described
    // "the inputs moved 1.64 composite points over the last 7 days" using a baseline recorded under
    // 3.2/3.4, two days after a reweighting that moved the composite ~3 points on its own. The
    // movement being reported was partly the model, not the world — the exact confusion the rest of
    // this tool exists to prevent.
    let baseline = daily
        .iter()
        .filter(|p| p.date != today)
        .filter(|p| methodology_of(p) == current_version)
        .filter(|p| {
            days_between(&p.date, today)
                .map(|d| d >= window_days as f64)
                .unwrap_or(false)
        })
        .next_back();

    let Some(base) = baseline else {
        // Distinguish "no history" from "no history under THIS methodology": the second is a
        // deliberate refusal, and saying so is the difference between a gap and a bug report.
        let any_earlier = daily.iter().any(|p| {
            p.date != today
                && days_between(&p.date, today)
                    .map(|d| d >= window_days as f64)
                    .unwrap_or(false)
        });
        return Velocity {
            window_days: window_days,
            net: 0.0,
            gross: 0.0,
            since: None,
            movers: Vec::new(),
            absent: weights.keys().cloned().collect(),
            reason: if any_earlier {
                Some(format!(
                    "no run at least {} day(s) old was recorded under methodology {} — this run \
                     redefined the model, so comparing its inputs with an older run would report an \
                     accounting change as a market move",
                    window_days, current_version
                ))
            } else {
                None
            },
        };
    };

    let mut movers: Vec<Mover> = Vec::new();
    let mut absent: Vec<String> = Vec::new();
    for (id, w) in &weights {
        // LIKE FOR LIKE FOR SESSION CHANNELS.
        //
        // A channel that scores ONE session is a different kind of measurement from a level that
        // persists, and diffing it endpoint to endpoint subtracts one noise draw from another.
        // Measured 2026-12-12: `cohort_velocity` was published as the week's largest faller at
        // -52.0 stress points (-1.41 composite, 48% of gross movement) because the baseline day
        // happened to be a -6.9% rout and the current day was flat at -0.03%. No trend existed; the
        // window's own readings ran 86.8, 86.8, 86.8, 59.9, 9.4, 54.8, 79.9, 34.8.
        //
        // So both legs are means over an equal-length window, and the comparison is refused (the
        // channel is named as absent) unless BOTH windows hold readings. Comparing one mean against
        // a single day would be the same error in a quieter form.
        if session_ids.contains(&id.as_str()) {
            let wd = window_days as f64;
            let now = window_mean(&daily, id, today, -1.0, wd);
            let before = window_mean(&daily, id, today, wd, 2.0 * wd);
            match (before, now) {
                (Some(from), Some(to)) => {
                    let delta = to - from;
                    movers.push(Mover {
                        id: id.clone(),
                        weight: *w,
                        from,
                        to,
                        delta,
                        contribution: if total > 0.0 {
                            w * delta / total
                        } else {
                            0.0
                        },
                        basis: Some("window_mean".into()),
                    });
                }
                _ => absent.push(id.clone()),
            }
            continue;
        }
        match (base.stresses.get(id), current.get(id)) {
            (Some(from), Some(to)) => {
                let delta = to - from;
                movers.push(Mover {
                    id: id.clone(),
                    weight: *w,
                    from: *from,
                    to: *to,
                    delta,
                    contribution: if total > 0.0 { w * delta / total } else { 0.0 },
                    basis: None,
                });
            }
            // The indicator had no value at the window start. Named rather than treated as unchanged:
            // an unmeasured input is not a stable one, and silently dropping it would overstate how
            // much of the model the velocity figure actually covers.
            _ => absent.push(id.clone()),
        }
    }
    movers.sort_by(|a, b| {
        b.contribution
            .abs()
            .partial_cmp(&a.contribution.abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Velocity {
        window_days,
        net: movers.iter().map(|m| m.contribution).sum(),
        gross: movers.iter().map(|m| m.contribution.abs()).sum(),
        since: Some(base.date.clone()),
        movers,
        absent,
        reason: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provenance;

    fn t() -> TrendCfg {
        TrendCfg::defaults()
    }

    const METHOD: &str = "1.1";

    fn point(date: &str, composite: f64, coverage: f64, phase: &str) -> TrendPoint {
        point_v(date, composite, coverage, phase, METHOD)
    }

    /// A point whose real timestamp is NOT the date's noon, so midnight-straddling
    /// cases can be expressed exactly.
    fn point_ts(date: &str, ts: &str, composite: f64) -> TrendPoint {
        let mut p = point(date, composite, 1.0, "early");
        p.generated_at = ts.into();
        p
    }

    fn point_v(date: &str, composite: f64, coverage: f64, phase: &str, method: &str) -> TrendPoint {
        TrendPoint {
            date: date.into(),
            generated_at: format!("{}T12:00:00Z", date),
            composite,
            coverage,
            phase: phase.into(),
            methodology_version: method.into(),
            stresses: BTreeMap::new(),
            sub_scores: Default::default(),
        }
    }

    fn scored(id: &str, weight: f64, stress: f64) -> IndicatorReading {
        IndicatorReading {
            id: id.into(),
            label: id.into(),
            weight,
            rationale: String::new(),
            reading: Reading::Scored {
                stress,
                value: 1.0,
                unit: "u".into(),
                detail: String::new(),
                provenance: Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: "2026-09-17".into(),
                    retrieved_at: "2026-09-17T00:00:00Z".into(),
                },
            },
            contribution: None,
            group: None,
        }
    }

    #[test]
    fn date_extraction_handles_timestamps_and_plain_dates() {
        assert_eq!(date_of("2026-09-17T18:22:24Z"), "2026-09-17");
        assert_eq!(date_of("2026-09-17"), "2026-09-17");
    }

    #[test]
    fn a_run_minutes_apart_is_never_a_baseline_even_across_midnight() {
        // THE DEFECT THIS GUARDS. The gap test used a CALENDAR-DATE difference, so two
        // runs either side of UTC midnight differed by "1 day" while being minutes apart.
        // This host's archive really contained such a pair: 2026-09-19T23:47:36Z and
        // 2026-09-20T00:04:49Z, 17 minutes apart, and the tool reported a direction of
        // travel from it. `min_gap_days` is documented as existing so that "a re-run
        // minutes later" cannot be presented as a trend — the guard was failing at exactly
        // the case it names, and only near midnight, which is where a cron job can land.
        let baseline = point_ts("2026-09-19", "2026-09-19T23:47:36Z", 30.0);
        let current = point_ts("2026-09-20", "2026-09-20T00:04:49Z", 30.0);

        let why = is_eligible(&baseline, &current, &t())
            .expect_err("17 minutes must not qualify as a baseline");
        assert!(
            why.contains("minute"),
            "the refusal must state the real elapsed time, not '1 day': {}",
            why
        );
        assert!(
            !why.contains("1 day(s) old"),
            "must not claim a day elapsed when 17 minutes did: {}",
            why
        );
        // And it must say the measurement came from timestamps, since that is the fix.
        assert!(why.contains("timestamps"), "must state the basis: {}", why);
    }

    #[test]
    fn a_genuine_daily_gap_is_accepted() {
        // The complement: the fix must not become a guard that refuses everything. A real
        // daily run ~24h later is a legitimate baseline.
        let baseline = point_ts("2026-09-18", "2026-09-18T20:34:16Z", 30.0);
        let current = point_ts("2026-09-19", "2026-09-19T20:36:15Z", 34.0);
        let gap = is_eligible(&baseline, &current, &t()).expect("a ~24h gap is comparable");
        assert!(
            (gap - 1.001).abs() < 0.01,
            "the reported gap must be the REAL elapsed time: {}",
            gap
        );
    }

    #[test]
    fn elapsed_time_falls_back_conservatively_when_timestamps_are_unusable() {
        // An archive row with an unparseable timestamp must not be credited with a gap it
        // cannot demonstrate. Two calendar dates one day apart are consistent with a gap of
        // anything from one second to ~48 hours, so the floor is zero days.
        let mut baseline = point("2026-09-18", 30.0, 1.0, "early");
        baseline.generated_at = "not-a-timestamp".into();
        let mut current = point("2026-09-19", 34.0, 1.0, "early");
        current.generated_at = "also-not-a-timestamp".into();

        let gap = elapsed_days(&baseline, &current).expect("dates are still parseable");
        assert!(
            gap.abs() < 1e-9,
            "a one-date difference cannot demonstrate a full day, got {}",
            gap
        );
        // So the candidate is refused, with a reason, rather than silently credited.
        assert!(is_eligible(&baseline, &current, &t()).is_err());
    }

    #[test]
    fn sub_day_durations_render_at_a_scale_a_reader_can_use() {
        assert_eq!(fmt_elapsed(0.0119), "17 minute(s)");
        assert_eq!(fmt_elapsed(0.5), "12.0 hour(s)");
        assert_eq!(fmt_elapsed(1.0), "1 day(s)");
        assert_eq!(fmt_elapsed(7.0), "7 day(s)");
    }

    #[test]
    fn daily_series_keeps_one_point_per_date_and_prefers_the_last() {
        // Three runs on one day must not look like three days of history.
        let pts = vec![
            point("2026-09-16", 30.0, 1.0, "early"),
            point("2026-09-17", 31.0, 1.0, "early"),
            point("2026-09-17", 32.0, 1.0, "early"),
            point("2026-09-17", 33.0, 1.0, "early"),
        ];
        let s = daily_series(&pts);
        assert_eq!(s.len(), 2, "must collapse to one point per date");
        assert_eq!(s[1].composite, 33.0, "must keep the LAST run of the day");
    }

    #[test]
    fn no_history_yields_a_reason_not_a_silent_absence() {
        let current = point("2026-09-17", 32.0, 1.0, "early");
        let tr = compute(
            &[],
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        assert!(tr.delta.is_none());
        assert!(
            tr.reason.as_deref().unwrap().contains("first run"),
            "the reason must say why: {:?}",
            tr.reason
        );
    }

    #[test]
    fn delta_is_computed_against_an_eligible_baseline() {
        let archive = vec![point("2026-09-10", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        let d = tr.delta.expect("a comparable baseline exists");
        assert!((d.composite_delta - 4.0).abs() < 1e-9);
        assert_eq!(d.direction, Direction::Rising);
        assert!(
            (d.elapsed_days - 7.0).abs() < 1e-9,
            "elapsed days must be real"
        );
        assert_eq!(d.baseline_date, "2026-09-10");
    }

    #[test]
    fn a_delta_is_never_reported_without_elapsed_days() {
        let archive = vec![point("2026-09-10", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        let d = tr.delta.unwrap();
        assert!(
            d.elapsed_days > 0.0,
            "a delta without elapsed time is meaningless"
        );
    }

    #[test]
    fn baseline_is_refused_when_coverage_differs_materially() {
        // 100% vs 62%: renormalization means these are not the same scale.
        let archive = vec![point("2026-09-10", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 34.0, 0.62, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        assert!(
            tr.delta.is_none(),
            "must refuse to compare runs on different scales"
        );
        let r = tr.reason.unwrap();
        assert!(
            r.contains("coverage differs by"),
            "must state the reason: {}",
            r
        );
        assert!(r.contains("not comparable"));
    }

    #[test]
    fn baseline_is_refused_when_too_recent() {
        // Same day: a re-run is not a trend.
        let archive = vec![point("2026-09-17", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        assert!(tr.delta.is_none(), "same-day re-runs must not be a trend");
        assert!(tr.reason.unwrap().contains("minimum"));
    }

    #[test]
    fn an_ineligible_recent_run_falls_back_to_an_older_eligible_one() {
        // A run recorded during an outage must not permanently blind the
        // feature, but it also must never be used itself.
        let archive = vec![
            point("2026-09-01", 29.0, 1.0, "early"),  // eligible
            point("2026-09-16", 31.0, 0.70, "early"), // too recent AND bad coverage
        ];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        let d = tr.delta.expect("an older eligible baseline exists");
        assert_eq!(d.baseline_date, "2026-09-01");
        assert!((d.composite_delta - 5.0).abs() < 1e-9);
    }

    #[test]
    fn same_day_run_is_refused_with_an_accurate_reason() {
        // Regression guard: filtering same-date entries out of the candidate
        // list made the tool claim "no previous run is recorded yet", which is
        // false when a run from earlier today exists. A refusal must not
        // misstate why it is refusing.
        let archive = vec![point("2026-09-17", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        let r = tr.reason.unwrap();
        assert!(
            !r.contains("No previous run is recorded yet"),
            "must not claim there is no history when there is: {}",
            r
        );
        assert!(r.contains("from today"), "must say why: {}", r);
    }

    #[test]
    fn a_refusal_never_borrows_a_cause_that_did_not_occur() {
        // The report used to append one fixed rationale about unequal COVERAGE to every
        // refusal. Real archives contained runs rejected purely for a METHODOLOGY change
        // at coverage 1.0 on both sides, so the explanation named a cause that had not
        // happened. Each rejection now carries its own rationale, and this asserts the
        // coverage rationale appears ONLY when coverage is actually the problem.
        let t = TrendCfg {
            // 1.0 here on purpose: this test wants a strict threshold so its
            // candidates are separated by cause, not by duration.
            min_gap_days: 1.0,
            coverage_tolerance_pp: 2.0,
            ..t()
        };
        // The "current" run these candidates are tested against: methodology 2.0 so the
        // methodology branch is reached only when a candidate deliberately differs, and
        // coverage 1.0 so the coverage branch is reached only when a candidate differs.
        let mut cur = point("2026-09-19", 30.0, 1.0, "early");
        cur.methodology_version = "2.0".into();

        // Identical coverage, different methodology -> must NOT mention coverage.
        let mut c = point("2026-09-01", 30.0, 1.0, "early");
        c.methodology_version = "1.9".into();
        let why = is_eligible(&c, &cur, &t).unwrap_err();
        assert!(
            !why.to_lowercase().contains("coverage"),
            "a methodology refusal must not blame coverage: {}",
            why
        );
        assert!(
            why.contains("methodology"),
            "and it must name the real cause: {}",
            why
        );

        // Same-day -> must say today, not coverage.
        let same = point(&cur.date.clone(), 30.0, 1.0, "early");
        let why = is_eligible(&same, &cur, &t).unwrap_err();
        assert!(
            !why.to_lowercase().contains("coverage"),
            "a same-day refusal must not blame coverage: {}",
            why
        );
        assert!(why.contains("today"), "must say why: {}", why);

        // Insufficient elapsed gap -> must not blame coverage.
        let near = point("2026-09-19", 30.0, 1.0, "early");
        let why = is_eligible(&near, &cur, &t).unwrap_err();
        assert!(
            !why.to_lowercase().contains("coverage"),
            "a gap refusal must not blame coverage: {}",
            why
        );

        // Genuine coverage mismatch -> NOW the coverage rationale is correct and required.
        // Methodology must MATCH here, or the rejection is correctly about methodology
        // first and the coverage branch is never reached (which is what an earlier
        // version of this test tripped over).
        let mut c2 = point("2026-09-01", 30.0, 0.55, "early");
        c2.methodology_version = "2.0".into();
        let why = is_eligible(&c2, &cur, &t).unwrap_err();
        assert!(
            why.to_lowercase().contains("coverage"),
            "a coverage refusal must name coverage: {}",
            why
        );
        assert!(
            why.contains("SOURCES"),
            "and must explain that it is about which sources answered: {}",
            why
        );
    }

    #[test]
    fn repeated_rejection_reasons_are_not_repeated_in_the_message() {
        // Three runs on one day all fail the gap test for the SAME reason; the
        // refusal must say it once. Repeating it per entry is noise.
        let archive = vec![
            point("2026-09-17", 30.0, 1.0, "early"),
            point("2026-09-17", 31.0, 1.0, "early"),
            point("2026-09-17", 32.0, 1.0, "early"),
        ];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        let r = tr.reason.unwrap();
        // Derive the expected substring from the ACTUAL configured threshold rather than
        // hardcoding it: the literal went stale when min_gap_days changed from 1 to 0.9,
        // and a test that breaks on a config change it does not care about trains people
        // to update literals instead of reading failures.
        let gap_label = format!("below the {} day minimum gap", fmt_days(t().min_gap_days));
        assert_eq!(
            r.matches(&gap_label).count(),
            1,
            "the same rejection must be stated once (looking for {:?}): {}",
            gap_label,
            r
        );
        assert!(
            !r.contains(".."),
            "must not emit a doubled full stop: {}",
            r
        );
    }

    #[test]
    fn baseline_is_refused_across_a_methodology_change() {
        // Redefining an indicator changes what the composite MEANS. Comparing
        // across that change would report a model change as a market move.
        let archive = vec![point_v("2026-09-10", 30.0, 1.0, "early", "1.0")];
        let current = point_v("2026-09-17", 34.0, 1.0, "early", "1.1");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        assert!(
            tr.delta.is_none(),
            "must refuse to compare across a methodology change"
        );
        let r = tr.reason.unwrap();
        assert!(r.contains("methodology 1.0"), "must name both: {}", r);
        assert!(r.contains("1.1"));
        assert!(r.contains("not comparable"));
    }

    #[test]
    fn a_missing_methodology_field_is_treated_as_the_original_schema() {
        // Archives written before the field existed must still load, defaulting
        // to 1.0 rather than being silently unusable.
        let json = r#"{"date":"2026-01-01","generated_at":"2026-01-01T00:00:00Z",
                       "composite":20.0,"coverage":1.0,"phase":"early","stresses":{}}"#;
        let p: TrendPoint = serde_json::from_str(json).unwrap();
        assert_eq!(methodology_of(&p), "1.0");
        assert!(p.methodology_version.is_empty());
    }

    #[test]
    fn direction_uses_a_dead_band_so_noise_is_not_a_signal() {
        assert_eq!(Direction::classify(0.4, 1.0), Direction::Flat);
        assert_eq!(Direction::classify(-0.4, 1.0), Direction::Flat);
        assert_eq!(Direction::classify(1.5, 1.0), Direction::Rising);
        assert_eq!(Direction::classify(-1.5, 1.0), Direction::Falling);
    }

    #[test]
    fn indicators_missing_from_either_run_are_omitted_not_zeroed() {
        let mut baseline = point("2026-09-10", 30.0, 1.0, "early");
        baseline.stresses.insert("a".into(), 40.0);
        // "b" was scored in the baseline but is a gap today.
        baseline.stresses.insert("b".into(), 10.0);

        let archive = vec![baseline];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let readings = vec![scored("a", 10.0, 50.0)];
        let tr = compute(&archive, &current, &readings, &t(), true, vec![]);
        let d = tr.delta.unwrap();
        assert_eq!(
            d.indicators.len(),
            1,
            "a gap must not be compared as if it were a number"
        );
        assert_eq!(d.indicators[0].id, "a");
        assert!((d.indicators[0].delta - 10.0).abs() < 1e-9);
    }

    #[test]
    fn unavailable_indicators_are_absent_from_the_archived_point() {
        // Zero is a legitimate stress reading, so a gap must never be written
        // as 0.0 — it must be absent.
        let gap = IndicatorReading {
            id: "credit_hy".into(),
            label: "c".into(),
            weight: 12.0,
            rationale: String::new(),
            reading: Reading::Unavailable {
                reason: "down".into(),
            },
            contribution: None,
            group: None,
        };
        let p = point_from(
            &[scored("a", 10.0, 42.0), gap],
            32.0,
            1.0,
            "early",
            "2026-09-17T00:00:00Z",
            METHOD,
            &[],
        );
        assert!(p.stresses.contains_key("a"));
        assert!(
            !p.stresses.contains_key("credit_hy"),
            "a gap must be absent, never archived as 0.0"
        );
    }

    #[test]
    fn observations_drop_carried_weekend_rows() {
        // The timer runs daily, so the archive holds a row for every calendar day, but Saturday and
        // Sunday carry Friday's closes: measured 2026-11-07 the weekend row moved the composite -0.50,
        // 68% of the response to the 11-05 crash, on a closed market. Those rows must not reach the
        // trend, the freshness clock or the per-indicator charts.
        let mk = |d: &str, c: f64| crate::model::TrendPoint {
            date: d.into(),
            generated_at: format!("{}T21:35:00Z", d),
            composite: c,
            coverage: 0.94,
            phase: "mid".into(),
            methodology_version: "3.4".into(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        };
        // 2026-11-06 is a Friday, 11-07 Saturday, 11-08 Sunday, 11-09 Monday.
        let pts = vec![
            mk("2026-11-06", 46.3),
            mk("2026-11-07", 45.8),
            mk("2026-11-08", 45.8),
            mk("2026-11-09", 45.0),
        ];
        let kept = observations(&pts);
        assert_eq!(
            kept.iter().map(|p| p.date.as_str()).collect::<Vec<_>>(),
            vec!["2026-11-06", "2026-11-09"],
            "weekends are carried rows, not observations"
        );
        assert!(is_weekend("2026-11-07") && is_weekend("2026-11-08"));
        assert!(!is_weekend("2026-11-09"), "Monday is a session");
        // Daily_series still keeps them, because the archive is an audit trail rather than a series.
        assert_eq!(daily_series(&pts).len(), 4);
    }

    #[test]
    fn phase_change_is_flagged() {
        let archive = vec![point("2026-09-10", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 40.0, 1.0, "mid");
        let tr = compute(
            &archive,
            &current,
            &[scored("a", 10.0, 50.0)],
            &t(),
            true,
            vec![],
        );
        let d = tr.delta.unwrap();
        assert!(d.phase_changed);
        assert_eq!(d.phase_then, "early");
        assert_eq!(d.phase_now, "mid");
    }

    #[test]
    fn a_verified_binary_online_run_may_record_and_says_nothing() {
        // The complement of the two refusal tests: the rules must not become a guard
        // that refuses everything. An online run from a verified binary records, and
        // it says nothing, because nothing was wrong.
        let ok = crate::build_id::Status::Verified {
            digest: "0123456789abcdef".into(),
            files: 41,
        };
        let d = decide_record(true, false, &ok);
        assert!(
            d.record,
            "a verified binary online must be allowed to record"
        );
        assert!(d.refusals.is_empty(), "{:?}", d.refusals);
    }

    #[test]
    fn a_run_whose_binary_does_not_match_the_tree_may_not_record() {
        // THE HAZARD THIS CARD EXISTS FOR. scripts/falsify.sh restores the source and
        // leaves the BINARY built from the mutated source; daily-refresh.sh used to
        // run that binary and RECORD its numbers. A binary whose baked fingerprint
        // differs from the tree must not be able to write to the archive, and the
        // refusal must be loud, not silent.
        let stale = crate::build_id::Status::Mismatch {
            embedded: "aaaaaaaaaaaaaaaa".into(),
            on_disk: "bbbbbbbbbbbbbbbb".into(),
            files: 41,
        };
        let d = decide_record(true, false, &stale);
        assert!(
            !d.record,
            "a binary built from other source must not record a measurement"
        );
        assert_eq!(d.refusals.len(), 1);
        assert!(
            d.refusals[0].starts_with("NOT RECORDED"),
            "the refusal must be recognisable as one: {}",
            d.refusals[0]
        );
        assert!(
            d.refusals[0].contains("aaaaaaaaaaaaaaaa")
                && d.refusals[0].contains("bbbbbbbbbbbbbbbb"),
            "it must name both fingerprints so the operator can see WHICH build is in place: {}",
            d.refusals[0]
        );
    }

    #[test]
    fn an_unverifiable_binary_may_not_record_either() {
        // "We could not tell" is not a reason to file a number. The failure direction
        // that matters here is the reassuring one: a mutation that is assumed absent.
        let unknown = crate::build_id::Status::Unknown {
            embedded: String::new(),
            reason: "BUBBLE_WATCH_SOURCE_DIGEST was empty at compile time".into(),
        };
        let d = decide_record(true, false, &unknown);
        assert!(!d.record);
        assert!(d.refusals[0].starts_with("NOT RECORDED"));
    }

    #[test]
    fn the_recording_rules_are_reported_independently() {
        // A run that is BOTH offline and built from other source must name both
        // facts. Reporting only the first one checked would leave the operator
        // fixing one problem and re-running into the other.
        let stale = crate::build_id::Status::Mismatch {
            embedded: "aaaaaaaaaaaaaaaa".into(),
            on_disk: "bbbbbbbbbbbbbbbb".into(),
            files: 41,
        };
        let d = decide_record(true, true, &stale);
        assert!(!d.record);
        assert_eq!(d.refusals.len(), 2, "{:?}", d.refusals);
        assert!(d.refusals[0].contains("offline"), "{}", d.refusals[0]);
        assert!(
            d.refusals[1].contains("MISMATCH") || d.refusals[1].contains("not built from"),
            "{}",
            d.refusals[1]
        );
    }

    #[test]
    fn a_display_refresh_records_nothing_and_says_nothing() {
        // `--no-record` is a READ of the archive. It must not record, and it must not
        // emit a refusal either: nothing was refused, and a warning about a write
        // that was never attempted is noise that teaches readers to skip warnings.
        let stale = crate::build_id::Status::Mismatch {
            embedded: "aaaaaaaaaaaaaaaa".into(),
            on_disk: "bbbbbbbbbbbbbbbb".into(),
            files: 41,
        };
        for (offline, s) in [
            (false, stale.clone()),
            (true, stale.clone()),
            (
                false,
                crate::build_id::Status::Verified {
                    digest: "x".repeat(16),
                    files: 1,
                },
            ),
        ] {
            let d = decide_record(false, offline, &s);
            assert!(!d.record);
            assert!(
                d.refusals.is_empty(),
                "a no-record run has nothing to refuse: {:?}",
                d.refusals
            );
        }
    }

    #[test]
    fn malformed_archive_lines_are_reported_not_swallowed() {
        let dir = std::env::temp_dir().join(format!("bw-history-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = serde_json::to_string(&point("2026-09-10", 30.0, 1.0, "early")).unwrap();
        std::fs::write(
            archive_path(&dir),
            format!("{}\n{{ this is not json }}\n", good),
        )
        .unwrap();

        let (points, warnings) = load(&dir);
        assert_eq!(points.len(), 1, "the good line must survive");
        assert_eq!(warnings.len(), 1, "the bad line must be reported");
        assert!(
            warnings[0].contains("line 2"),
            "the warning must locate it: {}",
            warnings[0]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn archive_round_trips_and_is_append_only() {
        let dir = std::env::temp_dir().join(format!("bw-history-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        append(&dir, &point("2026-09-10", 30.0, 1.0, "early")).unwrap();
        append(&dir, &point("2026-09-11", 31.0, 1.0, "early")).unwrap();
        append(&dir, &point("2026-09-11", 32.0, 1.0, "early")).unwrap();

        let (points, warnings) = load(&dir);
        assert!(warnings.is_empty());
        assert_eq!(points.len(), 3, "every run is retained in the archive");
        assert_eq!(
            daily_series(&points).len(),
            2,
            "but only one point per date is displayed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trend_computation_is_deterministic() {
        let archive = vec![point("2026-09-10", 30.0, 1.0, "early")];
        let current = point("2026-09-17", 34.0, 1.0, "early");
        let mk = || {
            compute(
                &archive,
                &current,
                &[scored("a", 10.0, 50.0)],
                &t(),
                true,
                vec![],
            )
        };
        assert_eq!(mk(), mk());
    }

    #[test]
    fn days_between_is_signed_and_handles_unparseable_dates() {
        assert!((days_between("2026-09-10", "2026-09-17").unwrap() - 7.0).abs() < 1e-9);
        assert!((days_between("2026-09-17", "2026-09-10").unwrap() + 7.0).abs() < 1e-9);
        assert!(days_between("not-a-date", "2026-09-17").is_none());
    }
    // ---- doctor: missing-day detection ----------------------------------

    fn doc_row(date: &str) -> TrendPoint {
        TrendPoint {
            date: date.into(),
            generated_at: format!("{date}T20:33:00Z"),
            composite: 40.0,
            coverage: 1.0,
            phase: "mid".into(),
            methodology_version: "2.5".into(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        }
    }

    #[test]
    fn doctor_reports_the_exact_missing_day() {
        // The MEASURED case: 2026-09-24 has no row because the host was off across
        // the timer slot.
        let rows = vec![
            doc_row("2026-09-23"),
            doc_row("2026-09-25"),
            doc_row("2026-09-26"),
        ];
        let missing = missing_dates(&rows, "2026-09-26", 4);
        assert_eq!(
            missing,
            vec!["2026-09-24"],
            "must name the exact missing day"
        );
    }

    #[test]
    fn doctor_does_not_report_a_present_today_as_missing() {
        // A TWO-day window covers 09-26 and 09-25 only. (The first version of this
        // test asked for 3 days having supplied only two rows, and correctly failed:
        // 09-24 really was missing. The code was right and my expectation was wrong
        // — the same class of mistake as the leap-day date assertion earlier.)
        let rows = vec![doc_row("2026-09-25"), doc_row("2026-09-26")];
        let missing = missing_dates(&rows, "2026-09-26", 2);
        assert!(
            missing.is_empty(),
            "a present day must not be missing: {missing:?}"
        );
    }

    #[test]
    fn doctor_reports_a_full_window_as_complete() {
        let rows = vec![
            doc_row("2026-09-24"),
            doc_row("2026-09-25"),
            doc_row("2026-09-26"),
        ];
        assert!(missing_dates(&rows, "2026-09-26", 3).is_empty());
    }

    #[test]
    fn doctor_treats_a_duplicate_date_as_present() {
        let rows = vec![doc_row("2026-09-26"), doc_row("2026-09-26")];
        assert!(missing_dates(&rows, "2026-09-26", 1).is_empty());
    }

    #[test]
    fn doctor_reports_an_empty_archive_as_everyday_missing_not_as_success() {
        // The failure this guards: an empty archive reading as "no problems found".
        let rows: Vec<TrendPoint> = vec![];
        assert_eq!(missing_dates(&rows, "2026-09-26", 5).len(), 5);
    }

    #[test]
    fn doctor_yields_nothing_for_an_unparseable_today() {
        let rows = vec![doc_row("2026-09-26")];
        assert!(missing_dates(&rows, "nonsense", 5).is_empty());
    }

    #[test]
    fn doctor_spans_a_month_boundary_correctly() {
        let rows = vec![doc_row("2026-10-01"), doc_row("2026-09-30")];
        assert_eq!(missing_dates(&rows, "2026-10-01", 3), vec!["2026-09-29"]);
    }

    // -----------------------------------------------------------------------
    // Freshness
    // -----------------------------------------------------------------------

    /// A point carrying explicit per-indicator stresses.
    fn fp(date: &str, stresses: &[(&str, f64)]) -> TrendPoint {
        let mut p = point(date, 40.0, 1.0, "mid");
        p.stresses = stresses
            .iter()
            .map(|(k, v)| ((*k).to_string(), *v))
            .collect();
        p
    }

    fn reading(id: &str, weight: f64, stress: f64) -> IndicatorReading {
        scored(id, weight, stress)
    }

    #[test]
    fn freshness_splits_live_from_frozen_weight() {
        // `moved` changes today; `still` has held its value for eight days.
        let archive = vec![
            fp("2026-10-05", &[("moved", 10.0), ("still", 30.0)]),
            fp("2026-10-08", &[("moved", 10.0), ("still", 30.0)]),
        ];
        let readings = vec![reading("moved", 10.0, 55.0), reading("still", 30.0, 30.0)];
        let f = freshness(&archive, &readings, "2026-10-15", 7);

        assert_eq!(f.live_indicators, 1, "only `moved` changed today");
        assert_eq!(f.frozen_indicators, 1);
        assert!((f.live_weight - 10.0).abs() < 1e-9, "{}", f.live_weight);
        assert!((f.frozen_weight - 30.0).abs() < 1e-9, "{}", f.frozen_weight);
        assert!((f.total_weight - 40.0).abs() < 1e-9);
        assert_eq!(f.oldest_change.as_deref(), Some("2026-10-05"));
        assert_eq!(f.frozen_ids, vec!["still".to_string()]);
    }

    #[test]
    fn freshness_reports_an_unchanged_indicator_at_the_earliest_date_we_hold() {
        // THE FAILURE THIS GUARDS: an indicator that has never moved being omitted, which
        // would make the score look more live than it is.
        let archive = vec![
            fp("2026-09-01", &[("dead", 20.0)]),
            fp("2026-09-20", &[("dead", 20.0)]),
        ];
        let readings = vec![reading("dead", 20.0, 20.0)];
        let f = freshness(&archive, &readings, "2026-10-15", 7);

        assert_eq!(f.live_indicators, 0);
        assert_eq!(f.frozen_indicators, 1);
        assert!((f.frozen_weight - 20.0).abs() < 1e-9);
        assert_eq!(
            f.oldest_change.as_deref(),
            Some("2026-09-01"),
            "an never-moving indicator must be dated from the start of the record, not dropped"
        );
    }

    #[test]
    fn freshness_does_not_compare_a_rerun_against_itself() {
        // THE TRAP, and the FALSIFICATION THAT SHOWED THE FIRST VERSION WAS VACUOUS.
        //
        // The first version used a two-day-old archive and asserted that a change made today
        // counted as live. Removing the same-day drop entirely left it PASSING — the walk
        // compares values, so it stepped past the identical twin and found the change anyway.
        // The test could not fail on the thing it named.
        //
        // The case where the same-day drop actually changes the answer is the FIRST day of the
        // record. Without the drop, a re-run on the only archived date is compared against
        // itself, every indicator reads unchanged, the never-changed floor dates it to TODAY,
        // and the run is reported as fully live when there is no history at all. That is the
        // observable this asserts, and it is the one that moves.
        let archive = vec![fp("2026-10-15", &[("a", 10.0)])]; // only entry is today, unchanged
        let readings = vec![reading("a", 10.0, 10.0)];
        let f = freshness(&archive, &readings, "2026-10-15", 7);

        assert_eq!(
            f.live_indicators, 0,
            "a re-run with no earlier day must not be reported as live"
        );
        assert!(
            f.oldest_change.is_none(),
            "with no earlier day there is no change to date: {:?}",
            f.oldest_change
        );
        assert!(
            (f.frozen_weight - 10.0).abs() < 1e-9,
            "all weight must read frozen, not live: {}",
            f.frozen_weight
        );
    }

    #[test]
    fn freshness_does_not_compare_a_rerun_against_itself_when_a_change_is_real() {
        // The complement, so the fix above cannot be satisfied by freezing everything: when
        // the previous DAY differs, a re-run must still count its change as live.
        let archive = vec![
            fp("2026-10-13", &[("a", 10.0)]),
            fp("2026-10-15", &[("a", 77.0)]), // an earlier run TODAY, already at the new value
        ];
        let readings = vec![reading("a", 10.0, 77.0)];
        let f = freshness(&archive, &readings, "2026-10-15", 7);

        assert_eq!(f.live_indicators, 1);
        assert_eq!(f.newest_change.as_deref(), Some("2026-10-15"));
    }

    #[test]
    fn freshness_claims_nothing_when_there_is_no_history() {
        // With no prior day there is nothing to compare against, so no indicator may be
        // called live and no oldest-date may be invented.
        let readings = vec![reading("a", 10.0, 50.0)];
        let f = freshness(&[], &readings, "2026-10-15", 7);

        assert_eq!(f.live_indicators, 0);
        assert_eq!(f.frozen_indicators, 1);
        assert!(f.newest_change.is_none());
        assert!(f.oldest_change.is_none());
        assert!((f.frozen_weight - 10.0).abs() < 1e-9);
    }

    #[test]
    fn freshness_excludes_weight_zero_declared_blind_spots() {
        // `public_attention` is declared at weight 0 and never scored. Counting it would
        // inflate the indicator COUNT, which is what a reader uses to judge how much of the
        // model is live.
        //
        // THE FIRST VERSION ASSERTED THE WRONG OBSERVABLE: it checked `total_weight == 10.0`,
        // and a weight-0 entry cannot change a sum (0 * x == 0), so removing the exclusion left
        // the test PASSING. Falsification caught it. The observable that moves is the count.
        let archive = vec![fp("2026-10-05", &[("a", 10.0)])];
        let readings = vec![reading("a", 10.0, 10.0), reading("blind", 0.0, 10.0)];
        let f = freshness(&archive, &readings, "2026-10-15", 7);

        assert!(
            (f.total_weight - 10.0).abs() < 1e-9,
            "weight-0 must not enter the total: {}",
            f.total_weight
        );
        assert_eq!(
            f.live_indicators + f.frozen_indicators,
            1,
            "only the scored indicator may be counted; a weight-0 blind spot must not appear"
        );
        assert!(
            !f.frozen_ids.iter().any(|id| id == "blind"),
            "a declared blind spot must never be listed as a frozen input: {:?}",
            f.frozen_ids
        );
    }

    // -----------------------------------------------------------------------
    // Velocity
    // -----------------------------------------------------------------------

    #[test]
    fn a_session_channel_is_compared_window_mean_to_window_mean() {
        // THE DEFECT THIS GUARDS. `cohort_velocity` scores ONE session, but `velocity` diffed every
        // channel endpoint to endpoint. Measured 2026-12-12: the baseline day was a -6.9% rout and the
        // current day was flat at -0.03%, so the report published "largest faller: cohort_velocity
        // -52.0 stress (-1.41 on the score)" — 48% of the week's gross movement — with no trend behind
        // it. The window's own readings ran 86.8, 86.8, 86.8, 59.9, 9.4, 54.8, 79.9, 34.8.
        //
        // Fixture: the prior window is flat at 70, the baseline day alone reads 100, and the current
        // window means 58.3 with today at 50. An endpoint diff says -50; the like-for-like answer is
        // -11.7. The two disagree in magnitude AND would disagree in sign whenever the baseline day
        // happens to be the outlier, which is exactly the 2026-12-12 case.
        let archive = vec![
            fp("2026-11-02", &[("session_ch", 70.0)]),
            fp("2026-11-03", &[("session_ch", 70.0)]),
            fp("2026-11-04", &[("session_ch", 70.0)]),
            fp("2026-11-05", &[("session_ch", 70.0)]),
            fp("2026-11-06", &[("session_ch", 70.0)]),
            fp("2026-11-09", &[("session_ch", 70.0)]),
            fp("2026-11-10", &[("session_ch", 70.0)]),
            fp("2026-11-11", &[("session_ch", 70.0)]),
            fp("2026-11-12", &[("session_ch", 100.0)]), // the qualifying baseline — an outlier day
            fp("2026-11-13", &[("session_ch", 80.0)]),
            fp("2026-11-16", &[("session_ch", 20.0)]),
            fp("2026-11-17", &[("session_ch", 50.0)]),
            fp("2026-11-18", &[("session_ch", 50.0)]),
            fp("2026-11-19", &[("session_ch", 50.0)]),
        ];
        let readings = vec![reading("session_ch", 6.0, 50.0)];
        let v = velocity(
            &archive,
            &readings,
            "2026-11-19",
            7,
            METHOD,
            &["session_ch"],
        );

        assert_eq!(v.absent, Vec::<String>::new(), "both windows hold readings");
        let m = &v.movers[0];
        assert_eq!(
            m.basis.as_deref(),
            Some("window_mean"),
            "the basis must travel with the mover: {:?}",
            m
        );
        assert!((m.from - 70.0).abs() < 1e-9, "prior mean: {}", m.from);
        assert!(
            (m.to - 350.0 / 6.0).abs() < 1e-9,
            "current mean: {}",
            m.to
        );
        assert!(
            (m.delta - (350.0 / 6.0 - 70.0)).abs() < 1e-9,
            "delta is mean minus mean: {}",
            m.delta
        );
        assert!(
            (m.delta + 50.0).abs() > 1.0,
            "an endpoint diff would have said -50; that is the number this test exists to forbid"
        );
    }

    #[test]
    fn a_session_channel_with_no_prior_window_is_absent_not_endpoint_diffed() {
        // The other half of the rule: when the comparison window holds no readings, the channel is
        // NAMED as absent rather than measured against the one baseline day. Falling back to the
        // endpoint diff would reintroduce the defect in a quieter form on every young archive.
        let archive = vec![
            fp("2026-11-02", &[("other", 40.0), ("session_ch", 30.0)]), // baseline carries a value for
            // BOTH channels on purpose: without one, the endpoint fallback would report `absent`
            // for the ordinary reason (no baseline) and this test would pass while guarding nothing.
            // Measured: with the session branch disabled, this fixture is the only thing that
            // distinguishes refusal from fallback.
            fp("2026-11-17", &[("session_ch", 80.0), ("other", 40.0)]),
            fp("2026-11-18", &[("session_ch", 20.0), ("other", 40.0)]),
            fp("2026-11-19", &[("session_ch", 50.0), ("other", 50.0)]),
        ];
        let readings = vec![
            reading("session_ch", 6.0, 50.0),
            reading("other", 10.0, 50.0),
        ];
        let v = velocity(
            &archive,
            &readings,
            "2026-11-19",
            7,
            METHOD,
            &["session_ch"],
        );

        assert_eq!(v.absent, vec!["session_ch".to_string()]);
        assert!(
            v.movers.iter().all(|m| m.id != "session_ch"),
            "no session mover may be produced from one day: {:?}",
            v.movers
        );
        // A channel that is NOT a session channel keeps the endpoint basis.
        let other = v.movers.iter().find(|m| m.id == "other").expect("other");
        assert_eq!(other.basis, None);
        assert!((other.delta - 10.0).abs() < 1e-9);
    }

    #[test]
    fn velocity_separates_gross_from_net_when_channels_oppose() {
        // THE WHOLE POINT OF THE MEASURE. Two channels moving hard in opposite directions produce a
        // small net and a large gross. Reporting only the net — which is what the composite does — makes
        // that read as "nothing is happening", when in fact the largest single recent move in this model
        // (+19.6 stress points on volatility, 2026-10-16) sat behind a composite change of +0.13.
        //
        // THE FIRST VERSION OF THIS TEST WAS WRONG IN TWO WAYS, both caught by running it: it dated the
        // baseline one day back while the code correctly demands a baseline at least the full window old,
        // and its riser/faller figures gave a gross/net ratio of 2 rather than the near-cancellation the
        // test claimed. The fixture was fixed, not the code.
        let archive = vec![fp(
            "2026-10-01", // 15 days before today: qualifies for a 7-day window
            &[("riser", 10.0), ("faller", 40.0)],
        )];
        let readings = vec![
            reading("riser", 10.0, 40.0),  // +30 stress
            reading("faller", 10.0, 10.0), // -30 stress
        ];
        let v = velocity(&archive, &readings, "2026-10-16", 7, METHOD, &[]);

        assert_eq!(v.since.as_deref(), Some("2026-10-01"));
        // each contribution = 10 * delta / 20
        assert!(
            v.net.abs() < 1e-9,
            "equal and opposite moves must cancel to zero: net {}",
            v.net
        );
        assert!(
            (v.gross - 30.0).abs() < 1e-9,
            "the gross must still show the full movement: gross {}",
            v.gross
        );
        assert!(
            v.gross > 10.0 * v.net.abs(),
            "gross must dwarf a cancelled net: gross {} net {}",
            v.gross,
            v.net
        );
        // the largest mover by ABSOLUTE contribution is one of them, and BOTH sides are listed
        assert!(v.movers[0].delta.abs() > 0.0);
        assert!(
            v.movers.iter().any(|m| m.delta > 0.0) && v.movers.iter().any(|m| m.delta < 0.0),
            "a two-sided move must list both sides: {:?}",
            v.movers
        );
    }

    #[test]
    fn velocity_reports_no_history_as_UNKNOWN_rather_than_as_calm() {
        // An empty archive yields no movement figure. Returning net = 0.0 with a baseline date would
        // claim "nothing moved", which is a measurement this code never took — and it is the reassuring
        // direction to fail in, which is the dangerous one.
        let readings = vec![reading("a", 10.0, 50.0)];
        let v = velocity(&[], &readings, "2026-10-16", 7, METHOD, &[]);

        assert!(v.since.is_none(), "no baseline may be invented");
        assert!(v.movers.is_empty());
        assert!((v.net - 0.0).abs() < 1e-9);
        assert!((v.gross - 0.0).abs() < 1e-9);
        assert_eq!(
            v.absent,
            vec!["a".to_string()],
            "the indicator is not 'unchanged', it is unmeasured"
        );
    }

    #[test]
    fn velocity_names_indicators_absent_at_the_window_start() {
        // An input with no value at the baseline is not a stable input. Counting it as unchanged would
        // understate the movement; counting it as zero would fabricate one. It is excluded and NAMED.
        let archive = vec![
            fp("2026-10-01", &[("present", 10.0)]), // `new_one` does not exist yet
            fp("2026-10-15", &[("present", 10.0), ("new_one", 80.0)]),
        ];
        let readings = vec![
            reading("present", 10.0, 10.0),
            reading("new_one", 10.0, 80.0),
        ];
        let v = velocity(&archive, &readings, "2026-10-16", 7, METHOD, &[]);

        assert_eq!(v.absent, vec!["new_one".to_string()]);
        assert!(
            v.movers.iter().all(|m| m.id == "present"),
            "only the indicator with a baseline may contribute: {:?}",
            v.movers
        );
    }

    #[test]
    fn a_baseline_recorded_under_another_methodology_is_refused() {
        // Measured 2026-11-11: the report described "the inputs moved over the last 7 days" using a
        // baseline recorded under 3.2/3.4, two days after a reweighting that moved the composite about
        // three points on its own. The movement being described was partly the model. `trend` already
        // refused this comparison; the velocity window did not.
        let archive = vec![
            point_v("2026-10-01", 40.0, 1.0, "mid", "3.2"),
            point_v("2026-10-02", 41.0, 1.0, "mid", "3.2"),
        ];
        let readings = vec![scored("volatility", 8.0, 50.0)];
        let v = velocity(&archive, &readings, "2026-10-16", 7, "3.5", &[]);
        assert!(
            v.since.is_none(),
            "an older run under another methodology must not serve as the baseline"
        );
        let reason = v.reason.clone().unwrap_or_default();
        assert!(
            reason.contains("methodology"),
            "the refusal must name the reason: {reason}"
        );

        // Same archive, same version: now it compares.
        let v2 = velocity(&archive, &readings, "2026-10-16", 7, "3.2", &[]);
        assert_eq!(v2.since.as_deref(), Some("2026-10-02"));
        assert!(v2.reason.is_none());
    }

    #[test]
    fn velocity_measures_from_at_least_the_full_window_back() {
        // The baseline must be at least `window_days` old. A one-day re-run would otherwise be measured
        // against yesterday and reported as "the last 7 days", understating every figure.
        let archive = vec![
            fp("2026-10-05", &[("a", 0.0)]),  // 11 days before today, qualifies
            fp("2026-10-15", &[("a", 30.0)]), // 1 day before today, must NOT be used for a 7-day window
        ];
        let readings = vec![reading("a", 10.0, 30.0)];
        let v = velocity(&archive, &readings, "2026-10-16", 7, METHOD, &[]);

        assert_eq!(
            v.since.as_deref(),
            Some("2026-10-05"),
            "a 7-day window must not be measured from yesterday"
        );
        assert!(
            (v.movers[0].delta - 30.0).abs() < 1e-9,
            "delta measured from the qualifying baseline: {}",
            v.movers[0].delta
        );
    }
}
