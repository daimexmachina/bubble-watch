//! GPU rental price index — the "most important indicator in AI" that no market
//! channel in this model was reading.
//!
//! ## Why this source exists
//!
//! Every indicator in the panel measures the equity complex, credit, capex or
//! physical buildout. **None measured the price of the asset that whole complex is
//! financed against.** A GPU's rental rate is the earning power of the thing the
//! debt was raised to buy, so it is the one series that can fall while equities are
//! still calm — the mechanism runs through neocloud cash flow and residual values,
//! not through the index.
//!
//! ## Verified behaviour (probed live 2026-12-03, keyless)
//!
//! | endpoint | status | size | returns |
//! |---|---|---|---|
//! | `/api/public-index/gpu/B200/index-history` | 200 | 5,456 B | 90 daily settles, 2026-09-04 .. 2026-12-02 |
//! | `/api/public-index/gpu/H100%20SXM/index-history` | 200 | 5,450 B | 90 daily settles, same window |
//!
//! Payload shape, measured:
//!   `{"success":true,"gpu_type":"B200","access":"public-3mo",
//!     "data":[{"timestamp":"2026-09-04T04:00:00.000Z","index_value":6.38}, ...]}`
//!
//! ## The honesty constraints, all of which are reported rather than absorbed
//!
//! * The free tier is `public-3mo` and says so in the payload. **Ninety days is the
//!   whole history available**, so this source cannot see a full deflation cycle and
//!   any anchor beyond the measured range rests on a stated reference point.
//! * The index is **one vendor's** (Ornn's OCPI): a volume-weighted average of
//!   transacted neocloud rentals. Hyperscalers sell mostly on long-term contracts and
//!   are largely absent, so this reads the SPOT market, which is the marginal price.
//!   Cross-checks disagree materially — on 2026-12-03 Ornn showed B200 at $8.92/hr,
//!   SemiAnalysis at $6.62 and S&P Platts at $8.24 — so the LEVEL is vendor-dependent
//!   even though the direction is not.
//! * A missing `data` array is an error, never an empty series: an empty series would
//!   read as "rents collapsed" rather than "the source did not answer".

use crate::http::{Fetcher, UA_WEB};

/// B200 (Blackwell) hourly rental settle, OCPI-B200. The current-generation chip and
/// the one the market watches.
pub const B200_HISTORY: &str = "https://data.ornn.com/api/public-index/gpu/B200/index-history";

/// H100 SXM hourly rental settle, OCPI-H100. The previous generation — still the
/// larger installed base, and it prices the residual value of everything already bought.
/// Note the URL-encoded space: the slug is `H100 SXM`, not `H100-SXM`, and the
/// hyphenated form 404s.
pub const H100_HISTORY: &str =
    "https://data.ornn.com/api/public-index/gpu/H100%20SXM/index-history";

/// One daily settle.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RentPoint {
    /// `YYYY-MM-DD`, taken from the timestamp's date part (the feed stamps 04:00Z).
    pub date: String,
    /// USD per GPU-hour.
    pub usd_per_gpu_hour: f64,
}

/// Parse an `index-history` payload into a date-ascending series.
///
/// Rejects a non-`true` `success`, a missing/empty `data` array, and any row whose
/// value is absent, non-finite or not positive — a zero rent is not a price, it is a
/// gap wearing a number.
pub fn parse_index_history(body: &str) -> Result<Vec<RentPoint>, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("index-history unparseable: {e}"))?;

    if v.get("success").and_then(|s| s.as_bool()) != Some(true) {
        return Err(format!(
            "the payload did not report success=true: {}",
            v.get("error")
                .or_else(|| v.get("message"))
                .map(|e| e.to_string())
                .unwrap_or_else(|| "<no error field>".into())
        ));
    }

    let rows = v
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| "no `data` array in the index-history payload".to_string())?;
    if rows.is_empty() {
        return Err("the `data` array was empty — that is not a measured zero".to_string());
    }

    let mut out = Vec::new();
    for r in rows {
        let Some(ts) = r.get("timestamp").and_then(|t| t.as_str()) else {
            continue;
        };
        let Some(val) = r.get("index_value").and_then(|x| x.as_f64()) else {
            continue;
        };
        if !val.is_finite() || val <= 0.0 {
            continue;
        }
        let date = ts.split('T').next().unwrap_or(ts).to_string();
        if date.len() != 10 {
            continue;
        }
        out.push(RentPoint {
            date,
            usd_per_gpu_hour: val,
        });
    }
    if out.is_empty() {
        return Err("no usable (timestamp, index_value) rows in the payload".to_string());
    }
    out.sort_by(|a, b| a.date.cmp(&b.date));
    Ok(out)
}

/// Fetch and parse one chip's index history.
pub fn fetch_history(f: &Fetcher, url: &str) -> Result<Vec<RentPoint>, String> {
    let body = f.get(url, UA_WEB)?;
    parse_index_history(&body)
}

/// What one chip's series says today.
#[derive(Debug, Clone, PartialEq)]
pub struct RentStats {
    pub as_of: String,
    pub last: f64,
    pub days: usize,
    /// Highest settle anywhere in the available window, and when.
    pub peak: f64,
    pub peak_date: String,
    /// Percentage change over the trailing 30 days, when the window supports it.
    pub change_30d: Option<f64>,
    /// Percentage change over the trailing 7 days, when the window supports it.
    pub change_7d: Option<f64>,
    /// How far below the window peak the latest settle sits, as a negative percentage
    /// (0.0 when the latest settle IS the peak).
    pub decline_from_peak_pct: f64,
}

