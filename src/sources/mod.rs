//! Source registry: the only module allowed to touch the network.

pub mod census;
pub mod circularity;
pub mod courtlistener;
pub mod edgar;
pub mod eia;
pub mod federalregister;
pub mod fred;
pub mod fulltext;
pub mod gdelt;
pub mod lbnl;
pub mod nport;
pub mod openrouter;
pub mod ornn;
pub mod polymarket;
pub mod wikipedia;
pub mod yahoo;
pub mod z1;

use crate::http::Fetcher;
use crate::model::{Observations, Series, SourceFailure};
use std::collections::BTreeMap;

/// Every market series the model may want, with the range/interval each needs.
///
/// `key` is what the indicator code looks up; `symbol` is what Yahoo wants
/// (percent-encoded for indices).
pub struct YahooSpec {
    pub key: &'static str,
    pub symbol: &'static str,
    pub range: &'static str,
    pub interval: &'static str,
}

pub const YAHOO_SPECS: &[YahooSpec] = &[
    YahooSpec {
        key: "SPX_5y_mo",
        symbol: "%5EGSPC",
        range: "5y",
        interval: "1mo",
    },
    // Long monthly history for the GSADF explosiveness test. The test needs a
    // rolling window with enough observations to be meaningful, and a 5-year
    // series gives only ~40 usable windows. Max range gives decades, which is
    // what makes the test comparable to the published literature.
    YahooSpec {
        key: "SPX_MAX_mo",
        symbol: "%5EGSPC",
        range: "max",
        interval: "1mo",
    },
    YahooSpec {
        key: "SPX_1y_d",
        symbol: "%5EGSPC",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "RSP_1y_d",
        symbol: "RSP",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "SPY_1y_d",
        symbol: "SPY",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "VIX_1y_d",
        symbol: "%5EVIX",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "TNX_1y_d",
        symbol: "%5ETNX",
        range: "1y",
        interval: "1d",
    },
    // ---- THE BORROWERS, NOT THE LENDERS -------------------------------------
    // Added 2026-10-16. The model tracked the FINANCIERS of the AI buildout (ARCC, OWL, BX) and never the
    // companies doing the borrowing -- which is where the stress actually prices. Measured that day:
    // CoreWeave's 5-year CDS exceeded 1,140bps (last ~1,038, +164% year over year) on >$51bn of debt, its
    // 2031 notes yielded 15.78%, and S&P Global treats 1,000bps+ as credit DISTRESS -- while this model's
    // own `credit_hy` read "near the TIGHTEST spreads on record" (BAA10Y, 2nd percentile since 1986),
    // because BAA10Y is broad investment-grade credit and says nothing about AI-specific credit.
    //
    // These are the debt-funded operators: the "subprime tranche of the AI trade" in D.A. Davidson's
    // phrasing. They are all listed, so their stress is observable daily at no cost.
    YahooSpec {
        key: "CRWV_1y_d",
        symbol: "CRWV",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "NBIS_1y_d",
        symbol: "NBIS",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "IREN_1y_d",
        symbol: "IREN",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "APLD_1y_d",
        symbol: "APLD",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "WULF_1y_d",
        symbol: "WULF",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "CORZ_1y_d",
        symbol: "CORZ",
        range: "1y",
        interval: "1d",
    },
    // ---- CHINA: the AI complex against the broad market ----------------------
    // Reachability measured FIRST, 2026-10-27, because the obvious route does not work: Yahoo returns
    // ONE data point for the mainland indices (000688.SS STAR50, 000300.SS CSI300, 399006.SZ ChiNext)
    // at range 1y, 2y AND max, so no drawdown is computable from them; %5EHSTECH, sh000300 and
    // sh000688 are 404. The US-listed vehicles carry full daily history, so the relative measure is
    // built from those.
    YahooSpec {
        key: "CQQQ_1y_d",
        symbol: "CQQQ",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "FXI_1y_d",
        symbol: "FXI",
        range: "1y",
        interval: "1d",
    },
    // ---- THE AI MAJORS AS INDIVIDUAL NAMES ------------------------------------
    // Added 2026-10-28. Until now the model watched INDICES (SPX, RSP, SPY, VIX), ONE cohort (the six
    // debt-funded builders) and quarterly filings — so a collapse at one of the largest AI companies
    // was diluted to a ~0.5% index ripple, and two derived measures (breadth, concentration) read
    // BETTER when a mega-cap fell and the rest held. A 12% single-day fall at a major AI player is a
    // larger event for this economy than a CoreWeave drawdown, and it was the one kind of move the
    // instrument could not name.
    YahooSpec {
        key: "GOOGL_1y_d",
        symbol: "GOOGL",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "MSFT_1y_d",
        symbol: "MSFT",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "AMZN_1y_d",
        symbol: "AMZN",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "META_1y_d",
        symbol: "META",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "ORCL_1y_d",
        symbol: "ORCL",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "NVDA_1y_d",
        symbol: "NVDA",
        range: "1y",
        interval: "1d",
    },
    // ---- THE AI SUPPLY CHAIN AS INDIVIDUAL NAMES -------------------------------
    YahooSpec {
        key: "AMD_1y_d",
        symbol: "AMD",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "ARM_1y_d",
        symbol: "ARM",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "AVGO_1y_d",
        symbol: "AVGO",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "MU_1y_d",
        symbol: "MU",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "TSM_1y_d",
        symbol: "TSM",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "ASML_1y_d",
        symbol: "ASML",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "AMAT_1y_d",
        symbol: "AMAT",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "QCOM_1y_d",
        symbol: "QCOM",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "INTC_1y_d",
        symbol: "INTC",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "MRVL_1y_d",
        symbol: "MRVL",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "VRT_1y_d",
        symbol: "VRT",
        range: "1y",
        interval: "1d",
    },
    YahooSpec {
        key: "SMCI_1y_d",
        symbol: "SMCI",
        range: "1y",
        interval: "1d",
    },
];

