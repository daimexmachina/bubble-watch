//! Core data model. Every number that reaches the report carries provenance or
//! is explicitly marked unavailable — there is no third state.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where a number came from. Attached to every scored value.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Provenance {
    pub source: String,
    /// Exact endpoint or series id, so a reader can re-fetch the same datum.
    pub endpoint: String,
    /// Date the datum refers to.
    pub as_of: String,
    /// Date/time we retrieved it.
    pub retrieved_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Point {
    pub date: String,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Series {
    pub provenance: Provenance,
    pub points: Vec<Point>,
}

impl Series {
    pub fn last(&self) -> Option<&Point> {
        self.points.last()
    }
    pub fn latest_value(&self) -> Option<f64> {
        self.last().map(|p| p.value)
    }
    pub fn values(&self) -> Vec<f64> {
        self.points.iter().map(|p| p.value).collect()
    }
}

/// A single fact pulled from an SEC XBRL company-concept endpoint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EdgarFact {
    pub tag: String,
    pub start: String,
    pub end: String,
    pub val: f64,
    pub form: String,
    pub filed: String,
    /// Duration in days, used to distinguish quarterly from annual facts.
    pub days: i64,
}

/// The set of fundamentals needed for one company in the cohort.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CompanyFacts {
    pub cik: String,
    pub name: String,
    /// Quarterly capital-expenditure facts, newest last.
    pub capex: Vec<EdgarFact>,
    pub cfo: Vec<EdgarFact>,
    pub revenue: Vec<EdgarFact>,
    pub shares: Vec<EdgarFact>,
    pub debt: Vec<EdgarFact>,
    /// Cash paid to repurchase common stock (cash-flow statement).
    pub buyback: Vec<EdgarFact>,
    /// Cash received from issuing common stock. Genuinely absent for filers that
    /// do not issue equity (AMZN), which is a gap and not a zero.
    pub issuance: Vec<EdgarFact>,
    /// Operating lease liability (point in time).
    pub lease: Vec<EdgarFact>,
    /// Unconditional purchase obligations. Absent for filers that do not disclose
    /// them (MSFT), which is a gap and never a zero.
    pub purchase_obligation: Vec<EdgarFact>,
    /// Remaining performance obligation: contracted revenue not yet recognised.
    /// Absent entirely for META, which is a gap and never a decline.
    pub rpo: Vec<EdgarFact>,
    /// Contract liability / deferred revenue: cash billed but not yet recognised.
    /// The contrast with `rpo` is what reveals whether backlog converts to cash.
    pub deferred_revenue: Vec<EdgarFact>,
    /// Annual depreciation, for the useful-life test.
    pub depreciation: Vec<EdgarFact>,
    /// Gross property, plant and equipment. UNRELIABLE across this cohort — always
    /// pass through `series_health` before use.
    pub ppe_gross: Vec<EdgarFact>,
    /// Long-term debt maturing within 1, 2 and 3 years, indexed 0..2.
    pub debt_due: [Vec<EdgarFact>; 3],
    /// Long-term debt maturing after five years.
    pub debt_due_after: Vec<EdgarFact>,
}

impl CompanyFacts {
    /// Trailing-twelve-month sum of a quarterly fact series.
    ///
    /// Sums the four most recent non-overlapping quarters. Falls back to the
    /// most recent annual (10-K) fact when there are not yet four quarters —
    /// and reports which basis was used, so the caller can be honest about it.
    pub fn ttm(facts: &[EdgarFact]) -> Option<(f64, TtmBasis)> {
        // Prefer true quarter-length facts (~80-100 days).
        let mut quarters: Vec<&EdgarFact> = facts
            .iter()
            .filter(|f| (80..=100).contains(&f.days))
            .collect();
        quarters.sort_by(|a, b| a.end.cmp(&b.end));

        // Walk backwards taking non-overlapping quarters.
        let mut chosen: Vec<&EdgarFact> = Vec::new();
        let mut cursor: Option<String> = None;
        for f in quarters.iter().rev() {
            match &cursor {
                None => chosen.push(f),
                Some(c) => {
                    if f.end.as_str() < c.as_str() {
                        chosen.push(f);
                    }
                }
            }
            cursor = Some(f.end.clone());
        }
        if chosen.len() >= 4 {
            let sum: f64 = chosen.iter().take(4).map(|f| f.val).sum();
            return Some((sum, TtmBasis::FourQuarters));
        }

        // Fall back to the most recent annual fact.
        let mut annuals: Vec<&EdgarFact> = facts
            .iter()
            .filter(|f| (350..=380).contains(&f.days))
            .collect();
        annuals.sort_by(|a, b| a.end.cmp(&b.end));
        annuals.last().map(|f| (f.val, TtmBasis::AnnualFallback))
    }