/// Days of history needed before a 30-day change is worth quoting.
pub const MIN_DAYS_FOR_30D: usize = 31;

/// Summarise a series. Returns `None` for an empty series rather than a zero, because
/// "no data" and "rents are free" are different claims.
pub fn stats(points: &[RentPoint]) -> Option<RentStats> {
    let last = points.last()?;
    let peak = points.iter().max_by(|a, b| {
        a.usd_per_gpu_hour
            .partial_cmp(&b.usd_per_gpu_hour)
            .unwrap_or(std::cmp::Ordering::Equal)
    })?;
    let pct_change = |lag: usize| -> Option<f64> {
        if points.len() <= lag {
            return None;
        }
        let base = points.get(points.len() - 1 - lag)?;
        if base.usd_per_gpu_hour <= 0.0 {
            return None;
        }
        Some((last.usd_per_gpu_hour / base.usd_per_gpu_hour - 1.0) * 100.0)
    };
    Some(RentStats {
        as_of: last.date.clone(),
        last: last.usd_per_gpu_hour,
        days: points.len(),
        peak: peak.usd_per_gpu_hour,
        peak_date: peak.date.clone(),
        change_30d: pct_change(30),
        change_7d: pct_change(7),
        decline_from_peak_pct: (last.usd_per_gpu_hour / peak.usd_per_gpu_hour - 1.0) * 100.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(rows: &str) -> String {
        format!(r#"{{"success":true,"gpu_type":"B200","access":"public-3mo","data":[{rows}]}}"#)
    }

    #[test]
    fn parses_the_measured_shape() {
        let body = payload(
            r#"{"timestamp":"2026-09-04T04:00:00.000Z","index_value":6.38},
               {"timestamp":"2026-12-02T05:00:00.000Z","index_value":8.92}"#,
        );
        let p = parse_index_history(&body).expect("parses");
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].date, "2026-09-04");
        assert_eq!(p[1].usd_per_gpu_hour, 8.92);
    }

    #[test]
    fn sorts_by_date_regardless_of_payload_order() {
        let body = payload(
            r#"{"timestamp":"2026-12-02T05:00:00.000Z","index_value":8.92},
               {"timestamp":"2026-09-04T04:00:00.000Z","index_value":6.38}"#,
        );
        let p = parse_index_history(&body).expect("parses");
        assert_eq!(p[0].date, "2026-09-04");
        assert_eq!(p[1].date, "2026-12-02");
    }

    #[test]
    fn a_failed_payload_is_an_error_not_an_empty_series() {
        let e = parse_index_history(r#"{"success":false,"error":"rate limited"}"#)
            .expect_err("must not parse as an empty series");
        assert!(e.contains("success"), "{e}");
    }

    #[test]
    fn an_empty_data_array_is_an_error() {
        let e = parse_index_history(r#"{"success":true,"data":[]}"#).expect_err("must error");
        assert!(e.contains("empty"), "{e}");
    }

    #[test]
    fn non_positive_and_non_finite_values_are_dropped() {
        let body = payload(
            r#"{"timestamp":"2026-09-04T04:00:00.000Z","index_value":0},
               {"timestamp":"2026-09-05T04:00:00.000Z","index_value":null},
               {"timestamp":"2026-09-06T04:00:00.000Z","index_value":6.4}"#,
        );
        let p = parse_index_history(&body).expect("one usable row survives");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].usd_per_gpu_hour, 6.4);
    }

    #[test]
    fn stats_measure_the_change_and_the_decline_from_the_peak() {
        // 40 days: flat at 10, then a settle of 8 on the last day.
        let mut pts: Vec<RentPoint> = (0..39)
            .map(|i| RentPoint {
                date: format!("2026-09-{:02}", (i % 28) + 1),
                usd_per_gpu_hour: 10.0,
            })
            .collect();
        pts.push(RentPoint {
            date: "2026-10-30".into(),
            usd_per_gpu_hour: 8.0,
        });
        // Dates above repeat, but `stats` reads position, not date.
        let s = stats(&pts).expect("stats");
        assert_eq!(s.last, 8.0);
        assert_eq!(s.peak, 10.0);
        assert!((s.decline_from_peak_pct - (-20.0)).abs() < 1e-9);
        assert!((s.change_30d.expect("30d") - (-20.0)).abs() < 1e-9);
        assert!((s.change_7d.expect("7d") - (-20.0)).abs() < 1e-9);
    }

    #[test]
    fn a_short_series_reports_no_change_rather_than_zero() {
        let pts: Vec<RentPoint> = (0..10)
            .map(|i| RentPoint {
                date: format!("2026-09-{:02}", i + 1),
                usd_per_gpu_hour: 9.0,
            })
            .collect();
        let s = stats(&pts).expect("stats");
        assert_eq!(s.change_30d, None);
        assert_eq!(s.change_7d, Some(0.0));
    }

    #[test]
    fn an_empty_series_has_no_stats() {
        assert!(stats(&[]).is_none());
    }
}