/// FRED series the model may want. All optional by construction.
pub const FRED_SPECS: &[&str] = &[
    "BAMLH0A0HYM2",
    "BAMLC0A0CM",
    "DGS10",
    // Moody's Baa yield less the 10-year Treasury. Added because it carries
    // history from 1986 whereas the ICE BofA spreads above only start in 2023,
    // so the credit indicators otherwise have no 2000 or 2008 episode to
    // compare against.
    "BAA10Y",
    // Money-market funding pair for `funding_stress`, added 2026-10-16. Neither is an ICE series,
    // so both return their full history rather than the 3-year window the credit indices are
    // licensed down to. SOFR is the secured overnight financing rate and EFFR the effective federal
    // funds rate; the spread widens when secured funding is bid away from the administered rate,
    // which is the transmission channel the model otherwise cannot see at all.
    "SOFR",
    "EFFR",
    // Weight-0 measured channels, added 2026-10-17. `BAMLH0A3HYC` is CCC-and-lower OAS and pairs
    // with `BAMLH0A0HYM2` (already above) for `credit_tail`. `DCPF1M`/`DTB3` are the two legs of
    // `cp_funding`. `BAMLH0A3HYC` is an ICE index and so is licence-capped to ~3 years by FRED
    // itself; both funding legs return their full history. Measured 2026-10-17 via the keyed API:
    // BAMLH0A3HYC 786 rows from 2023-10-17; DCPF1M 6,074 from 1997-01-02; DTB3 18,188 from
    // 1954-01-04.
    "BAMLH0A3HYC",
    "DCPF1M",
    "DTB3",
];

/// Fetch one group of CourtListener docket queries into `obs`.
///
/// EXTRACTED SO THE TWO GROUPS CAN BE CALLED IN A DAY-DEPENDENT ORDER. CourtListener allows roughly
/// five requests per ~21 HOURS and the model wants ten (five queries x two date windows), so whichever
/// group runs first consumes the quota and everything after it is refused with 429. Before this,
/// `opposition_pressure` always ran first and `distress_events` never completed a run at all — it GAPped
/// on every reading for days, and the 7-day TTL could not help because its URLs had never once
/// succeeded, so there was nothing cached to serve. Alternating the order by CALENDAR DAY guarantees
/// each group is served every other day, instead of one group being served always and the other never.
fn fetch_court_group(
    f: &Fetcher,
    today: &str,
    queries: &[(&'static str, &'static str)],
    insolvency: bool,
    obs: &mut Observations,
) {
    for (label, query) in queries {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let source = if insolvency {
            "courtlistener-insolvency"
        } else {
            "courtlistener"
        };
        match courtlistener::year_over_year_pct(f, query, today, 365) {
            Ok(Some((pct, recent, prior))) => {
                let rec = courtlistener::DocketChange {
                    query: label.to_string(),
                    yoy_pct: pct,
                    recent_count: recent,
                    prior_count: prior,
                };
                if insolvency {
                    obs.insolvency.push(rec);
                } else {
                    obs.courtlistener.push(rec);
                }
            }
            // A zero prior window makes the percentage undefined. Reporting it as a large increase
            // would invent an explosion from a base that never existed, so it is a recorded gap.
            Ok(None) => obs.failures.push(SourceFailure {
                source: source.into(),
                endpoint: format!("{}+{}", courtlistener::SEARCH_URL, query),
                reason: if insolvency {
                    "prior-year insolvency docket count was zero, so the year-over-year change is \
                     undefined and is reported as a gap rather than as growth"
                        .into()
                } else {
                    "prior-year docket count was zero, so the year-over-year change is undefined and \
                     is reported as a gap rather than as growth"
                        .into()
                },
            }),
            Err(e) => obs.failures.push(SourceFailure {
                source: source.into(),
                endpoint: format!("{}+{}", courtlistener::SEARCH_URL, query),
                reason: e,
            }),
        }
    }
}