    /// Deduplicate facts by period end, keeping one per date, sorted ascending.
    ///
    /// EDGAR returns the SAME fact once per filing that repeats it (10-K, then
    /// 10-K/A), so a raw series contains duplicates that silently distort any
    /// first-versus-last comparison. AAPL's FY2018 depreciation appears twice.
    pub fn dedup_by_end(facts: &[EdgarFact]) -> Vec<EdgarFact> {
        let mut seen: std::collections::BTreeMap<&str, &EdgarFact> =
            std::collections::BTreeMap::new();
        for f in facts {
            seen.insert(f.end.as_str(), f);
        }
        seen.into_values().cloned().collect()
    }

    /// Trailing-twelve-month sum as of `offset_q` quarters back from the latest.
    ///
    /// `offset_q = 0` is the ordinary TTM. `offset_q = 4` gives the TTM a year
    /// earlier, which is what makes a year-over-year comparison of aggregates
    /// possible without refetching anything. Returns None when there is not enough
    /// history rather than summing a shorter window and mislabelling it.
    /// Deduplicate facts by period end, keeping one per date, sorted ascending.
    ///
    /// EDGAR returns the SAME fact once per filing that repeats it (10-K, then
    /// 10-K/A), so a raw series contains duplicates that silently distort any
    /// first-versus-last comparison. AAPL's FY2018 depreciation appears twice.

    /// Trailing-twelve-month sum as of `offset_q` quarters back from the latest.
    ///
    /// `offset_q = 0` is the ordinary TTM. `offset_q = 4` gives the TTM a year
    /// earlier, which is what makes a year-over-year comparison of aggregates
    /// possible without refetching anything.
    ///
    /// Selection matches `ttm` exactly: walk backwards taking NON-OVERLAPPING
    /// quarters, detected by comparing each candidate's END against the running
    /// cursor's START. A plain end-to-end contiguity test is wrong here because
    /// filers such as MSFT report BOTH quarterly and cumulative year-to-date
    /// figures, so two facts legitimately sit six months apart in a series that is
    /// still a valid quarterly sequence. Rejecting those windows made the
    /// year-over-year comparison unavailable for half the cohort.
    ///
    /// Returns None when there genuinely is not enough history, rather than summing
    /// a shorter window and mislabelling it.
    pub fn ttm_at_offset(facts: &[EdgarFact], offset_q: usize) -> Option<(f64, TtmBasis)> {
        let mut quarters: Vec<&EdgarFact> = facts
            .iter()
            .filter(|f| (80..=100).contains(&f.days))
            .collect();
        quarters.sort_by(|a, b| a.end.cmp(&b.end));

        // Take non-overlapping quarters walking backwards, skipping the first
        // `offset_q` of them.
        let mut chosen: Vec<&EdgarFact> = Vec::new();
        let mut cursor_start: Option<String> = None;
        for f in quarters.iter().rev() {
            match &cursor_start {
                None => {
                    // The most recent quarter: always eligible.
                    if offset_q == 0 || chosen.len() < offset_q {
                        chosen.push(f);
                        cursor_start = Some(f.start.clone());
                    }
                }
                Some(cs) => {
                    // Non-overlapping means it ENDS before the cursor STARTS. Using
                    // the start rather than the end is what lets a quarterly fact
                    // follow a cumulative one correctly.
                    if f.end.as_str() < cs.as_str() && chosen.len() < offset_q + 4 {
                        chosen.push(f);
                        cursor_start = Some(f.start.clone());
                    }
                }
            }
            if chosen.len() >= offset_q + 4 {
                break;
            }
        }
        if chosen.len() < offset_q + 4 {
            return None;
        }
        Some((chosen.iter().map(|f| f.val).sum(), TtmBasis::FourQuarters))
    }

    /// Most recent fact of any duration, for point-in-time series like shares.
    pub fn latest(facts: &[EdgarFact]) -> Option<&EdgarFact> {
        facts.iter().max_by(|a, b| a.end.cmp(&b.end))
    }

    /// The balance-sheet value of a point-in-time series as of `as_of`, refusing
    /// stale or implausible observations.
    ///
    /// Why this exists as a named function rather than a `latest()` call: ORCL
    /// publishes `LongTermDebt` as a single stale fact ending 2022-05-31 with a
    /// value of 0.0. Taking the latest fact would report Oracle — the most
    /// leveraged company in the cohort — as carrying no debt.
    ///
    /// A value is rejected when:
    ///   * it is older than `max_age_days` relative to `as_of` (a stale series is
    ///     not an observation of the present); or
    ///   * it is exactly zero (no large filer has zero long-term debt, so a zero
    ///     almost always means a different concept or a placeholder).
    ///
    /// Rejection returns `None`, which the caller must render as unavailable — not
    /// as zero. Returns the fact and a reason string when rejected, so the caller
    /// can say WHY rather than silently dropping the filer.
    pub fn point_in_time<'a>(
        facts: &'a [EdgarFact],
        as_of: &str,
        max_age_days: i64,
    ) -> Result<&'a EdgarFact, String> {
        let Some(f) = facts.iter().max_by(|a, b| a.end.cmp(&b.end)) else {
            return Err("no facts reported under this concept".into());
        };
        let age = crate::sources::edgar::days_between(&f.end, as_of);
        if age > max_age_days {
            return Err(format!(
                "latest reported value is stale: {} is {} days before {}",
                f.end, age, as_of
            ));
        }
        if f.val == 0.0 {
            return Err(format!(
                "latest reported value is exactly zero at {}, which for this concept indicates a \
                 wrong tag rather than an absence of debt",
                f.end
            ));
        }
        Ok(f)
    }

    /// Why a stock-based series is unusable, as a machine-readable code plus a
    /// human reason.
    ///
    /// Every variant here was observed live on the real cohort. A naive
    /// implementation emits a number for all of them and produces false positives:
    /// on gross PP&E alone, 4 of 9 companies fail.
    pub fn series_health(
        facts: &[EdgarFact],
        as_of: &str,
        min_annual_facts: usize,
        max_gap_days: i64,
        max_stale_days: i64,
        max_single_period_growth: f64,
    ) -> Result<(), String> {
        if facts.len() < min_annual_facts {
            return Err(format!(
                "THIN: only {} observation(s), fewer than the {} required",
                facts.len(),
                min_annual_facts
            ));
        }
        let mut xs: Vec<&EdgarFact> = facts.iter().collect();
        xs.sort_by(|a, b| a.end.cmp(&b.end));

        // Recency. GOOGL's gross PP&E is 20 months stale and META's 92 months.
        let latest = xs.last().unwrap();
        let stale = crate::sources::edgar::days_between(&latest.end, as_of);
        if stale > max_stale_days {
            return Err(format!(
                "STALE: latest observation {} is {} days before {}, beyond the {} day limit",
                latest.end, stale, as_of, max_stale_days
            ));
        }

        // Continuity. AMZN's gross PP&E has a 1827-day hole, which sorted-series
        // arithmetic silently bridges as though nothing happened.
        for w in xs.windows(2) {
            let gap = crate::sources::edgar::days_between(&w[0].end, &w[1].end);
            if gap > max_gap_days {
                return Err(format!(
                    "GAP: {} days between {} and {}, beyond the {} day limit",
                    gap, w[0].end, w[1].end, max_gap_days
                ));
            }
        }

        // Definition stability. AMZN's 3.29x single-year jump is a tag definition
        // swap (PP&E-only to PP&E-including-finance-lease-ROU), not a build-out.
        for w in xs.windows(2) {
            if w[0].val > 0.0 {
                let growth = w[1].val / w[0].val;
                if growth > max_single_period_growth {
                    return Err(format!(
                        "DEFINITION_SWAP: {:.2}x growth from {} to {} exceeds the {:.2}x ceiling, \
                         which indicates the tag changed meaning rather than the business changing \
                         size",
                        growth, w[0].end, w[1].end, max_single_period_growth
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TtmBasis {
    FourQuarters,
    AnnualFallback,
}

/// Raw material collected from the network. Pure input to scoring.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Observations {
    /// Keyed by symbol, e.g. "SPX_5y_mo".
    pub yahoo: BTreeMap<String, Series>,
    /// Keyed by FRED series id.
    pub fred: BTreeMap<String, Series>,
    /// Which transport supplied each FRED series, so the report can say whether
    /// a reading came from the keyed API or the anonymous CSV fallback.
    #[serde(default)]
    pub fred_transports: BTreeMap<String, crate::sources::fred::Transport>,
    /// Keyed by ticker. Used by every indicator that describes the capex cohort.
    pub edgar: BTreeMap<String, CompanyFacts>,
    /// Peer filers fetched ONLY for the depreciation test, kept out of `edgar` so
    /// they cannot silently alter the five indicators that iterate it.
    #[serde(default)]
    pub edgar_peers: BTreeMap<String, CompanyFacts>,
    /// EDGAR AI-mention census: (form type, year, filing count). A census, not a
    /// sample, and therefore usable as a hype measure when most alternatives are
    /// samples of unclear provenance.
    #[serde(default)]
    pub ai_census: Vec<(String, u32, u64)>,
    /// Provenance for the census, so the indicator can cite it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai_census_provenance: Option<Provenance>,
    /// Cancellation ratio from EIA-860M: cancelled / (planned + cancelled), as a
    /// percentage. Stored as the formatted value the source produced so the indicator
    /// cannot silently reformat it.
    #[serde(default)]
    pub eia_ratio: Option<String>,
    /// OpenRouter daily token volume: the most recent COMPLETE day only, plus the
    /// number of rows behind it. Stored as the parsed record (not a formatted
    /// string) so the indicator cannot silently reinterpret it, and deliberately
    /// NOT the whole back-fill, which is mostly stub days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_latest_day: Option<crate::sources::openrouter::DailyTokens>,
    /// OpenRouter weekly history, oldest first, with any partial trailing week
    /// already removed by the source layer.
    #[serde(default)]
    pub openrouter_weeks: Vec<crate::sources::openrouter::DailyTokens>,
    /// When the OpenRouter data was retrieved, for provenance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub openrouter_provenance: Option<Provenance>,
    /// Ornn Compute Price Index history, oldest first, USD per GPU-hour. B200 is the
    /// current-generation chip the market watches; H100 SXM prices the residual value
    /// of the installed base. Both are kept so the indicator can score the WORST of
    /// the two rather than average one collapse against the other.
    #[serde(default)]
    pub ornn_b200: Vec<crate::sources::ornn::RentPoint>,
    #[serde(default)]
    pub ornn_h100: Vec<crate::sources::ornn::RentPoint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ornn_provenance: Option<Provenance>,
    /// Taiwan export orders (MOEA), oldest first, in US$ million.
    #[serde(default)]
    pub taiwan_export_orders: Vec<Point>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taiwan_provenance: Option<Provenance>,
    /// LBNL interconnection queue: per-year time-to-energise, oldest first.
    #[serde(default)]
    pub lbnl_years: Option<Vec<crate::sources::lbnl::EnergisationYear>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lbnl_provenance: Option<Provenance>,
    /// Federal Register BIS document count over the trailing year, for the
    /// export-control falsifier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bis_year_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bis_latest_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bis_provenance: Option<Provenance>,
    /// GDELT news-coverage VOLUME for the data-centre moratorium query, daily,
    /// oldest first. This is a SHARE of all coverage, not a count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gdelt_volume: Option<Vec<crate::sources::gdelt::TimelinePoint>>,
    /// GDELT news TONE for the "AI bubble" query, daily, oldest first. Negative is
    /// hostile. Stored and reported, but deliberately NOT scored: whether this
    /// LEADS a repricing or FOLLOWS it is unresolved, and scoring a lagging series
    /// would be worse than not scoring it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gdelt_tone: Option<Vec<crate::sources::gdelt::TimelinePoint>>,

    /// News volume for data-centre plans being WITHDRAWN — the local opposition layer.
    ///
    /// Added 2026-10-16. `opposition_pressure` measures court filings and they FELL 17% year over year,
    /// while $260bn of US data-centre projects were called off in 2026 at the local permitting stage,
    /// where no docket exists. This series is the free, keyless proxy for the layer the model had
    /// declared a blind spot.
    #[serde(default)]
    pub gdelt_withdrawn: Option<Vec<crate::sources::gdelt::TimelinePoint>>,

    /// Polymarket's implied probability, in percent, that the Democratic Party controls the House and
    /// the Senate after the 2026 midterms. Two calls, keyless.
    ///
    /// FORWARD-LOOKING, unlike everything else in this model: every other channel reports a state that
    /// has happened. That is a deliberate exception, recorded so it is not mistaken for a measurement of
    /// the present.
    #[serde(default)]
    pub policy_house_dem: Option<f64>,
    #[serde(default)]
    pub policy_senate_dem: Option<f64>,

    /// Federal Register document counts mentioning "data center": trailing 90 days and trailing 365.
    ///
    /// Added 2026-11-05. `policy_house_dem` / `policy_senate_dem` RESOLVED on 2026-11-03 — a settled
    /// prediction market reads 100% and cannot move again — so the political channel needed a realised
    /// successor. These two counts are the realised quantity: what federal agencies actually published.
    /// Two windows rather than one so the channel can read ACCELERATION (the 90-day rate against the
    /// year's rate) instead of a raw level whose scale would have to be invented.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fr_dc_90d: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fr_dc_365d: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fr_dc_provenance: Option<Provenance>,

    /// Public ATTENTION from Wikipedia pageviews, one entry per tracked article.
    /// UNSCORED: the indicator reading it carries weight 0, so this can never move
    /// the composite. It exists so a reader can see whether the public is looking.
    ///
    /// `default` added 2026-11-11: without it the committed observations fixture — captured before
    /// this field existed — failed to deserialise, and TEN integration tests skipped silently for
    /// weeks while reporting green. A missing field in an old fixture is not an error; an unparseable
    /// fixture is, and the test helper now fails instead of skipping.
    #[serde(default)]
    pub attention: Vec<crate::sources::wikipedia::AttentionChange>,
    /// CourtListener docket counts, year over year, one entry per tracked query.
    #[serde(default)]
    pub courtlistener: Vec<crate::sources::courtlistener::DocketChange>,
    /// INSOLVENCY dockets, kept apart from `courtlistener` on purpose.
    ///
    /// `opposition_pressure` sums every entry in `courtlistener`, so insolvency filings placed there
    /// would be scored as "organised opposition to the buildout" — a different claim about a different
    /// thing. This vector feeds `distress_events` instead, and leaves the published
    /// `opposition_pressure` meaning untouched.
    #[serde(default)]
    pub insolvency: Vec<crate::sources::courtlistener::DocketChange>,
    pub failures: Vec<SourceFailure>,
    pub retrieved_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceFailure {
    pub source: String,
    pub endpoint: String,
    pub reason: String,
}

/// What a source failure MEANS, derived from the failure's own recorded reason.
///
/// ONE AUTHOR OF THE EVENT. Until 2026-12-30 the exit message retyped the meaning from a match on
/// the reason string inside `main.rs`, and it mapped `403` → "refused for want of a CREDENTIAL".
/// The 403s that started on 2026-12-18 were EIA's edge blocking a PUBLIC .xlsx (no key is sent to
/// that URL), so for twelve days the one sentence a person acts on sent them looking for an API key
/// that does not exist — while `failures[]` in the shipped artifact quoted the server saying
/// "Access Denied". The classification lives here, next to the record it classifies, and the message
/// quotes `reason` rather than paraphrasing it.
///
/// - `credential`     — 401, or the server saying credentials were not provided. Not transient; it
///                      does not clear by itself, so it is the one class that fails the unit (exit 6).
/// - `rate-limited`   — 429. Transient by definition.
/// - `access-blocked` — 403. The server refused the REQUEST, not the credentials: a moved path, a
///                      User-Agent the edge dislikes, a geography. Not a key.
/// - `unavailable`    — anything else (timeouts, parse failures, missing files).
pub fn failure_kind(reason: &str) -> &'static str {
    let why = reason.to_ascii_lowercase();
    if why.contains("401") || why.contains("credentials were not provided") {
        "credential"
    } else if why.contains("429") {
        "rate-limited"
    } else if why.contains("403") {
        "access-blocked"
    } else {
        "unavailable"
    }
}

/// The outcome of evaluating one indicator. Two states only.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Reading {
    Scored {
        /// 0 = calm, 100 = historical extreme. Higher = more bubble-like.
        stress: f64,
        /// The underlying primitive, in `unit`.
        value: f64,
        unit: String,
        detail: String,
        provenance: Provenance,
    },
    Unavailable {
        reason: String,
    },
}

impl Reading {
    pub fn stress(&self) -> Option<f64> {
        match self {
            Reading::Scored { stress, .. } => Some(*stress),
            Reading::Unavailable { .. } => None,
        }
    }
    pub fn is_available(&self) -> bool {
        matches!(self, Reading::Scored { .. })
    }
    /// The underlying primitive, in `unit`. None when the reading is a gap.
    pub fn value(&self) -> Option<f64> {
        match self {
            Reading::Scored { value, .. } => Some(*value),
            Reading::Unavailable { .. } => None,
        }
    }
    /// The unit the primitive is expressed in. None when the reading is a gap.
    pub fn unit(&self) -> Option<&str> {
        match self {
            Reading::Scored { unit, .. } => Some(unit.as_str()),
            Reading::Unavailable { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IndicatorReading {
    pub id: String,
    pub label: String,
    /// Configured weight, before renormalization.
    pub weight: f64,
    pub rationale: String,
    pub reading: Reading,
    /// Weighted contribution to the composite, AFTER renormalization.
    /// `None` when the indicator is unavailable or has zero weight.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contribution: Option<f64>,
    /// Which sub-question this indicator answers. Carried on the reading so the
    /// sub-scores are computed from the same structs the composite uses, rather than
    /// from a parallel lookup that could drift out of sync with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnalogWindow {
    pub method: String,
    pub is_probability: bool,
    pub analogs: Vec<String>,
    pub derivation: String,
    pub caveat: String,
    /// Coarse range in months, from the band matching the composite.
    pub range_months: Option<[f64; 2]>,
    pub band: Option<String>,
    pub band_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UnavailableItem {
    pub id: String,
    pub label: String,
    pub weight: f64,
    pub reason: String,
    /// True when this channel answers a question whose darkness changes the reading's meaning
    /// (an EVENT channel), as opposed to one that merely leaves weight unmeasured.
    ///
    /// Added 2026-12-13. Weight is the wrong rank for a gap: `opposition_pressure` (w 8) outranks
    /// `distress_events` (w 6) by weight, but losing the insolvency channel is the material fact and a
    /// pageview feed going dark is not. Gaps rank criticality first, then weight.
    #[serde(default)]
    pub critical: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DataQuality {
    pub total_weight: f64,
    pub available_weight: f64,
    pub coverage: f64,
    pub unavailable: Vec<UnavailableItem>,
    /// Unavailable channels that CARRY WEIGHT — the real gaps.
    ///
    /// Added 2026-12-13. `unavailable` mixed three different facts under one count: real gaps, channels
    /// retired at a methodology bump (weight 0, weight moved rather than lost), and channels measured
    /// but deliberately unscored. The headline read "8 indicator(s) unavailable" when only 3.0 of 225
    /// weight was actually missing, which is a row count wearing the clothes of a mass. The three lists
    /// below are the split; `unavailable` is kept whole so existing consumers do not break.
    #[serde(default)]
    pub gaps: Vec<UnavailableItem>,
    /// Unavailable because RETIRED (weight 0 by a methodology decision). Not missing evidence.
    #[serde(default)]
    pub retired: Vec<UnavailableItem>,
    /// Ids that produced a reading at weight 0 — measured, deliberately unscored. Distinct from
    /// "scored": the artifact's `reading.status` says `scored` for these, which is why the list exists.
    #[serde(default)]
    pub measured_unscored: Vec<String>,
    /// Sum of `gaps` weight: what the composite is actually missing, in weight units.
    #[serde(default)]
    pub gap_weight: f64,
    /// `gap_weight` as a percentage of `total_weight`.
    #[serde(default)]
    pub gap_weight_pct: f64,
    /// Ids of CRITICAL channels that produced no reading this run.
    ///
    /// Separate from `coverage` and from `confidence` on purpose: coverage asks "how much weight
    /// answered", this asks "did a question whose darkness changes the reading go dark". Measured
    /// 2026-12-13, `confidence` read `high` through a blackout of the only channel that can see an
    /// insolvency, because 14 of 225 weight is 6% and coverage cannot rank questions.
    #[serde(default)]
    pub critical_dark: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SourceHealth {
    pub name: String,
    /// "ok" | "degraded" | "unavailable"
    pub status: String,
    pub ok_count: usize,
    pub failed_count: usize,
    pub detail: String,
}

/// One archived run, reduced to what trend computation needs. This is the
/// record written to `data/history/runs.jsonl`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrendPoint {
    /// Calendar date of the run (YYYY-MM-DD). At most one point per date is
    /// used, so intraday re-runs cannot masquerade as a longer history.
    pub date: String,
    /// Full timestamp of the run that produced this point.
    pub generated_at: String,
    pub composite: f64,
    pub coverage: f64,
    pub phase: String,
    /// The config schema_version this run was computed under.
    ///
    /// Redefining an indicator changes what the composite MEANS, so runs computed
    /// under different methodology are not comparable even at identical coverage.
    /// Defaulted for archives written before this field existed, which are
    /// treated as "1.0" by `history::methodology_of`.
    #[serde(default)]
    pub methodology_version: String,
    /// Per-indicator stress, keyed by indicator id. Empty entries are absent,
    /// never zero-filled — a missing indicator is not a stress of zero.
    #[serde(default)]
    pub stresses: BTreeMap<String, f64>,
    /// The dials this run published, keyed by sub-question id (strain, pricing, …).
    ///
    /// Added 2026-12-13, the day the pair became the headline: the archive kept the scalar and every
    /// channel, and nothing that recorded the two numbers readers are now asked to read first. Absent on
    /// runs before that date, and deliberately NOT backfilled — re-scoring history under today's config
    /// is the September-ruler error one layer up.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sub_scores: BTreeMap<String, f64>,
}

/// Direction of a measured change, with a dead-band so noise is not read as a
/// signal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Rising,
    Falling,
    Flat,
}

impl Direction {
    pub fn as_str(&self) -> &'static str {
        match self {
            Direction::Rising => "rising",
            Direction::Falling => "falling",
            Direction::Flat => "flat",
        }
    }
    /// Classify a change against the configured dead-band.
    pub fn classify(delta: f64, flat_band: f64) -> Direction {
        if delta.abs() < flat_band {
            Direction::Flat
        } else if delta > 0.0 {
            Direction::Rising
        } else {
            Direction::Falling
        }
    }
}

/// Change in one indicator since the baseline. Present only when BOTH runs
/// scored that indicator — comparing against a gap would be comparing a number
/// with a non-number.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IndicatorTrend {
    pub id: String,
    pub label: String,
    pub current_stress: f64,
    pub baseline_stress: f64,
    pub delta: f64,
    pub direction: Direction,
}

/// A composite-level change against an eligible baseline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TrendDelta {
    pub baseline_date: String,
    pub baseline_composite: f64,
    pub baseline_coverage: f64,
    pub composite_delta: f64,
    /// Elapsed days. Always present: a +4 change over 3 days and a +4 change
    /// over 400 days are different facts, so one is never reported without it.
    pub elapsed_days: f64,
    pub direction: Direction,
    pub phase_now: String,
    pub phase_then: String,
    /// True when the phase label changed, which is the event worth noticing.
    pub phase_changed: bool,
    pub indicators: Vec<IndicatorTrend>,
}

/// Direction of travel, or an explicit statement of why it could not be
/// computed. `delta: None` with a non-empty `reason` is the honest degraded
/// state — never a silently absent field.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Trend {
    /// Recorded daily points, oldest first, newest last.
    pub points: Vec<TrendPoint>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<TrendDelta>,
    /// Why no delta is available, when that is the case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Non-fatal problems found while reading the archive (e.g. a malformed
    /// line). Reported rather than swallowed.
    #[serde(default)]
    pub warnings: Vec<String>,
    /// True when the current run was appended to the archive.
    pub recorded: bool,
}

impl Trend {
    /// No history at all — used when history is disabled or unavailable.
    pub fn empty(reason: &str) -> Trend {
        Trend {
            points: Vec::new(),
            delta: None,
            reason: Some(reason.to_string()),
            warnings: Vec::new(),
            recorded: false,
        }
    }
}

/// The range the composite can actually occupy, and which phase labels are reachable inside it.
///
/// Every anchor ladder stops short of 0 and 100 on purpose, so their weighted mean cannot reach either
/// end either. Measured 2026-11-10 with all 242 weight: the composite can occupy 7.9-95.5, so "x/100" is
/// roughly honest at the ends — but across 54 recorded days it has only occupied 35.1-47.5 and has never
/// reached the late band. The empirical span is the fact worth publishing; see `Config::attainable_band`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Attainable {
    pub low: f64,
    pub high: f64,
    /// Where this reading sits inside `[low, high]`, in percent. The meaningful position of the score.
    pub position_pct: f64,
    /// Phase labels that no composite value inside the band can produce. Empty when all are reachable.
    #[serde(default)]
    pub unreachable_phases: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Report {
    pub tool: String,
    pub version: String,
    pub generated_at: String,
    pub composite: f64,
    pub coverage: f64,
    pub confidence: String,
    /// The span this composite can actually occupy, given its own anchors, and where this reading sits
    /// inside it. `None` for a config with no anchored weight. Carried because "45 out of 100" was
    /// misleading: the reachable range was 30-73 and two phase labels could never be produced.
    #[serde(default)]
    pub attainable: Option<Attainable>,
    /// The same readings scored SEPARATELY by the question they answer.
    ///
    /// CONTEXT ONLY — never an input to the composite, which is byte-identical with
    /// and without this field. Present because one number provably blends questions
    /// whose answers disagree (strain 53.3 vs pricing 25.2 on 2026-09-26, blended to
    /// 40.2), and the blend hides a real disagreement that a reader needs to see.
    #[serde(default)]
    pub sub_scores: Vec<crate::score::SubScore>,
    /// Plain-English label for each sub-question, carried so the layman summary can
    /// name them without a second config lookup that could disagree with the scores.
    /// Tuple: (key, plain, label, role).
    #[serde(default)]
    pub sub_question_labels: Vec<(String, String, String, String)>,
    /// How much of this score is LIVE, and how far back its unchanged part reaches.
    ///
    /// CONTEXT ONLY — never an input to the composite. Present because the composite blends
    /// indicators on different CADENCES, so a flat headline can mean "nothing changed" or
    /// "most of this weight cannot change until the next filing season", and those two
    /// readings demand opposite responses. Measured 2026-10-15: 55% of weight had not moved
    /// in weeks.
    #[serde(default)]
    pub freshness: Option<crate::history::Freshness>,
    /// Sources that were asked for data and did not deliver it this run.
    ///
    /// Carried in the REPORT and not only on the console, because the console is not where anyone reads
    /// this. Measured 2026-10-16: `distress_events` GAPped for days and the only record of WHY was in a
    /// log line printed by a command the daily job does not run. A reader of the document must be able to
    /// see that a number is missing because a source failed, and which source, without shell access.
    ///
    /// `default` so that a report written before this field existed still deserialises.
    #[serde(default)]
    pub failures: Vec<SourceFailure>,
    /// How fast the measured inputs are moving, and in which direction.
    ///
    /// CONTEXT ONLY — never an input to the composite. Present because every indicator here scores a
    /// LEVEL while the config instructs the reader to watch the CHANGE, so the model's largest recent
    /// deterioration (volatility +19.6 stress points in 7 days on 2026-10-16) was invisible behind a
    /// composite that moved +0.13. A weighted mean absorbs opposing moves; `net` alone hid the signal.
    #[serde(default)]
    pub velocity: Option<crate::history::Velocity>,
    pub phase: String,
    pub phase_label: String,
    pub phase_detail: String,
    /// Plain-English summary for a non-specialist. Generated from the same
    /// numbers as everything else, so it cannot drift out of sync.
    pub layman: crate::report::layman::LaymanSummary,
    pub analog: AnalogWindow,
    /// Direction of travel since an eligible baseline. CONTEXT ONLY — it never
    /// enters the composite.
    pub trend: Trend,
    /// How much of the composite's recorded HISTORY is the model changing rather than the
    /// market. CONTEXT ONLY. Present because the trend table alone shows a climbing score with
    /// nothing saying most of the climb is methodology, which is a misreading waiting to happen.
    #[serde(default)]
    pub drift: Option<crate::drift::DriftAttribution>,
    /// How far the composite sits from its nearest phase boundary, against demonstrated model
    /// drift. CONTEXT ONLY. Present because phase bands are absolute thresholds on a composite the
    /// model moves, so a label is only stable if the margin exceeds that movement.
    #[serde(default)]
    pub band_margin: Option<crate::phase::BandMargin>,
    /// Per-company exposure ranking. CONTEXT ONLY — company-level analysis never
    /// enters a market-level composite.
    #[serde(default)]
    pub exposure: Vec<crate::exposure::CompanyExposure>,
    /// Declared subjective judgment and measured-but-unscored evidence. CONTEXT ONLY,
    /// never in the composite: averaging a belief into a measurement would destroy the
    /// distinction the project rests on. Every entry names its evidence class and how it
    /// could be shown wrong.
    #[serde(default)]
    pub judgments: Vec<crate::subjective::Judgment>,
    /// Falsification tests: measurements that could show the bubble thesis is
    /// WRONG. Deliberately NOT in the composite — averaging "evidence for" and
    /// "evidence against" into one number would be a category error.
    #[serde(default)]
    pub falsifiers: Vec<crate::falsifiers::Falsifier>,
    /// GSADF explosiveness test on the price series. A different KIND of evidence
    /// from every indicator here: a formal hypothesis test rather than a
    /// hand-anchored judgement. Deliberately NOT folded into the composite, and
    /// reported even when it disagrees with the composite, because the
    /// disagreement is the informative part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explosiveness: Option<crate::gsadf::GsadfResult>,
    pub indicators: Vec<IndicatorReading>,
    pub data_quality: DataQuality,
    pub sources: Vec<SourceHealth>,
    pub headline: String,
    pub caveats: Vec<String>,
    pub disclaimer: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(end: &str, val: f64) -> EdgarFact {
        EdgarFact {
            tag: "LongTermDebt".into(),
            start: String::new(),
            end: end.into(),
            val,
            form: "10-K".into(),
            filed: end.into(),
            days: 0,
        }
    }

    #[test]
    fn point_in_time_rejects_an_exactly_zero_balance() {
        // No large filer has zero long-term debt; a zero means the tag is wrong.
        // Reporting it would make the most leveraged company look debt-free —
        // which is exactly the ORCL bug this guard exists to prevent.
        let facts = vec![fact("2026-06-30", 0.0)];
        let r = CompanyFacts::point_in_time(&facts, "2026-09-17", 200);
        assert!(r.is_err(), "an exactly-zero balance must be rejected");
        assert!(r.unwrap_err().contains("exactly zero"));
    }

    #[test]
    fn point_in_time_rejects_a_stale_series() {
        // The ORCL bug in miniature: a resolver taking the latest fact regardless
        // of age reports a years-old balance sheet as current.
        let facts = vec![fact("2022-05-31", 0.0), fact("2023-01-01", 5_000_000_000.0)];
        let r = CompanyFacts::point_in_time(&facts, "2026-09-17", 200);
        assert!(r.is_err(), "a stale series must be rejected");
        assert!(r.unwrap_err().contains("stale"));
    }

    #[test]
    fn point_in_time_accepts_a_current_non_zero_balance() {
        let facts = vec![fact("2026-05-31", 122_340_000_000.0)];
        let r = CompanyFacts::point_in_time(&facts, "2026-09-17", 200);
        assert!(r.is_ok());
        assert_eq!(r.unwrap().val, 122_340_000_000.0);
    }

    #[test]
    fn point_in_time_rejects_an_empty_series_with_a_stated_reason() {
        let empty: Vec<EdgarFact> = vec![];
        let e = CompanyFacts::point_in_time(&empty, "2026-09-17", 200).unwrap_err();
        assert!(e.contains("no facts"), "must say why, not just fail: {}", e);
    }

    #[test]
    fn point_in_time_picks_the_newest_fact_not_the_first() {
        // Ordering must not matter: EDGAR does not guarantee it.
        let facts = vec![fact("2026-05-31", 10.0), fact("2025-05-31", 999.0)];
        let r = CompanyFacts::point_in_time(&facts, "2026-09-17", 400).unwrap();
        assert_eq!(r.val, 10.0, "must take the newest, not the first listed");
    }
}