/// Fetch everything. Partial failure is normal and expected: the returned
/// `Observations` records what succeeded and what did not, and scoring proceeds
/// on whatever is real.
pub fn fetch_all(f: &Fetcher, offline: bool) -> Observations {
    let mut obs = Observations {
        retrieved_at: crate::now_iso8601(),
        ..Default::default()
    };

    for spec in YAHOO_SPECS {
        match yahoo::chart(f, spec.symbol, spec.range, spec.interval) {
            Ok(s) => {
                obs.yahoo.insert(spec.key.to_string(), s);
            }
            Err(e) => obs.failures.push(SourceFailure {
                source: "yahoo".into(),
                endpoint: format!("{} ({})", spec.symbol, spec.key),
                reason: e,
            }),
        }
    }

    for id in FRED_SPECS {
        match fred::series(f, id) {
            Ok((s, transport)) => {
                obs.fred.insert(id.to_string(), s);
                obs.fred_transports.insert(id.to_string(), transport);
            }
            Err(e) => obs.failures.push(SourceFailure {
                source: "fred".into(),
                endpoint: id.to_string(),
                reason: e,
            }),
        }
    }

    // Primary-market filing volume: the broad IPO wave that no per-company
    // concept can see. Stored under its own key so it can never be mistaken for
    // a ticker series.
    match fulltext::registrations(f, &crate::now_date(), 365) {
        Ok(series) => {
            obs.yahoo.insert("S1_REGISTRATIONS_1Y".to_string(), series);
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "sec-edgar-fulltext".into(),
            endpoint: "S-1 registration count, trailing 1 year".into(),
            reason: e,
        }),
    }

    // Fed Z.1 private-credit lending. One 8MB archive yields both series, so it
    // is fetched once and both columns are parsed from it.
    match z1::private_credit(f, z1::SERIES_ALL_SECTORS, "all sectors private credit") {
        Ok(series) => {
            obs.yahoo.insert("PRIVATE_CREDIT_ALL".to_string(), series);
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "fed-z1".into(),
            endpoint: format!("{} :: F4.4 {}", z1::Z1_URL, z1::SERIES_ALL_SECTORS),
            reason: e,
        }),
    }

    // Census C30 data-center construction. The only PHYSICAL, financial-market-
    // independent series in the model: dollars actually spent on steel and concrete,
    // from the government's own construction survey.
    match census::data_center(f) {
        Ok(series) => {
            obs.yahoo
                .insert("DATACENTER_CONSTRUCTION".to_string(), series);
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "census-c30".into(),
            endpoint: format!("{} :: '{}'", census::URL, census::LINE_ITEM),
            reason: e,
        }),
    }

    // EDGAR AI-mention census: a genuine census of how many filings discuss AI,
    // used as a hype measure with a long baseline. Two years are fetched so the
    // indicator can form a growth rate without hardcoding history.
    {
        let this_year = crate::now_date()[0..4].parse::<i32>().unwrap_or(2026);
        let mut census: Vec<(String, u32, u64)> = Vec::new();
        for year in [this_year - 1, this_year] {
            match fulltext::phrase_census(f, "artificial intelligence", "10-K", year) {
                Ok(n) => census.push(("10-K".to_string(), year as u32, n)),
                Err(e) => obs.failures.push(SourceFailure {
                    source: "sec-edgar-fulltext".into(),
                    endpoint: format!("10-K AI-mention census {}", year),
                    reason: e,
                }),
            }
        }
        if !census.is_empty() {
            obs.ai_census = census;
            obs.ai_census_provenance = Some(crate::model::Provenance {
                source: "sec-edgar-fulltext".into(),
                endpoint: "efts.sec.gov/LATEST/search-index forms=10-K phrase=\"artificial \
                           intelligence\""
                    .into(),
                as_of: crate::now_date(),
                retrieved_at: crate::now_iso8601(),
            });
        }
    }

    // EIA-860M planned vs cancelled generating capacity. The physical constraint on
    // the buildout is firm electricity; this measures announced generation that was
    // then abandoned, which turns before the spending does.
    match eia::planned_vs_cancelled(f) {
        Ok((planned, cancelled, ratio)) => {
            obs.yahoo.insert("EIA_PLANNED".to_string(), planned);
            obs.yahoo.insert("EIA_CANCELLED".to_string(), cancelled);
            obs.eia_ratio = Some(ratio);
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "eia-860m".into(),
            endpoint: format!(
                "{} :: Planned / Canceled or Postponed (vintage resolved at fetch time)",
                eia::archive_url_dir()
            ),
            reason: e,
        }),
    }

    // Rest-of-world holdings of US corporate equities — the previously declared
    // "unmeasurable" blind spot. Same archive, different table; the Fetcher cache
    // means the 8MB download is reused rather than repeated.
    match z1::series_from_m3(f, z1::SERIES_FOREIGN_EQUITY) {
        Ok(series) => {
            obs.yahoo.insert("FOREIGN_US_EQUITY".to_string(), series);
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "fed-z1".into(),
            endpoint: format!("{} :: M3s {}", z1::Z1_URL, z1::SERIES_FOREIGN_EQUITY),
            reason: e,
        }),
    }

    // Peer filers for the depreciation test only. Fetched into a SEPARATE map so
    // they cannot alter the five indicators that iterate `obs.edgar`.
    for (ticker, cik, name) in edgar::ACCOUNTING_PEERS {
        let cf = edgar::company(f, ticker, cik, name);
        obs.edgar_peers.insert(ticker.to_string(), cf);
    }

    for (ticker, cik, name) in edgar::COHORT {
        let cf = edgar::company(f, ticker, cik, name);
        // Record a failure when a filer yielded nothing at all, so the gap is
        // visible rather than looking like a company with no capex.
        if cf.capex.is_empty() && cf.cfo.is_empty() && cf.revenue.is_empty() {
            obs.failures.push(SourceFailure {
                source: "edgar".into(),
                endpoint: format!("CIK{} ({})", cik, ticker),
                reason: "no XBRL facts retrieved".into(),
            });
            // Deliberately DO NOT insert an empty container: presence in this
            // map must mean real facts were retrieved, otherwise a downstream
            // reader cannot tell "no data" from "no filer".
            continue;
        }
        obs.edgar.insert(ticker.to_string(), cf);
    }

    // ---- demand-side sources (added 2026-09-20) --------------------------
    //
    // These are the model's first measurements of whether AI compute is USED,
    // where the demand sits, and what constrains it. Each degrades to a gap.

    match openrouter::fetch_daily(f) {
        Ok(days) => {
            // Keep ONLY the most recent COMPLETE day. The feed back-fills
            // incompletely: on 2026-09-20 six of seven dates carried 1-10 rows
            // against 544 for the one complete day, so storing the newest date
            // unconditionally would read a stub as a demand collapse.
            let floor = days.iter().map(|d| d.model_count).max().unwrap_or(0) / 2;
            if let Some(latest) = openrouter::latest_complete_day(&days, floor.max(1)) {
                obs.openrouter_latest_day = Some(latest.clone());
                obs.openrouter_provenance = Some(crate::model::Provenance {
                    source: "openrouter".into(),
                    endpoint: openrouter::RANKINGS_MODELS.to_string(),
                    as_of: latest.date.clone(),
                    retrieved_at: obs.retrieved_at.clone(),
                });
            } else {
                obs.failures.push(SourceFailure {
                    source: "openrouter".into(),
                    endpoint: openrouter::RANKINGS_MODELS.into(),
                    reason: "no COMPLETE day in the rankings window — every date had fewer \
                             than half the maximum row count, so none is safe to read"
                        .into(),
                });
            }
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "openrouter".into(),
            endpoint: openrouter::RANKINGS_MODELS.into(),
            reason: e,
        }),
    }

    match openrouter::fetch_weekly(f) {
        Ok(weeks) => {
            // The newest week is routinely PARTIAL. This is decided by the
            // CALENDAR (how much of the week has happened), not by magnitude: a
            // magnitude threshold of 10.0 could only fire with fewer than 0.7 of 7
            // days elapsed, so it let a 2-day-old week through and reported -17%
            // deceleration where growth was +176%.
            obs.openrouter_weeks = openrouter::drop_partial_trailing_week(
                &weeks,
                &crate::now_date(),
                openrouter::WEEK_COMPLETE_DAYS,
            );
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "openrouter".into(),
            endpoint: openrouter::RANKINGS_CHART.into(),
            reason: e,
        }),
    }

    // GPU rental prices: the earning power of the asset the AI buildout is financed
    // against. Two keyless GETs, no quota. Each chip degrades to its own gap, so a
    // missing H100 does not silently turn this into a one-chip reading.
    for (url, slot, label) in [
        (ornn::B200_HISTORY, 0usize, "B200"),
        (ornn::H100_HISTORY, 1usize, "H100 SXM"),
    ] {
        match ornn::fetch_history(f, url) {
            Ok(points) => {
                let as_of = points
                    .last()
                    .map(|p| p.date.clone())
                    .unwrap_or_else(|| obs.retrieved_at.clone());
                if slot == 0 {
                    obs.ornn_b200 = points;
                } else {
                    obs.ornn_h100 = points;
                }
                obs.ornn_provenance = Some(crate::model::Provenance {
                    source: "ornn".into(),
                    endpoint: url.to_string(),
                    as_of,
                    retrieved_at: obs.retrieved_at.clone(),
                });
            }
            Err(e) => obs.failures.push(SourceFailure {
                source: "ornn".into(),
                endpoint: url.to_string(),
                reason: format!("{label} index history: {e}"),
            }),
        }
    }

    // US export-control activity. This feeds a FALSIFIER, not the composite:
    // two BIS rule documents in twelve months is a QUIET policy period, and the
    // most recent rule EASES access for one jurisdiction. Counting that as stress
    // would be counting a non-event.
    match federalregister::bis_rule_count(f) {
        Ok((count, latest)) => {
            obs.bis_year_count = Some(count);
            match latest {
                Some(d) => {
                    obs.bis_latest_date = Some(d.clone());
                    obs.bis_provenance = Some(crate::model::Provenance {
                        source: "federalregister".into(),
                        endpoint: federalregister::QUERY_URL.into(),
                        as_of: d,
                        retrieved_at: obs.retrieved_at.clone(),
                    });
                }
                // A count of zero has no newest date, which is expected rather
                // than a failure: the count itself is the measurement.
                None => {}
            }
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "federalregister".into(),
            endpoint: federalregister::QUERY_URL.into(),
            reason: e,
        }),
    }

    // Federal policy ATTENTION on data centres — the realised successor to the election-odds
    // channel, added 2026-11-05. Two calls, keyless, no quota, and the same host the BIS count
    // already uses. Both windows are required: one alone has no scale, and a ratio computed from a
    // missing window would read as silence rather than as a gap.
    let fr_today = crate::now_date();
    let since90 = federalregister::days_before(&fr_today, 90);
    let since365 = federalregister::days_before(&fr_today, 365);
    match federalregister::document_count_since(f, "data center", &since90) {
        Ok((n90, _)) => match federalregister::document_count_since(f, "data center", &since365) {
            Ok((n365, latest)) => {
                obs.fr_dc_90d = Some(n90);
                obs.fr_dc_365d = Some(n365);
                obs.fr_dc_provenance = Some(crate::model::Provenance {
                    source: "federalregister".into(),
                    endpoint: federalregister::QUERY_URL.into(),
                    as_of: latest.unwrap_or(fr_today.clone()),
                    retrieved_at: obs.retrieved_at.clone(),
                });
            }
            Err(e) => obs.failures.push(SourceFailure {
                source: "federalregister".into(),
                endpoint: federalregister::query_for_term("data center", &since365),
                reason: e,
            }),
        },
        Err(e) => obs.failures.push(SourceFailure {
            source: "federalregister".into(),
            endpoint: federalregister::query_for_term("data center", &since90),
            reason: e,
        }),
    }

    // LBNL interconnection queue. NOTE: this host REQUIRES a browser User-Agent;
    // without one the 15.5MB workbook returns 403, which makes the source look
    // dead. The landing page is Cloudflare-blocked regardless.
    match lbnl::fetch(f) {
        Ok(years) => {
            obs.lbnl_provenance = Some(crate::model::Provenance {
                source: "lbnl".into(),
                endpoint: lbnl::URL.into(),
                as_of: years.last().map(|y| y.year.to_string()).unwrap_or_default(),
                retrieved_at: obs.retrieved_at.clone(),
            });
            obs.lbnl_years = Some(years);
        }
        Err(e) => obs.failures.push(SourceFailure {
            source: "lbnl".into(),
            endpoint: lbnl::URL.into(),
            reason: e,
        }),
    }

    // ---- opposition and public-attention sources (added 2026-09-26) ------
    //
    // The model measures what is BUILT (datacenter_construction) and what was
    // CANCELLED (grid_cancellations). Neither sees OPPOSITION — the organized
    // resistance that decides whether announced capacity is ever permitted.
    // Court dockets are hard events; news volume is the transmission channel.
    //
    // GDELT rate-limits at roughly one request per 5s and the limit ESCALATES and
    // persists once tripped (measured: still refusing after a 45s cooldown). So
    // these are fetched LAST, spaced, and any refusal degrades to a named gap
    // rather than reading as an absence of opposition.
    // `offline` is consumed for its side effect on the fetcher only; naming it here
    // keeps the signature honest without an unused-variable warning.
    let _ = offline;

    let today = crate::now_date();

    for (label, query) in gdelt::tracked_queries() {
        // Pace every call to this host. The sleeps are long by design: a 429 here
        // would turn a busy source into a false "no coverage" reading.
        std::thread::sleep(std::time::Duration::from_secs(gdelt::MIN_GAP_SECONDS));
        let mode = if label.contains("tone") {
            gdelt::Mode::Tone
        } else {
            gdelt::Mode::Volume
        };
        match gdelt::fetch_timeline(f, query, mode, "12m") {
            // Routed by LABEL, not by mode. Keying on mode alone would make every new volume query
            // overwrite the previous one -- the moratorium series would be fetched and silently discarded.
            Ok(points) => match label {
                "datacenter_moratorium" => obs.gdelt_volume = Some(points),
                "ai_bubble_tone" => obs.gdelt_tone = Some(points),
                "datacenter_withdrawn" => obs.gdelt_withdrawn = Some(points),
                other => obs.failures.push(SourceFailure {
                    source: "gdelt".into(),
                    endpoint: other.to_string(),
                    reason: "fetched but no observation field is wired for this label".into(),
                }),
            },
            Err(e) => obs.failures.push(SourceFailure {
                source: "gdelt".into(),
                endpoint: format!("{}+{}", gdelt::TIMELINE_URL, query),
                reason: e,
            }),
        }
    }

    // FAIR ROTATION ACROSS A QUOTA THAT CANNOT SERVE BOTH GROUPS IN ONE RUN.
    //
    // The day number decides the order, and it is deterministic: on an even UTC day the insolvency
    // group goes first, on an odd day the opposition group does. Whichever runs first gets the ~5
    // available requests; the other is likely refused, but it is now refused only every other day
    // rather than every single day. See `fetch_court_group` for why this exists.
    let day: u32 = today.get(8..10).and_then(|s| s.parse().ok()).unwrap_or(1);
    if day % 2 == 0 {
        fetch_court_group(
            f,
            &today,
            &courtlistener::insolvency_queries(),
            true,
            &mut obs,
        );
        fetch_court_group(
            f,
            &today,
            &courtlistener::tracked_queries(),
            false,
            &mut obs,
        );
    } else {
        fetch_court_group(
            f,
            &today,
            &courtlistener::tracked_queries(),
            false,
            &mut obs,
        );
        fetch_court_group(
            f,
            &today,
            &courtlistener::insolvency_queries(),
            true,
            &mut obs,
        );
    }

    // POLITICAL RISK. Keyless, two calls. A refusal is recorded as a failure rather than as a zero:
    // "no chance of a sweep" is a claim this module has not earned.
    for chamber in ["House", "Senate"] {
        match polymarket::control_probability(f, chamber) {
            Ok(pct) => {
                if chamber == "House" {
                    obs.policy_house_dem = Some(pct);
                } else {
                    obs.policy_senate_dem = Some(pct);
                }
            }
            Err(e) => obs.failures.push(SourceFailure {
                source: "polymarket".into(),
                endpoint: format!("{}+{}", polymarket::GAMMA_SEARCH, chamber),
                reason: e,
            }),
        }
    }

    // Public ATTENTION (Wikipedia pageviews). Deliberately weight 0 upstream: the
    // series is fetched and reported so a reader can see whether the public is
    // looking, but it never touches the composite. One request per article.
    for (label, article) in wikipedia::tracked_articles() {
        // 34 days so two full weeks are available even if the newest days are not yet
        // published — the API lags real time by roughly a day.
        let start_dashed = courtlistener::days_before(&today, 34).unwrap_or_else(|| today.clone());
        let (Ok(start), Ok(end)) = (
            wikipedia::compact_date(&start_dashed),
            wikipedia::compact_date(&today),
        ) else {
            obs.failures.push(SourceFailure {
                source: "wikipedia".into(),
                endpoint: wikipedia::PAGEVIEWS_URL.into(),
                reason: format!(
                    "could not form the pageviews window from today={today:?} \
                     (expected YYYY-MM-DD), so the request was not sent"
                ),
            });
            continue;
        };
        match wikipedia::fetch_series(f, article, &start, &end) {
            Ok(series) => {
                match wikipedia::attention_change(label, &series) {
                    Ok(change) => obs.attention.push(change),
                    // Fewer than 14 days cannot be compared week-against-week, and a
                    // 7-vs-3 comparison would be dominated by the weekdays present.
                    Err(e) => obs.failures.push(SourceFailure {
                        source: "wikipedia".into(),
                        endpoint: wikipedia::pageviews_url(article, &start, &end),
                        reason: e,
                    }),
                }
            }
            Err(e) => obs.failures.push(SourceFailure {
                source: "wikipedia".into(),
                endpoint: wikipedia::pageviews_url(article, &start, &today),
                reason: e,
            }),
        }
    }

    obs
}

/// Summarize health per source for the report, so a reader can see at a glance
/// whether the number rests on everything or on a degraded subset.
pub fn source_health(obs: &Observations) -> Vec<crate::model::SourceHealth> {
    use crate::model::SourceHealth;
    let mut out = Vec::new();

    // The S-1 count lives in the same map but is NOT a yahoo series, so exclude
    // it here — otherwise it would inflate yahoo's retrieved count and hide a
    // real yahoo failure behind it.
    let yahoo_ok = obs
        .yahoo
        .keys()
        .filter(|k| {
            !k.starts_with("S1_REGISTRATIONS")
                && !k.starts_with("PRIVATE_CREDIT")
                && !k.starts_with("FOREIGN_US_EQUITY")
                && !k.starts_with("DATACENTER")
                && !k.starts_with("EIA_")
        })
        .count();
    let yahoo_fail = obs.failures.iter().filter(|x| x.source == "yahoo").count();
    out.push(SourceHealth {
        name: "yahoo".into(),
        status: status_for(yahoo_ok, yahoo_fail),
        ok_count: yahoo_ok,
        failed_count: yahoo_fail,
        detail: format!(
            "{} of {} chart series retrieved",
            yahoo_ok,
            YAHOO_SPECS.len()
        ),
    });

    let edgar_ok = obs.edgar.len();
    let edgar_fail = obs.failures.iter().filter(|x| x.source == "edgar").count();
    out.push(SourceHealth {
        name: "sec-edgar".into(),
        status: status_for(edgar_ok, edgar_fail),
        ok_count: edgar_ok,
        failed_count: edgar_fail,
        detail: format!(
            "{} of {} filers with usable XBRL facts",
            edgar_ok,
            edgar::COHORT.len()
        ),
    });

    let fred_ok = obs.fred.len();
    let fred_fail = obs.failures.iter().filter(|x| x.source == "fred").count();
    let keyed = fred::key_configured();
    out.push(SourceHealth {
        name: "fred".into(),
        status: if fred_ok == 0 {
            "unavailable".to_string()
        } else {
            status_for(fred_ok, fred_fail)
        },
        ok_count: fred_ok,
        failed_count: fred_fail,
        detail: if fred_ok == 0 {
            format!(
                "OPTIONAL source: {} of {} series retrieved. {} Credit and macro indicators \
                 are reported as gaps, and the composite renormalizes over what remains.",
                fred_ok,
                FRED_SPECS.len(),
                if keyed {
                    "Key is configured, but requests are still failing."
                } else {
                    "No FRED_API_KEY set — the anonymous CSV endpoint is flaky from this host \
                     (measured 0/9) while the keyed API host answered 5/5, so a key is the fix."
                }
            )
        } else {
            let transports: Vec<&str> = obs.fred_transports.values().map(|t| t.as_str()).collect();
            format!(
                "{} of {} series retrieved via {}{}",
                fred_ok,
                FRED_SPECS.len(),
                transports.join(", "),
                if keyed { "" } else { " (no FRED_API_KEY set)" }
            )
        },
    });

    let ft_ok = obs
        .yahoo
        .keys()
        .filter(|k| k.starts_with("S1_REGISTRATIONS"))
        .count();
    let ft_fail = obs
        .failures
        .iter()
        .filter(|x| x.source == "sec-edgar-fulltext")
        .count();
    let z1_ok = obs
        .yahoo
        .keys()
        .filter(|k| k.starts_with("PRIVATE_CREDIT") || k.starts_with("FOREIGN_US_EQUITY"))
        .count();
    let z1_fail = obs.failures.iter().filter(|x| x.source == "fed-z1").count();
    out.push(SourceHealth {
        name: "fed-z1".into(),
        status: status_for(z1_ok, z1_fail),
        ok_count: z1_ok,
        failed_count: z1_fail,
        detail: "Fed Z.1 F4.4 private-credit lending (8MB archive)".into(),
    });

    let c30_ok = obs
        .yahoo
        .keys()
        .filter(|k| k.starts_with("DATACENTER"))
        .count();
    let c30_fail = obs
        .failures
        .iter()
        .filter(|x| x.source == "census-c30")
        .count();
    let eia_ok = obs.yahoo.keys().filter(|k| k.starts_with("EIA_")).count();
    let eia_fail = obs
        .failures
        .iter()
        .filter(|x| x.source == "eia-860m")
        .count();
    out.push(SourceHealth {
        name: "eia-860m".into(),
        status: status_for(eia_ok, eia_fail),
        ok_count: eia_ok,
        failed_count: eia_fail,
        detail: "EIA-860M planned vs cancelled generating capacity (xlsx)".into(),
    });

    out.push(SourceHealth {
        name: "census-c30".into(),
        status: status_for(c30_ok, c30_fail),
        ok_count: c30_ok,
        failed_count: c30_fail,
        detail: "Census C30 data-center construction spending (monthly)".into(),
    });

    out.push(SourceHealth {
        name: "sec-edgar-fulltext".into(),
        status: status_for(ft_ok, ft_fail),
        ok_count: ft_ok,
        failed_count: ft_fail,
        detail: "S-1 registration count, trailing 1 year (primary-market supply)".into(),
    });

    // SOURCES THAT ANSWERED MUST APPEAR TOO. `failures[]` names only what broke, so measured 2026-12-13
    // CourtListener appeared in `sources` in 0 of 170 channel-runs — including the runs where it worked.
    // "Nothing broke" and "nobody asked" were the same line on the page, which is the wrong question to
    // be ambiguous about on a report whose credibility rests on saying what answered.
    for (name, ok, fail_src, what) in [
        (
            "courtlistener",
            obs.courtlistener.len(),
            "courtlistener",
            "filed dockets retrieved",
        ),
        (
            "courtlistener-insolvency",
            obs.insolvency.len(),
            "courtlistener-insolvency",
            "insolvency dockets retrieved",
        ),
        (
            "gdelt",
            obs.gdelt_volume.as_ref().map(|v| v.len()).unwrap_or(0),
            "gdelt",
            "timeline points retrieved",
        ),
    ] {
        let failed = obs.failures.iter().filter(|f| f.source == fail_src).count();
        let cause = obs
            .failures
            .iter()
            .rev()
            .find(|f| f.source == fail_src && !f.reason.trim().is_empty())
            .map(|f| f.reason.trim().to_string());
        out.push(SourceHealth {
            name: name.into(),
            status: status_for(ok, failed),
            ok_count: ok,
            failed_count: failed,
            detail: match cause {
                Some(c) if failed > 0 => {
                    format!("{ok} {what} · {failed} failed request(s). Last recorded cause: {c}")
                }
                _ => format!("{ok} {what} · {failed} failed request(s)"),
            },
        });
    }

    // DERIVED ROWS: A SOURCE THAT ONLY EVER APPEARS IN `failures[]` IS STILL A SOURCE.
    //
    // Measured 2026-12-13: CourtListener appeared in `sources` in 0 of 170 channel-runs while it was
    // failing 16 consecutive nights with HTTP 401, so the one actionable fact in the artifact — a
    // credential that had been missing for a fortnight — was filed in a block the report never renders.
    // Any failure source without a hand-built row gets one here, with the cause joined in. The count is
    // a FLOOR and the row says so: successes are not tallied per source outside the maps above.
    {
        let known: std::collections::BTreeSet<&str> =
            out.iter().map(|s| s.name.as_str()).collect();
        let mut derived: std::collections::BTreeMap<&str, Vec<&crate::model::SourceFailure>> =
            std::collections::BTreeMap::new();
        for f in &obs.failures {
            if !known.contains(f.source.as_str()) {
                derived.entry(f.source.as_str()).or_default().push(f);
            }
        }
        for (name, fails) in derived {
            // Where a per-source success map exists, use it; otherwise the count is a floor of zero and
            // the row says so rather than inventing a success rate.
            let ok = match name {
                "courtlistener" => obs.courtlistener.len(),
                "courtlistener-insolvency" => obs.insolvency.len(),
                "gdelt" => obs.gdelt_volume.as_ref().map(|v| v.len()).unwrap_or(0),
                _ => 0,
            };
            // The most recent failure's own words, because a re-worded summary is how "401" became
            // "queries returned nothing usable" the last time this was reported.
            let cause = fails
                .iter()
                .rev()
                .find_map(|f| {
                    let r = f.reason.trim();
                    if r.is_empty() {
                        None
                    } else {
                        Some(r.to_string())
                    }
                })
                .unwrap_or_else(|| "cause unrecorded".to_string());
            out.push(SourceHealth {
                name: name.to_string(),
                status: status_for(ok, fails.len()),
                ok_count: ok,
                failed_count: fails.len(),
                detail: format!(
                    "{} ok / {} failed request(s) recorded{}. Last recorded cause: {}",
                    ok,
                    fails.len(),
                    if ok == 0 {
                        " (successful fetches are not tallied per source, so this is a floor)"
                    } else {
                        ""
                    },
                    cause
                ),
            });
        }
    }

    out
}

fn status_for(ok: usize, failed: usize) -> String {
    if ok == 0 {
        "unavailable".into()
    } else if failed > 0 {
        "degraded".into()
    } else {
        "ok".into()
    }
}

/// Helper for indicators that need a series and must report a clean gap if it
/// is missing.
pub fn need<'a>(m: &'a BTreeMap<String, Series>, key: &str) -> Result<&'a Series, String> {
    m.get(key)
        .ok_or_else(|| format!("series '{}' unavailable from source", key))
}

#[cfg(test)]
mod health_tests {
    use super::*;
    use crate::model::{Observations, SourceFailure};

    #[test]
    fn a_source_that_only_failed_is_still_listed() {
        // THE INVISIBLE CHANNEL. Measured 2026-12-13: `sources[]` named CourtListener in 0 of 170
        // archived channel-runs while it failed 16 consecutive nights with HTTP 401. The report's
        // source table simply had no row for it, so the most actionable fact in the artifact was
        // filed where nothing rendered it. Every failure source must appear in the source table.
        let mut obs = Observations::default();
        obs.failures.push(SourceFailure {
            source: "courtlistener".into(),
            endpoint: "/api/rest/v4/search/?q=chapter+11".into(),
            reason: "request rejected: HTTP 401 — {\"detail\":\"Authentication credentials were not provided.\"}"
                .into(),
        });
        let health = source_health(&obs);
        let row = health
            .iter()
            .find(|s| s.name == "courtlistener")
            .expect("a source that failed must still appear in the source table");
        assert_eq!(row.failed_count, 1);
        assert_eq!(row.ok_count, 0, "what answered must be stated too");
        assert!(
            row.detail.contains("401"),
            "the cause must travel with the row, not be re-worded: {}",
            row.detail
        );

        // A source with no dedicated row still gets one, and still declares its count a floor.
        obs.failures.push(SourceFailure {
            source: "some-new-source".into(),
            endpoint: "/y".into(),
            reason: "HTTP 429".into(),
        });
        let health = source_health(&obs);
        let derived = health
            .iter()
            .find(|s| s.name == "some-new-source")
            .expect("an unknown failure source must still appear");
        assert!(
            derived.detail.contains("floor"),
            "with no success tally the count must be declared a floor: {}",
            derived.detail
        );
    }

    #[test]
    fn every_recorded_failure_source_has_a_row() {
        let mut obs = Observations::default();
        for src in ["courtlistener", "courtlistener-insolvency", "gdelt", "some-new-source"] {
            obs.failures.push(SourceFailure {
                source: src.into(),
                endpoint: "/x".into(),
                reason: "HTTP 429".into(),
            });
        }
        let names: std::collections::BTreeSet<String> =
            source_health(&obs).into_iter().map(|s| s.name).collect();
        for src in ["courtlistener", "courtlistener-insolvency", "gdelt", "some-new-source"] {
            assert!(
                names.contains(src),
                "{src} failed and has no row in sources[]; names present: {names:?}"
            );
        }
    }
}
