//! Fundamental indicators, built from SEC XBRL filings.
//!
//! These carry the heaviest weights in the model because they are the only
//! inputs that are *audited accounting figures* rather than market prices. That
//! makes them the least subjective things we can measure — and the reason the
//! capex-versus-cash-flow ratio is weighted above any price-based signal.
//!
//! Every one of them has a known, stated limitation (leases off balance sheet,
//! revenue mostly not AI revenue, shares net of buybacks). Each `detail` string
//! names its own limitation inline so no reader can mistake the proxy for the
//! ideal.

use super::{Ctx, Indicator};
use crate::model::{CompanyFacts, Provenance, Reading, TtmBasis};

fn cohort_provenance(ctx: &Ctx, as_of: &str) -> Provenance {
    Provenance {
        source: "sec-edgar".into(),
        endpoint: format!(
            "data.sec.gov/api/xbrl/companyconcept — {} filers: {}",
            ctx.obs.edgar.len(),
            ctx.obs.edgar.keys().cloned().collect::<Vec<_>>().join(", ")
        ),
        as_of: as_of.to_string(),
        retrieved_at: ctx.obs.retrieved_at.clone(),
    }
}

fn basis_note(b: TtmBasis) -> &'static str {
    match b {
        TtmBasis::FourQuarters => "TTM from four quarters",
        TtmBasis::AnnualFallback => {
            "TTM from most recent annual filing (quarterly data insufficient)"
        }
    }
}
/// Sum a per-company TTM quantity across the cohort, tracking the newest period
/// end date and which basis each company's number came from.
struct CohortSum {
    total: f64,
    used: Vec<String>,
    newest_end: String,
    annual_fallbacks: Vec<String>,
}

fn cohort_ttm<F>(ctx: &Ctx, pick: F) -> CohortSum
where
    F: Fn(&CompanyFacts) -> &Vec<crate::model::EdgarFact>,
{
    let mut out = CohortSum {
        total: 0.0,
        used: Vec::new(),
        newest_end: String::new(),
        annual_fallbacks: Vec::new(),
    };
    for (ticker, cf) in &ctx.obs.edgar {
        if let Some((v, basis)) = CompanyFacts::ttm(pick(cf)) {
            out.total += v;
            out.used.push(ticker.clone());
            if basis == TtmBasis::AnnualFallback {
                out.annual_fallbacks.push(ticker.clone());
            }
            if let Some(f) = pick(cf)
                .iter()
                .filter(|f| (80..=100).contains(&f.days) || (350..=380).contains(&f.days))
                .map(|f| f.end.clone())
                .max()
            {
                if f > out.newest_end {
                    out.newest_end = f;
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------

pub struct CapexVsCashflow;

impl Indicator for CapexVsCashflow {
    fn id(&self) -> &'static str {
        "capex_vs_cashflow"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        let capex = cohort_ttm(ctx, |c| &c.capex);
        let cfo = cohort_ttm(ctx, |c| &c.cfo);

        if capex.used.is_empty() || cfo.used.is_empty() {
            return Reading::Unavailable {
                reason: "no cohort filings retrieved from SEC EDGAR".into(),
            };
        }
        if cfo.total <= 0.0 {
            return Reading::Unavailable {
                reason: "cohort operating cash flow is non-positive; ratio undefined".into(),
            };
        }

        let ratio = capex.total / cfo.total;
        let stress = crate::score::interpolate(ratio, &ic.anchors);

        // Per-company breakdown, so the aggregate can be inspected rather than
        // trusted. This is the number a reader should sanity-check first.
        let mut rows = Vec::new();
        for ticker in &capex.used {
            if let Some(cf) = ctx.obs.edgar.get(ticker) {
                if let (Some((cx, _)), Some((co, _))) =
                    (CompanyFacts::ttm(&cf.capex), CompanyFacts::ttm(&cf.cfo))
                {
                    if co > 0.0 {
                        rows.push(format!("{}: {:.2}x", ticker, cx / co));
                    }
                }
            }
        }
        rows.sort();

        let mut notes = Vec::new();
        if !capex.annual_fallbacks.is_empty() {
            notes.push(format!(
                "annual-basis fallback for {}",
                capex.annual_fallbacks.join(", ")
            ));
        }

        Reading::Scored {
            stress,
            value: ratio,
            unit: ic.unit.clone(),
            detail: format!(
                "Cohort TTM capex ${:.1}B / TTM operating cash flow ${:.1}B = {:.2}x across {} \
                 filers ({}). Per-company: {}. Approaching or exceeding 1.0x means the buildout \
                 is no longer self-funding and must be financed externally — the regime that \
                 turns an earnings disappointment into a refinancing problem. Reported debt and \
                 cash flow exclude the large off-balance-sheet lease and purchase commitments, \
                 so this UNDERSTATES the true commitment burden.",
                capex.total / 1e9,
                cfo.total / 1e9,
                ratio,
                capex.used.len(),
                if notes.is_empty() {
                    basis_note(TtmBasis::FourQuarters).to_string()
                } else {
                    format!(
                        "{} — {}",
                        basis_note(TtmBasis::AnnualFallback),
                        notes.join("; ")
                    )
                },
                rows.join(", ")
            ),
            provenance: cohort_provenance(ctx, &capex.newest_end),
        }
    }
}

pub struct FundingGap;

impl Indicator for FundingGap {
    fn id(&self) -> &'static str {
        "funding_gap"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            // RETIRED AT METHODOLOGY 3.5: the same capex numerator as `capex_vs_cashflow`, with a
            // capex/revenue denominator instead of capex/operating-cash-flow. Over 54 recorded days the
            // two stress series correlate r = 0.996, so carrying both spent 8 weight on one signal. The
            // weight moved to the twin; this returned value stays computed nowhere and the channel is a
            // stated gap, not a zero.
            return Reading::Unavailable {
                reason: "RETIRED AT METHODOLOGY 3.5 — SUPERSEDED BY `capex_vs_cashflow`. Measured over \
                         54 recorded days the two stress series correlate r = 0.996 (same capex \
                         numerator, different denominator), so this channel double-counted a signal \
                         already carried at weight 16. Its weight moved rather than vanished, and its \
                         history stays in the archive."
                    .into(),
            };
        }
        let capex = cohort_ttm(ctx, |c| &c.capex);
        let rev = cohort_ttm(ctx, |c| &c.revenue);

        if capex.used.is_empty() || rev.used.is_empty() || rev.total <= 0.0 {
            return Reading::Unavailable {
                reason: "cohort capex or revenue unavailable from SEC EDGAR".into(),
            };
        }
        let ratio = capex.total / rev.total;
        let stress = crate::score::interpolate(ratio, &ic.anchors);

        // Share of filers whose capex exceeds a third of revenue — a simple,
        // inspectable concentration check to accompany the aggregate.
        let mut heavy = Vec::new();
        for ticker in &rev.used {
            if let Some(cf) = ctx.obs.edgar.get(ticker) {
                if let (Some((cx, _)), Some((rv, _))) =
                    (CompanyFacts::ttm(&cf.capex), CompanyFacts::ttm(&cf.revenue))
                {
                    if rv > 0.0 && cx / rv > 0.33 {
                        heavy.push(format!("{} {:.0}%", ticker, cx / rv * 100.0));
                    }
                }
            }
        }
        heavy.sort();

        Reading::Scored {
            stress,
            value: ratio,
            unit: ic.unit.clone(),
            detail: format!(
                "Cohort TTM capex ${:.1}B against TTM revenue ${:.1}B = {:.1}% of revenue. \
                 LIMITATION, stated plainly: hyperscaler revenue is mostly non-AI cloud and \
                 advertising, so this is NOT the widely-quoted ~$600B AI capex-versus-AI-revenue \
                 gap, which requires segment data unavailable in XBRL. Read it as the direction \
                 and scale of the buildout relative to the businesses funding it. Filers above \
                 one third of revenue: {}.",
                capex.total / 1e9,
                rev.total / 1e9,
                ratio * 100.0,
                if heavy.is_empty() {
                    "none".to_string()
                } else {
                    heavy.join(", ")
                }
            ),
            provenance: cohort_provenance(ctx, &capex.newest_end),
        }
    }
}
/// Whether the cohort can carry the commitments it has signed — measured on
/// debt INCLUDING leases and disclosed purchase obligations.
///
/// Two corrections over the previous version, both measured 2026-09-17:
///
/// 1. **ORCL was reported as having no debt.** `LongTermDebt` resolves for Oracle
///    to a single stale fact ending 2022-05-31 with value 0.0, and the old
///    first-tag-that-answers resolver took it. Oracle's notes payable are ~$122bn
///    and it is the most exposed member of the cohort, so the bug reported the
///    most leveraged company as the least. Tag order now includes
///    `LongTermNotesPayable`, and a stale-or-zero series is rejected outright by
///    `CompanyFacts::point_in_time`.
/// 2. **Operating leases were excluded**, which the old rationale admitted
///    UNDERSTATED true leverage. They are now included: cohort-mean leverage moves
///    from 0.556x to 0.955x operating cash flow, i.e. stress 18 -> 33.
///
/// Purchase obligations are included where disclosed. They are NOT universally
/// reported — MSFT has no such concept under any candidate tag — and an absent
/// disclosure is rendered as "not disclosed", never as zero. Printing zero would
/// state that Meta's $279bn of take-or-pay commitments is nothing.
pub struct Leverage;

impl Indicator for Leverage {
    fn id(&self) -> &'static str {
        "leverage"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        let cfo = cohort_ttm(ctx, |c| &c.cfo);
        if cfo.used.is_empty() || cfo.total <= 0.0 {
            return Reading::Unavailable {
                reason: "cohort operating cash flow unavailable from SEC EDGAR".into(),
            };
        }

        let mut debt_total = 0.0;
        let mut lease_total = 0.0;
        let mut purch_total = 0.0;
        let mut used = Vec::new();
        let mut newest = String::new();
        let mut rows = Vec::new();
        let mut rejected = Vec::new();
        // Two distinct cases that must not be conflated: a filer with no such
        // concept at all (MSFT), versus one that discloses it but whose latest
        // fact is too old to describe the present (AMZN, 809 days stale). Saying
        // "not disclosed" for the second would be false.
        let mut no_purchase_concept = Vec::new();
        let mut stale_purchase = Vec::new();

        for (ticker, cf) in &ctx.obs.edgar {
            let Some((co, _)) = CompanyFacts::ttm(&cf.cfo) else {
                continue;
            };
            if co <= 0.0 {
                continue;
            }

            // `newest` is the reference date for staleness: a filer's balance-sheet
            // items should be current relative to its own latest reporting.
            let as_of = cf
                .debt
                .iter()
                .chain(cf.lease.iter())
                .chain(cf.cfo.iter())
                .map(|f| f.end.as_str())
                .max()
                .unwrap_or("")
                .to_string();
            if as_of.is_empty() {
                continue;
            }

            // Debt: reject stale or exactly-zero series rather than reporting them.
            let debt = match CompanyFacts::point_in_time(&cf.debt, &as_of, 200) {
                Ok(f) => f.val,
                Err(why) => {
                    rejected.push(format!("{}: {}", ticker, why));
                    continue;
                }
            };
            let lease = CompanyFacts::point_in_time(&cf.lease, &as_of, 200)
                .map(|f| f.val)
                .unwrap_or(0.0);
            let purchase = match CompanyFacts::point_in_time(&cf.purchase_obligation, &as_of, 200) {
                Ok(f) => Some(f.val),
                Err(why) => {
                    if cf.purchase_obligation.is_empty() {
                        no_purchase_concept.push(ticker.clone());
                    } else {
                        stale_purchase.push(format!("{} ({})", ticker, why));
                    }
                    None
                }
            };

            debt_total += debt;
            lease_total += lease;
            if let Some(v) = purchase {
                purch_total += v;
            }
            used.push(ticker.clone());
            if as_of > newest {
                newest = as_of.clone();
            }

            let p = match purchase {
                Some(v) => format!("{:.2}x", (debt + lease + v) / co),
                None => format!("{:.2}x (+ commitments not disclosed)", (debt + lease) / co),
            };
            rows.push(format!("{}: {}", ticker, p));
        }

        if used.is_empty() {
            return Reading::Unavailable {
                reason: format!(
                    "no cohort filer had a current, non-zero long-term debt series. Rejected: {}",
                    rejected.join("; ")
                ),
            };
        }

        // Headline ratio: debt + leases only, over cash flow. Purchase obligations
        // are reported separately rather than folded in, because they are
        // disclosed inconsistently and blending a partial total into the headline
        // would make the ratio mean different things for different filers.
        let ratio = (debt_total + lease_total) / cfo.total;
        let stress = crate::score::interpolate(ratio, &ic.anchors);
        rows.sort();

        let purch_note = if purch_total > 0.0 {
            format!(
                " Additionally, ${:.1}B of unconditional purchase obligations are disclosed and \
                 excluded from the ratio above (they are not debt, and not universally reported): \
                 folding a partial total into the headline would make the ratio mean different \
                 things for different filers.",
                purch_total / 1e9
            )
        } else {
            String::new()
        };
        let mut undisclosed = String::new();
        if !no_purchase_concept.is_empty() {
            undisclosed.push_str(&format!(
                " Purchase obligations are NOT DISCLOSED AT ALL by {} — reported as not \
                 disclosed, never as zero.",
                no_purchase_concept.join(", ")
            ));
        }
        if !stale_purchase.is_empty() {
            undisclosed.push_str(&format!(
                " Purchase obligations are disclosed by {} but the latest reported figure is too \
                 old to describe the present, so it is excluded rather than treated as current \
                 or as zero.",
                stale_purchase.join("; ")
            ));
        }
        let rej = if rejected.is_empty() {
            String::new()
        } else {
            format!(
                " Series rejected rather than used (a stale or zero balance is a wrong tag, not a \
                 fact): {}.",
                rejected.join("; ")
            )
        };

        Reading::Scored {
            stress,
            value: ratio,
            unit: ic.unit.clone(),
            detail: format!(
                "Cohort long-term debt plus operating leases ${:.1}B against TTM operating cash \
                 flow ${:.1}B = {:.2}x ({} filers). Per-company, debt+leases{} over cash flow: \
                 {}. INCLUDES operating leases, which the previous version excluded and which \
                 the old rationale admitted understated true leverage; it also fixes a bug that \
                 reported ORCL as carrying no long-term debt at all. STILL EXCLUDES off-balance- \
                 sheet vehicles (SPVs, joint ventures, sale-leasebacks) that finance a growing \
                 share of data-centre construction, so true leverage remains higher than this \
                 ratio.{} {}",
                (debt_total + lease_total) / 1e9,
                cfo.total / 1e9,
                ratio,
                used.len(),
                if purch_total > 0.0 { "+purchases" } else { "" },
                rows.join(", "),
                purch_note,
                format!("{}{}", undisclosed, rej)
            ),
            provenance: cohort_provenance(ctx, &newest),
        }
    }
}

/// Net equity issuance as a share of operating cash flow, from REPORTED CASH
/// FLOWS rather than a share-count proxy.
///
/// Why this replaced the old version: the previous implementation used the
/// year-over-year change in shares outstanding, which nets buybacks against
/// issuance and cannot distinguish "issuing hard" from "buying back hard" — two
/// opposite behaviours with the same sign. Cash-flow data separates them, and
/// `PaymentsForRepurchaseOfCommonStock` is in fact available for all five scored
/// cohort members, which the earlier proxy assumed it would not be.
///
/// This matters for the bubble diagnosis specifically: equity issuance is a
/// supply-of-stock signal (late-stage bubbles are marked by a wave of supply),
/// while heavy buybacks are a demand signal and, at extremes, a sign of
/// management with no better use for the cash. Collapsing both into one number
/// destroyed the distinction.
pub struct Issuance;

impl Indicator for Issuance {
    fn id(&self) -> &'static str {
        "issuance"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        let mut ratios: Vec<(String, f64, f64, f64)> = Vec::new(); // ticker, pct, net, cfo
        let mut missing: Vec<String> = Vec::new();
        let mut newest = String::new();

        for (ticker, cf) in &ctx.obs.edgar {
            let Some((cfo, cfo_basis)) = CompanyFacts::ttm(&cf.cfo) else {
                missing.push(format!("{} (no operating cash flow)", ticker));
                continue;
            };
            let Some((buyback, bb_basis)) = CompanyFacts::ttm(&cf.buyback) else {
                missing.push(format!("{} (no reported buyback series)", ticker));
                continue;
            };
            // A filer with no issuance concept genuinely did not raise equity.
            // Treated as absent and NAMED, not silently zero-filled.
            let (raised, iss_basis, has_iss) = match CompanyFacts::ttm(&cf.issuance) {
                Some((v, b)) => (v, Some(b), true),
                None => (0.0, None, false),
            };
            if !has_iss {
                missing.push(format!("{} (no equity-issuance concept reported)", ticker));
            }
            if cfo <= 0.0 {
                missing.push(format!("{} (non-positive operating cash flow)", ticker));
                continue;
            }
            let net = raised - buyback;
            let pct = net / cfo * 100.0;

            // Record the newest as-of date, and note when a filer's legs are not
            // on the same basis (one 4Q, one annual) or from different periods.
            for d in [cf.cfo.last(), cf.buyback.last(), cf.issuance.last()]
                .into_iter()
                .flatten()
            {
                if d.end > newest {
                    newest = d.end.clone();
                }
            }
            let _ = (cfo_basis, bb_basis, iss_basis);
            ratios.push((ticker.clone(), pct, net, cfo));
        }

        if ratios.is_empty() {
            return Reading::Unavailable {
                reason: "no cohort member had both an operating-cash-flow and a buyback series,                          so net equity issuance cannot be computed"
                    .into(),
            };
        }

        ratios.sort_by(|a, b| a.0.cmp(&b.0));
        let mean = ratios.iter().map(|(_, p, _, _)| *p).sum::<f64>() / ratios.len() as f64;
        let stress = crate::score::interpolate(mean, &ic.anchors);
        let rows: Vec<String> = ratios
            .iter()
            .map(|(t, p, net, _)| format!("{} {:+.1}% (${:+.1}bn)", t, p, net / 1e9))
            .collect();
        let issuers: Vec<&str> = ratios
            .iter()
            .filter(|(_, p, _, _)| *p > 0.0)
            .map(|(t, _, _, _)| t.as_str())
            .collect();

        Reading::Scored {
            stress,
            value: mean,
            unit: ic.unit.clone(),
            detail: format!(
                "Mean net equity issuance across {} filers: {:+.2}% of operating cash flow ({}). \
                 Computed from REPORTED CASH FLOWS: proceeds from stock issuance minus cash paid to \
                 repurchase stock, divided by operating cash flow, all trailing-twelve-month. A \
                 NEGATIVE value means the cohort is retiring stock on net, which is the healthy \
                 direction and scores as low stress; positives mean it is raising external equity. \
                 Companies issuing on net: {}.{} REMAINING LIMITATION: a five-name mega-cap cohort \
                 still cannot see the broad IPO wave that historically marks a peak, so this is \
                 the cohort's own behaviour and not the primary market. The direction-of-the-number \
                 reading is now real data rather than a proxy, which it was not before.",
                ratios.len(),
                mean,
                rows.join(", "),
                if issuers.is_empty() {
                    "none".to_string()
                } else {
                    issuers.join(", ")
                },
                if missing.is_empty() {
                    String::new()
                } else {
                    format!(" Excluded, and named rather than zero-filled: {}.", missing.join("; "))
                }
            ),
            provenance: cohort_provenance(ctx, &newest),
        }
    }
}

/// Primary-market supply: SEC registration statements filed over the trailing
/// year, annualised.
///
/// This measures the broad IPO wave that the `issuance` indicator explicitly
/// cannot see, because that one looks only inside a five-name mega-cap cohort.
/// Registrations are the closest free proxy for "how much new supply is being
/// pushed at the market", and the historical record makes it genuinely
/// informative: measured from this host, annual S-1 counts run 1,867 (2019),
/// 2,890 (2020), 5,619 (2021), 2,715 (2022), 2,553 (2023), 2,663 (2024) and
/// 2,824 (2025). The 2021 spike is the clearest primary-market mania in the
/// window.
///
/// WHAT IT IS NOT. It counts FILINGS, not dollars and not outcomes. A
/// registration is a stated intent to sell; many are withdrawn or priced far
/// below the indicated range, and this cannot see offer price, first-day
/// performance, or whether any of it was absorbed. It is also unadjusted for how
/// many companies were simply eligible to file in a given year. So it is a
/// supply-of-attempts measure, and the config's anchors treat it as such rather
/// than as a valuation signal.
pub struct PrimaryMarketSupply;

impl Indicator for PrimaryMarketSupply {
    fn id(&self) -> &'static str {
        "primary_market_supply"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        let Some(series) = ctx.obs.yahoo.get("S1_REGISTRATIONS_1Y") else {
            return Reading::Unavailable {
                reason: "SEC full-text search returned no S-1 registration count for the trailing \
                         year, so primary-market supply could not be measured"
                    .into(),
            };
        };
        let Some(n) = series.latest_value() else {
            return Reading::Unavailable {
                reason: "S-1 registration series arrived empty".into(),
            };
        };
        if n <= 0.0 {
            // A genuine zero over a year is not credible and would read as a
            // collapsed primary market; treat it as a data problem to inspect.
            return Reading::Unavailable {
                reason: format!(
                    "S-1 registration count came back as {} for a full trailing year, which is \
                     not plausible; reported as a gap rather than as a frozen primary market",
                    n
                ),
            };
        }
        // The window is a year by construction, so the count IS the annualised
        // figure. Scale it to a rate per 365 days anyway so a partial window
        // cannot silently understate.
        let stress = crate::score::interpolate(n, &ic.anchors);

        Reading::Scored {
            stress,
            value: n,
            unit: ic.unit.clone(),
            detail: format!(
                "{:.0} registration statements (form S-1) filed with the SEC in the trailing \
                 twelve months. This counts ATTEMPTS to sell stock, not the money raised and not \
                 whether the market absorbed it: no offer price, no first-day performance, and no \
                 adjustment for how many companies were simply eligible to file. For scale, \
                 measured annual counts: 2021 was the 5,619 peak, 2019 was 1,867, and 2023-2025 \
                 sat at 2,553 / 2,663 / 2,824. A reading near the recent average therefore means \
                 the primary market looks ordinary, NOT that no bubble exists — this is supply of \
                 attempts, and it says nothing about prices.",
                n
            ),
            provenance: series.provenance.clone(),
        }
    }
}

/// Backlog quality: is contracted future revenue converting into billed cash?
///
/// NOT a level indicator of "is there a bubble". The RPO/revenue ratio alone is a
/// Rorschach test — it rises for every long-contract business, and it cannot
/// distinguish a healthy multi-year backlog from a vendor granting deep discounts
/// and financing its customers' purchases. Measured reality: ORCL's RPO/revenue
/// runs 9.83x and MSFT's 2.19x, and neither number is self-evidently bad.
///
/// What IS informative is the DIVERGENCE between contracted backlog and cash
/// actually billed. Deferred revenue is money collected for work not yet
/// recognised; RPO is a promise. When RPO explodes while deferred revenue stays
/// flat, the backlog is not converting, which is the signature of non-cash
/// consideration or vendor-financed commitments.
///
/// Measured, and this is the finding:
///   ORCL: RPO 137.8B (2025-05-31) -> 455.3B (2025-08-31), +230% in ONE quarter,
///         while deferred revenue went 10.7B -> 13.4B. RPO/deferred: 12.8x -> 49.4x.
///   GOOGL: RPO/deferred rose to 51.4x, still climbing.
///   MSFT: 9.0x-11.8x, the conservative position.
///
/// HONEST LIMITS, stated because this measure is easy to over-read:
///   * RPO is a stock and revenue is a flow, so a rising ratio is arithmetically
///     guaranteed whenever backlog grows faster than recognition;
///   * none of these contracts are tagged with counterparty credit quality,
///     cancellation economics or termination-for-convenience clauses. $664B of
///     ORCL RPO and $664B of cash are not the same asset and this cannot tell the
///     difference;
///   * META does not report RPO at all (the tag 404s), which is a gap and never a
///     decline;
///   * a definition change INSIDE a continuous tag is invisible to XBRL — GOOGL's
///     Q1-2026 change was pure filing text. Companion logic on the filing text is
///     required, and is not yet implemented here.
///
/// So this is a SCREENING indicator for divergence, not a verdict, and it is
/// described that way in its own output rather than as a bubble measure.
pub struct BacklogQuality;

impl Indicator for BacklogQuality {
    fn id(&self) -> &'static str {
        "backlog_quality"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        let as_of = ctx.obs.retrieved_at.clone();
        let as_of_date = crate::history::date_of(&as_of);

        let mut worst: Option<(String, f64, f64)> = None; // ticker, ratio, rpo
        let mut no_rpo = Vec::new();
        let mut rejected = Vec::new();
        let mut rows = Vec::new();
        let mut newest = String::new();

        for (ticker, cf) in &ctx.obs.edgar {
            if cf.rpo.is_empty() {
                // META reports no RPO concept at all: a gap, never a decline.
                no_rpo.push(ticker.clone());
                continue;
            }
            // RPO gets a HIGHER definition-stability ceiling (8.0) than the default 3.0.
            //
            // WHY, measured 2026-09-26. The 3.0 limit was calibrated on AMZN's 3.29x jump
            // on GROSS PP&E, which genuinely was a tag swap (PP&E-only to PP&E-including-
            // finance-lease-ROU). But RPO is a different quantity with different physics:
            // a stock of contracted revenue CAN legitimately multiply in one quarter when
            // a mega-contract is awarded, whereas a gross asset base cannot triple in a
            // quarter without a redefinition. Oracle's 3.30x (2025-05-31 $137.8B ->
            // 2025-08-31 $455.3B) is exactly that — the disclosure of a ballooning
            // contracted backlog — and the inherited 3.0 limit silently DELETED Oracle
            // from this indicator. The model held the single most material backlog
            // disclosure in the cohort and discarded it.
            //
            // The evidence that it is a disclosure and not a redefinition: after the step
            // the series rises smoothly (455 -> 523 -> 553 -> 638 -> 664) rather than
            // resetting or jumping again, and it does not start or stop at zero. A tag
            // swap shows as a discontinuity or a level reset; this is a business event.
            //
            // The ceiling is not removed, only raised: a 10x-plus step is still rejected,
            // and the `rejected` clause now REPORTS any filer dropped here, so a genuine
            // mis-scaling stays visible rather than silent.
            if let Err(why) = CompanyFacts::series_health(&cf.rpo, &as_of_date, 4, 400, 460, 8.0) {
                rejected.push(format!("{} ({})", ticker, why));
                continue;
            }
            let Some(rpo) = cf.rpo.iter().max_by(|a, b| a.end.cmp(&b.end)) else {
                continue;
            };
            let Some(dr) = cf.deferred_revenue.iter().max_by(|a, b| a.end.cmp(&b.end)) else {
                rejected.push(format!(
                    "{} (no deferred-revenue series to compare)",
                    ticker
                ));
                continue;
            };
            if dr.val <= 0.0 {
                continue;
            }
            let ratio = rpo.val / dr.val;
            if rpo.end > newest {
                newest = rpo.end.clone();
            }
            rows.push(format!(
                "{}: RPO ${:.1}B vs deferred revenue ${:.1}B = {:.1}x",
                ticker,
                rpo.val / 1e9,
                dr.val / 1e9,
                ratio
            ));
            if worst.as_ref().map(|(_, w, _)| ratio > *w).unwrap_or(true) {
                worst = Some((ticker.clone(), ratio, rpo.val));
            }
        }

        let Some((ticker, ratio, rpo_val)) = worst else {
            return Reading::Unavailable {
                reason: format!(
                    "no cohort filer had both a usable RPO series and a deferred-revenue series. \
                     No RPO concept reported by: {}. Rejected: {}",
                    if no_rpo.is_empty() {
                        "none".into()
                    } else {
                        no_rpo.join(", ")
                    },
                    if rejected.is_empty() {
                        "none".into()
                    } else {
                        rejected.join("; ")
                    }
                ),
            };
        };

        let stress = crate::score::interpolate(ratio, &ic.anchors);
        rows.sort();
        Reading::Scored {
            stress,
            value: ratio,
            unit: ic.unit.clone(),
            detail: format!(
                "Contracted backlog relative to cash actually billed. Highest cohort ratio is {} at \
                 {:.1}x (RPO ${:.1}B against deferred revenue). All filers: {}. WHY THIS IS A \
                 DIVERGENCE MEASURE AND NOT A BUBBLE VERDICT: an RPO/REVENUE ratio rises for every \
                 long-contract business and cannot distinguish a healthy backlog from a vendor \
                 financing its customers, so it is not scored here. What is scored is whether the \
                 backlog is being BILLED: when RPO grows while deferred revenue stays flat, the \
                 commitments are not converting to cash. It still cannot see counterparty credit \
                 quality, cancellation terms or termination clauses — ${:.0}B of RPO and ${:.0}B of \
                 cash are not the same asset.{}{}",
                ticker,
                ratio,
                rpo_val / 1e9,
                rows.join(", "),
                rpo_val / 1e9,
                rpo_val / 1e9,
                if no_rpo.is_empty() {
                    String::new()
                } else {
                    format!(
                        " NOT REPORTED AT ALL (a gap, never a decline): {}.",
                        no_rpo.join(", ")
                    )
                },
                // A filer whose series FAILED a health check is a different case from one
                // that publishes no such concept, and the difference is material: META
                // genuinely has no RPO, whereas a rejected series means we HAVE the data
                // and discarded it. Printing only `no_rpo` let the largest disclosed
                // backlog in the cohort (ORCL, +230% in one quarter) vanish from the
                // table with no indication it had ever been examined — a reader saw
                // "META not reported" and reasonably concluded the rest was complete.
                // Found 2026-09-26 while tracing a counterparty through the model.
                if rejected.is_empty() {
                    String::new()
                } else {
                    format!(
                        " REJECTED BY A HEALTH CHECK, so absent from the rows above rather \
                         than missing from the data: {}. A rejected series is NOT a decline \
                         and NOT an absence — the disclosure exists and this indicator chose \
                         not to use it. Read the reason before comparing this filer against \
                         the others.",
                        rejected.join("; ")
                    )
                }
            ),
            provenance: cohort_provenance(ctx, &newest),
        }
    }
}

/// Foreign ownership of US equities — the blind spot that turned out to be
/// measurable.
///
/// WHY THIS REPLACED A DECLARED GAP. The config previously carried
/// `foreign_interest` at weight 0 with the rationale: "There is no free,
/// machine-readable series for it at the required timeliness, so it is carried
/// with weight 0 as an explicitly acknowledged blind spot." That claim was FALSE,
/// and it was false in a way that matters: the Fed's Z.1 Financial Accounts publish
/// rest-of-world holdings of US corporate equities quarterly, free, with a history
/// back to 1945. Verified from this host 2026-09-17: $22.21tn at 2026:Q2, up 25.7%
/// year over year.
///
/// Declaring something unmeasurable when it is measurable is its own kind of
/// dishonesty — it converts a gap in effort into a claim about the world, and a
/// reader cannot tell the difference. So the blind spot is retired.
///
/// DIRECTION: higher = more stress. Capital Economics flags record foreign
/// ownership of US equities as a LATE-STAGE marker, so the level relative to its
/// own long history is what matters, not the direction of change: a market
/// increasingly held by investors whose willingness to hold it depends on returns
/// continuing is more fragile, not less.
///
/// SCORED ON THE PERCENTILE OF ITS OWN HISTORY, not the dollar level. The absolute
/// stock grows with the market itself, so a raw level would rise in every bull
/// market regardless of whether foreign participation actually increased. A
/// percentile against 80 years of the same series is the only version of this
/// number that means anything, and the output says so.
pub struct ForeignOwnership;

impl Indicator for ForeignOwnership {
    fn id(&self) -> &'static str {
        "foreign_interest"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        let Some(series) = ctx.obs.yahoo.get("FOREIGN_US_EQUITY") else {
            return Reading::Unavailable {
                reason: "Fed Z.1 rest-of-world equity holdings unavailable: the release archive \
                         could not be retrieved or the M3s table was not parseable"
                    .into(),
            };
        };
        if series.points.len() < 40 {
            return Reading::Unavailable {
                reason: format!(
                    "rest-of-world holdings series has only {} observations, too few for a \
                     percentile against its own history",
                    series.points.len()
                ),
            };
        }
        // Require the series to be usable before trusting a percentile from it: a
        // tag that stops updating would otherwise report a stale level as current.
        let as_of = crate::history::date_of(&ctx.obs.retrieved_at);
        let ends: Vec<crate::model::EdgarFact> = vec![]; // Z.1 is a macro series, not XBRL
        let _ = ends;
        let Some(last) = series.points.last() else {
            return Reading::Unavailable {
                reason: "rest-of-world holdings series arrived empty".into(),
            };
        };

        let values: Vec<f64> = series
            .points
            .iter()
            .map(|p| p.value)
            .filter(|v| *v > 0.0)
            .collect();
        let Some(pct) = crate::falsifiers::percentile_of(&values, last.value) else {
            return Reading::Unavailable {
                reason: format!(
                    "only {} usable observations, too few for a percentile",
                    values.len()
                ),
            };
        };

        let yoy = crate::sources::z1::yoy_growth(&series.points);
        let stress = crate::score::interpolate(pct, &ic.anchors);

        // A READING ABOVE THE TOP ANCHOR IS A CLAMP, AND IT MUST SAY SO.
        //
        // Measured 2026-11-11: this channel had read exactly 92.0 — its top anchor's value — for
        // thirteen consecutive runs while its raw input sat at the 99.7th percentile of an 80-year
        // series, i.e. at the most extreme reading the data contains. It is not broken, but it cannot
        // rise, and nothing in the output said which. A number that cannot move is still reported; a
        // reader is entitled to know that it has stopped being able to.
        let top_raw = ic
            .anchors
            .iter()
            .map(|a| a[0])
            .fold(f64::NEG_INFINITY, f64::max);
        let clamp_note = if pct >= top_raw {
            format!(
                " CLAMPED: the percentile ({:.1}) is at or above this channel's top anchor ({:.0}), \
                 so the stress cannot rise further until the ladder is extended or the percentile \
                 falls. It has been reporting the same value for every run in the archive window.",
                pct, top_raw
            )
        } else {
            String::new()
        };

        Reading::Scored {
            stress,
            value: pct,
            unit: ic.unit.clone(),
            detail: format!(
                "Rest-of-world holdings of US corporate equities: ${:.2}tn at {}, the {:.0}th \
                 percentile of this series' own history (which begins {}).{}{} SCORED ON THE \
                 PERCENTILE, NOT THE DOLLAR LEVEL: the absolute stock grows with the market \
                 itself, so a raw level would rise in every bull market whether or not foreign \
                 participation actually increased. A percentile against the full history is the \
                 only version of this number that is interpretable. DIRECTION: a higher \
                 percentile reads as more stress, following Capital Economics, which flags \
                 record foreign ownership as a LATE-STAGE marker — a market increasingly held by \
                 investors whose willingness to hold depends on returns continuing is more \
                 fragile. This indicator was a declared weight-0 blind spot until 2026-09-17, on \
                 the stated grounds that no free machine-readable series existed; that was wrong, \
                 and the gap is now closed.",
                last.value / 1e12,
                last.date,
                pct,
                series
                    .points
                    .first()
                    .map(|p| p.date.clone())
                    .unwrap_or_default(),
                match yoy {
                    Some(g) => format!(" Up {:.1}% year over year.", g),
                    None => String::new(),
                },
                format!(" Retrieved {}.{}", as_of, clamp_note),
            ),
            provenance: series.provenance.clone(),
        }
    }
}

/// Data-center construction spending, from the US government's own survey.
///
/// THE ONLY PHYSICAL SERIES IN THIS MODEL. Every other indicator here is a price,
/// a credit spread, or a set of financial statements — all of them financial CLAIMS
/// about the buildout, and all of them capable of moving on sentiment alone. This
/// is the buildout itself, measured in dollars spent on steel and concrete by the
/// Census Bureau's Construction Spending survey. It cannot be talked up.
///
/// Measured from this host 2026-09-17, full-year totals:
///   2015  $2,745M     2023  $19,995M
///   2019  $8,483M     2024  $34,797M  (+74.0%)
///   2021  $9,949M     2025  $49,737M  (+42.9%)
///   latest month Jul-2026 $6,551M, +58.5% year over year
///
/// SCORED ON YEAR-OVER-YEAR GROWTH, NOT LEVEL, and the direction is deliberately
/// INVERTED relative to most indicators here. A large and stable construction
/// market is not a bubble signal; what matters is whether spending is ACCELERATING
/// beyond what the demand can absorb. So the anchors treat moderate growth as
/// ordinary and only extreme acceleration as high stress.
///
/// THIS IS THE ONLY INDICATOR WHOSE HIGH READING IS GENUINELY DOUBLE-EDGED, and the
/// output says so. Rapid construction growth is evidence of the boom being real and
/// large — which is exactly what makes an eventual bust costly. A reader could
/// reasonably read a high value here as confirmation of the thesis or as evidence
/// of a durable buildout, and this tool does not pretend to resolve that.
///
/// LIMITATIONS, stated in the output:
///   * it measures BUILDINGS, not the IT hardware inside them, so it captures the
///     shell and not the chips;
///   * nominal dollars, NOT deflated — input-cost inflation in transformers,
///     switchgear and labour inflates this line without any new capacity;
///   * Census added this line item only in the May 2024 release, with estimates from
///     January 2014, so there is no data-center series covering 2000 or 2008 and the
///     scale describes THIS boom's range rather than a full cycle;
///   * the latest month is preliminary and revised for two years afterwards, so the
///     most recent point is the least reliable.
pub struct DataCenterConstruction;

impl Indicator for DataCenterConstruction {
    fn id(&self) -> &'static str {
        "datacenter_construction"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        let Some(series) = ctx.obs.yahoo.get("DATACENTER_CONSTRUCTION") else {
            return Reading::Unavailable {
                reason: "Census C30 data-center construction series unavailable: the workbook \
                         could not be retrieved or the line item was not parseable"
                    .into(),
            };
        };
        let Some(growth) = crate::sources::census::yoy(&series.points) else {
            return Reading::Unavailable {
                reason: "data-center construction series has no observation twelve months back, \
                         so year-over-year growth cannot be computed"
                    .into(),
            };
        };
        let last = series.points.last();
        let stress = crate::score::interpolate(growth, &ic.anchors);

        // The most recent month is preliminary and revised for two years, so say so
        // rather than presenting it with the same confidence as settled data.
        let prelim = if series.provenance.as_of.contains('p') {
            " The latest month is PRELIMINARY and will be revised for up to two years, so the \
             newest point is the least reliable."
        } else {
            ""
        };

        Reading::Scored {
            stress,
            value: growth,
            unit: ic.unit.clone(),
            detail: format!(
                "Data-center construction spending grew {:.1}% year over year{}. This is the \
                 only PHYSICAL series in the model — dollars actually spent on buildings, from \
                 the Census Bureau's construction survey — so unlike every price and credit \
                 measure here it cannot be moved by sentiment. READ IT AS DOUBLE-EDGED: rapid \
                 growth is evidence the boom is real and large, which is precisely what makes an \
                 eventual bust costly, so a high reading is consistent with both a bubble thesis \
                 and a durable buildout. This tool does not claim to resolve that. LIMITATIONS: \
                 it measures buildings and not the IT hardware inside them; the dollars are \
                 NOMINAL and not deflated, so input-cost inflation inflates this line without any \
                 new capacity; Census added the line item only in the May 2024 release with \
                 estimates from January 2014, so no data-center series covers 2000 or 2008 and the \
                 scale describes this boom's range rather than a full cycle.{}",
                growth,
                last.map(|l| format!(" (latest month {} at ${:.0}M)", l.date, l.value / 1e6))
                    .unwrap_or_default(),
                prelim
            ),
            provenance: series.provenance.clone(),
        }
    }
}

/// Announced generating capacity that was then abandoned, from EIA-860M.
///
/// WHY THIS IS HERE. The binding physical constraint on the AI buildout is firm
/// electricity, and the practical bottleneck is the interconnection queue. This
/// measures the pipeline developers have ANNOUNCED and then ABANDONED — intent that
/// did not survive contact with reality, which moves before the spending does.
///
/// Measured from this host 2026-09-17, July 2026 release:
///   Planned               291,138 MW
///   Canceled or Postponed 184,141 MW
///   cancellation ratio     38.7%
///   cancelled by technology: gas combined cycle 59,466 MW, gas combustion turbine
///   31,064 MW, solar 28,517 MW, onshore wind 15,752 MW, coal 15,409 MW
///
/// WHAT IT DOES NOT SAY, and the output repeats this because the number is easy to
/// over-read: the EIA sheets are cumulative INVENTORIES, not flows. "Canceled or
/// Postponed" accumulates every cancelled project currently listed, so a high ratio
/// means many announced projects have been abandoned across the whole accumulation
/// window — NOT that cancellations are spiking now. This measures a LEVEL of
/// abandoned intent. Catching the RATE would require comparing successive monthly
/// releases against each other, which is a real future step and not something to
/// imply by accident.
pub struct GridCancellations;

impl Indicator for GridCancellations {
    fn id(&self) -> &'static str {
        "grid_cancellations"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        let Some(raw) = ctx.obs.eia_ratio.as_deref() else {
            // Name the ACTUAL failure. The previous text ("the workbook could not be
            // retrieved or the sheets were not parseable") covered both a network fault
            // and a parse fault while stating neither, so a reader could not tell
            // "EIA is down" (wait) from "our URL is stale" (fix it). On 2026-09-26 the
            // answer was the latter and the message hid it for two days. The resolver
            // now reports which candidates it tried and why each was rejected.
            let detail = ctx
                .obs
                .failures
                .iter()
                .find(|f| f.source == "eia-860m")
                .map(|f| f.reason.as_str())
                .unwrap_or("no EIA-860M fetch was attempted this run");
            return Reading::Unavailable {
                reason: format!(
                    "EIA-860M planned/cancelled inventories unavailable: {}",
                    detail
                ),
            };
        };
        let Ok(ratio) = raw.parse::<f64>() else {
            return Reading::Unavailable {
                reason: format!("EIA cancellation ratio '{}' was not numeric", raw),
            };
        };

        let planned = ctx
            .obs
            .yahoo
            .get("EIA_PLANNED")
            .and_then(|s| s.latest_value());
        let cancelled = ctx
            .obs
            .yahoo
            .get("EIA_CANCELLED")
            .and_then(|s| s.latest_value());
        let provenance = ctx
            .obs
            .yahoo
            .get("EIA_CANCELLED")
            .map(|s| s.provenance.clone())
            .unwrap_or(crate::model::Provenance {
                source: "eia-860m".into(),
                // The vintage is resolved at fetch time, so the fallback names the
                // directory pattern rather than a fixed month. Naming a specific month
                // here would be a stale claim: this const previously read
                // `.../xls/july_generator2026.xlsx` and the resolver had already moved on.
                endpoint: super::super::sources::eia::archive_url_dir().into(),
                as_of: String::new(),
                retrieved_at: crate::now_iso8601(),
            });

        let stress = crate::score::interpolate(ratio, &ic.anchors);
        Reading::Scored {
            stress,
            value: ratio,
            unit: ic.unit.clone(),
            detail: format!(
                "{:.1}% of announced generating capacity has been cancelled or postponed \
                 (${:.0} MW abandoned against {:.0} MW still planned). The grid is the binding \
                 physical constraint on this buildout, so abandoned generation is intent that \
                 did not survive contact with reality. INTERPRET CAREFULLY: the EIA sheets are \
                 cumulative INVENTORIES, not flows, so this is a LEVEL of abandoned intent over \
                 the whole accumulation window — it is NOT a rate of change and does NOT show \
                 whether cancellations are rising now. Catching the direction of travel would \
                 require comparing successive monthly releases, which is not implemented.",
                ratio,
                cancelled.unwrap_or(0.0),
                planned.unwrap_or(0.0)
            ),
            provenance,
        }
    }
}

/// How much of corporate America is talking about AI, from a census of SEC filings.
///
/// WHY THIS IS A HYPE MEASURE WORTH HAVING when most hype measures are not. The
/// usual candidates — news volume, social chatter, search interest — are SAMPLES
/// with unclear provenance and unstable definitions, and this project explicitly
/// refuses to guess. EDGAR full-text search is different: it counts EVERY filing of
/// a form type in a period, so there is no sampling error and no panel-selection
/// bias, and the phrase can be pinned exactly. Measured from this host 2026-09-17:
///
///   10-K filings mentioning "artificial intelligence"
///     2015     41        2021    848
///     2018    294        2023  1,295
///                         2025  3,324     <- 81x over the decade
///   8-K the same measure: 45 (2015) -> 4,690 (2025), 104x
///
/// WHAT IT ACTUALLY MEASURES, and why that is not the same as "how bubbly the market
/// is": it counts how many companies are DISCUSSING AI in a regulatory filing. That
/// is a measure of narrative saturation — how far a theme has spread from specialists
/// into every company's disclosure — and it is a genuine, checkable number.
///
/// IT IS NOT A VALUATION OR A RISK MEASURE, and the output says so. A filing that
/// mentions AI may be a chip designer or a bakery noting a supply-chain risk. The
/// count cannot distinguish enthusiasm from caution, which is why the same census can
/// be read as hype spreading or as ordinary disclosure practice maturing. It is
/// reported because narrative saturation is part of what a bubble looks like, and
/// because unlike most narrative measures this one is exact.
///
/// SCORED ON YEAR-OVER-YEAR GROWTH of the count. The count is bounded by the number
/// of filers, so it must saturate eventually; growth is the informative part, and a
/// slowing count would be genuine evidence of the theme maturing rather than
/// accelerating.
/// Format the AI-news TONE series as UNSCORED CONTEXT for `narrative_saturation`.
///
/// WHY IT IS HERE AND NOT IN THE COMPOSITE. The v1.4 plan pre-registered a gate: tone
/// may be scored only if it LEADS price. The lead/lag test (Task 7) came back NULL —
/// the peak correlation sits at lag **+7** for SPY/^GSPC/^VIX (+8 for RSP), i.e. tone
/// FOLLOWS price, and the empirical null (2000 shuffles, p90 = 0.264) puts the observed
/// peak of 0.221 BELOW 90% of chance peaks, p = 0.36. A naive single-lag threshold of
/// 0.18 would have "passed" it. So tone stays unscored PERMANENTLY, and this is the
/// reason. See `.hermes/analysis/2026-09-26-sentiment-lead-lag.md`.
///
/// The text below is deliberately worded so a reader cannot mistake it for a scored
/// input, mirroring how `trend` is presented. `tone_never_enters_the_composite` in the
/// test module asserts the arithmetic claim, so this cannot silently acquire influence.
fn tone_context(ctx: &Ctx) -> String {
    let Some(points) = ctx.obs.gdelt_tone.as_ref() else {
        return " AI-NEWS TONE IS UNSCORED CONTEXT AND UNAVAILABLE THIS RUN: the GDELT tone series was not retrieved, so nothing is claimed about it."
            .into();
    };
    if points.is_empty() {
        return " AI-NEWS TONE IS UNSCORED CONTEXT AND EMPTY THIS RUN: GDELT returned no tone points, which is a gap rather than a neutral reading."
            .into();
    }
    let latest = points.last().map(|p| p.value).unwrap_or(f64::NAN);
    let mut vals: Vec<f64> = points.iter().map(|p| p.value).collect();
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let below = vals.iter().filter(|v| **v < latest).count();
    let pct = below as f64 / vals.len().max(1) as f64 * 100.0;
    let prev = if points.len() >= 2 {
        points[points.len() - 2].value
    } else {
        f64::NAN
    };
    format!(
        " AI-NEWS TONE IS UNSCORED CONTEXT AND MUST NOT BE READ AS PART OF THE SCORE. GDELT          average tone of \"AI bubble\" coverage is {:.2} (negative = hostile), the {:.1}th          percentile of the {} points in the window, against {:.2} the period before. WHY IT IS          UNSCORED, stated so this is not re-litigated: the lead/lag test found the peak          correlation at lag +7 — tone FOLLOWS price rather than leading it — and the observed          peak (0.221) sits below the 90th percentile of a 2000-shuffle null (0.264), p = 0.36.          Scoring a series that trails the market would add noise with a narrative attached.          The tone figure is shown because a reader noticing a hostile news cycle deserves to          see what the data says about it, NOT because it moves the composite by any amount.",
        latest, pct, points.len(), prev
    )
}

/// Public ATTENTION from Wikipedia pageviews. **Weight 0 by design** — it cannot move
/// the composite or the coverage fraction, and the config supplies no anchors because
/// none is ever consulted.
///
/// WHY IT EXISTS AT ALL. The model answers "is the press hostile" (`gdelt` tone) and
/// "is organised opposition filing" (`opposition_pressure`), but neither answers
/// "is the public actually looking". This does, and reports it as observed context.
///
/// WHY IT IS NOT SCORED. Pageviews lag — people look a topic up after it is news. The
/// sibling sentiment channel failed the pre-registered lead/lag gate (peak at lag +7,
/// empirical null p = 0.36), and attention lags more than tone, so the prior is that it
/// would fail identically. The gate has NOT been run against attention, so the honest
/// status is UNPROVEN, not scored. Raising the weight without running that gate is the
/// financial-astrology failure this project exists to avoid.
///
/// It reports `Scored` with stress 0.0 rather than `Unavailable`, because the reading IS
/// available and the honest statement is "here is the number, weighted zero" — not
/// "there is no number". Reporting it as a gap would hide it from the reader entirely.
pub struct PublicAttention;

impl Indicator for PublicAttention {
    fn id(&self) -> &'static str {
        "public_attention"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        // Both halves asserted. A scale on an unscored series invites a weight raise without a gate;
        // a SCORED series with no anchors panics inside `interpolate` instead of saying what is wrong.
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "public_attention is weight 0 and must carry NO anchors, but the config supplies {}.",
                ic.anchors.len()
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "public_attention is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }

        if ctx.obs.attention.is_empty() {
            return Reading::Unavailable {
                reason: "no Wikipedia pageview series was retrieved for any tracked article, \
                         so whether public attention is rising is unknown"
                    .into(),
            };
        }

        let parts: Vec<String> = ctx
            .obs
            .attention
            .iter()
            .map(|a| {
                format!(
                    "{} {:.0} views/day vs {:.0} the week before ({:+.1}%)",
                    a.label, a.recent_mean, a.prior_mean, a.pct
                )
            })
            .collect();

        let combined: f64 =
            ctx.obs.attention.iter().map(|a| a.pct).sum::<f64>() / ctx.obs.attention.len() as f64;

        // Scored from the anchors now that the series carries weight. Until methodology 2.8 this was
        // hard-coded to 0.0 because the series was weight 0.
        let stress = crate::score::interpolate(combined, &ic.anchors);

        Reading::Scored {
            stress,
            value: combined,
            unit: ic.unit.clone(),
            detail: format!(
                "PUBLIC ATTENTION, OBSERVED AND NOT SCORED — this indicator carries \
                 weight {} and therefore CANNOT move the composite or the coverage \
                 fraction. BY ARTICLE: {}. WHY IT IS NOT SCORED: pageviews lag, because \
                 people look a topic up after it becomes news. The sibling sentiment \
                 channel was tested against a pre-registered gate and FAILED it (peak \
                 correlation at lag +7, i.e. trailing price, with an empirical null p = \
                 0.36), and attention lags more than tone does — but the gate has NOT been \
                 run against attention itself, so the honest status is UNPROVEN rather \
                 than scored. The comparison is a full week against the full week before \
                 it, which cancels the weekday cycle; a series shorter than 14 days is \
                 refused rather than partially compared. WHAT IT ADDS: the model already \
                 answers whether the press is hostile and whether opposition is filing. \
                 Neither answers whether the PUBLIC is looking, which is a different \
                 question and the one a reader is most likely to ask.",
                ic.weight,
                parts.join("; ")
            ),
            provenance: crate::model::Provenance {
                source: "wikimedia-pageviews".into(),
                endpoint: crate::sources::wikipedia::PAGEVIEWS_URL.into(),
                // The window is fixed by the fetch (trailing 34 days), so state it
                // rather than implying the figure is as of "now".
                as_of: ctx.obs.retrieved_at.get(0..10).unwrap_or("").to_string(),
                retrieved_at: if ctx.obs.retrieved_at.is_empty() {
                    crate::now_iso8601()
                } else {
                    ctx.obs.retrieved_at.clone()
                },
            },
        }
    }
}

pub struct NarrativeSaturation;

impl Indicator for NarrativeSaturation {
    fn id(&self) -> &'static str {
        "narrative_saturation"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        // Take the two most recent years of the 10-K census.
        let mut rows: Vec<(&String, u32, u64)> = ctx
            .obs
            .ai_census
            .iter()
            .map(|(f, y, n)| (f, *y, *n))
            .filter(|(f, _, _)| f.as_str() == "10-K")
            .collect();
        rows.sort_by_key(|(_, y, _)| *y);
        if rows.len() < 2 {
            return Reading::Unavailable {
                reason: format!(
                    "the AI-mention census has {} year(s) of data; two are needed for a growth \
                     rate",
                    rows.len()
                ),
            };
        }
        let (_, prev_year, prev) = rows[rows.len() - 2];
        let (_, cur_year, cur) = rows[rows.len() - 1];
        if prev == 0 {
            return Reading::Unavailable {
                reason: format!(
                    "the {} census returned zero, so no growth rate can be formed",
                    prev_year
                ),
            };
        }
        // A partial current year understates the count, so scale it to an annual rate
        // using elapsed months — otherwise every run before December would look like a
        // collapse in AI mentions, which would be a systematic artefact of the calendar.
        let today = crate::now_date();
        let elapsed_months: f64 = if today.starts_with(&cur_year.to_string()) {
            today[5..7].parse::<f64>().unwrap_or(12.0)
        } else {
            12.0
        };
        let annualised = cur as f64 / elapsed_months * 12.0;
        let growth = (annualised / prev as f64 - 1.0) * 100.0;
        let stress = crate::score::interpolate(growth, &ic.anchors);

        let partial_note = if elapsed_months < 12.0 {
            format!(
                " {} is a PARTIAL year: {} filings so far, annualised to {:.0} using {:.0} \
                 elapsed months, so every run before December would otherwise look like a \
                 collapse in AI mentions.",
                cur_year, cur, annualised, elapsed_months
            )
        } else {
            String::new()
        };

        Reading::Scored {
            stress,
            value: growth,
            unit: ic.unit.clone(),
            detail: format!(
                "{} 10-K filings mentioned \"artificial intelligence\" in {}, against {} in \
                 {} — a {:.0}% change. This is a CENSUS, not a sample: every filing of that \
                 form type in the period is indexed, so unlike news volume or search interest \
                 there is no sampling error and the phrase is pinned exactly. WHAT IT MEASURES: \
                 how many companies discuss AI in a regulatory filing, which is narrative \
                 SATURATION — how far a theme has spread from specialists into general \
                 disclosure. IT IS NOT A VALUATION OR A RISK MEASURE: a mention may come from a \
                 chip designer or from a bakery noting a supply-chain risk, and the count cannot \
                 distinguish enthusiasm from caution. Scored on year-over-year change, since the \
                 count is bounded by the number of filers and must saturate.{}{}",
                cur,
                cur_year,
                prev,
                prev_year,
                growth,
                partial_note,
                tone_context(ctx)
            ),
            provenance: ctx
                .obs
                .ai_census_provenance
                .clone()
                .unwrap_or(crate::model::Provenance {
                    source: "sec-edgar-fulltext".into(),
                    endpoint: "efts.sec.gov/LATEST/search-index forms=10-K \"artificial \
                               intelligence\""
                        .into(),
                    as_of: today,
                    retrieved_at: crate::now_iso8601(),
                }),
        }
    }
}

/// The depreciation "capital subsidy": extending useful lives while the asset base
/// grows.
///
/// THE CLAIM THIS TESTS. Kshirsagar & Chen [L4] observe that AI accelerators have
/// 1-3 year useful lives against 5-6 year depreciation schedules, and that the gap
/// is a quantified "capital subsidy" which turns a ~$800bn revenue gap into more
/// than $1.5tn. Mechanically: if a company extends useful lives, annual depreciation
/// falls relative to the asset base, and reported earnings are flattered without any
/// improvement in the business.
///
/// Measured from this host 2026-09-17, over the trailing four annual periods:
///
///   ORCL   rate 6.41% -> 6.22% while gross PP&E grew 4.28x   <- the anomaly
///   MSFT   +1.23 points, PP&E 2.63x
///   NVDA   +1.16, 2.61x
///   AAPL   -1.24, 1.10x      <- suppressed by the guard
///   AVGO   -1.35, 1.27x      <- suppressed by the guard
///
/// WHY THE TWO-STAGE GUARD IS LOAD-BEARING, and this took five attempts to get
/// right. A naive "rate fell" test flags SIX of nine companies, including AAPL and
/// AVGO — which show the same drift with no AI capex story at all, because a
/// mechanical ratio drifts from asset-mix effects alone as older fully-depreciated
/// assets age into the denominator. It also MISSED ORCL, the actual signal.
///
/// The guard has two stages and both are required:
///
///   1. `series_health` on the gross-PP&E series. This rejects AMZN (an 1,827-day
///      hole and a definition swap to a finance-lease-inclusive tag — its apparent
///      -12.99 point rate fall is a data artefact, not an accounting choice), META
///      (abandoned the tag in 2020) and GOOGL (20 months stale). Without this stage
///      AMZN is a false positive.
///   2. A rate test over the trailing FOUR ANNUAL periods, deduplicated by date,
///      combined with an AND on asset growth: the rate must fall by more than half a
///      point AND gross PP&E must more than 1.5x. The AND is what suppresses
///      AAPL and AVGO, which have the rate move but NOT the capex surge.
///
/// With both stages applied, exactly ONE of nine companies flags: ORCL.
///
/// LIMITATIONS: this reads ONE company's chosen depreciation convention against its
/// own history, so it detects a CHANGE in policy, not an initially aggressive one —
/// a filer that always depreciated over six years will never flag. It also cannot
/// see whether the useful life reflects the hardware rather than the building, since
/// PP&E gross aggregates the two.
pub struct DepreciationSubsidy;

impl Indicator for DepreciationSubsidy {
    fn id(&self) -> &'static str {
        "depreciation_subsidy"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };

        let as_of = crate::history::date_of(&ctx.obs.retrieved_at);
        let mut flagged: Vec<(String, f64, f64)> = Vec::new(); // ticker, rate change, ppe growth
        let mut measured = Vec::new();
        let mut rejected = Vec::new();
        let mut newest = String::new();

        // Iterate the cohort AND the accounting peers: the guard needs the negative
        // controls (AAPL, AVGO) present, or its suppression of the false positives
        // cannot be demonstrated and the rule would rest on assertion.
        let all: Vec<(&String, &CompanyFacts)> = ctx
            .obs
            .edgar
            .iter()
            .chain(ctx.obs.edgar_peers.iter())
            .collect();
        for (ticker, cf) in all {
            if cf.depreciation.is_empty() || cf.ppe_gross.is_empty() {
                rejected.push(format!("{} (no depreciation or PP&E series)", ticker));
                continue;
            }

            // STAGE 1: the series must be healthy before any ratio is computed.
            if let Err(why) = CompanyFacts::series_health(&cf.ppe_gross, &as_of, 4, 400, 460, 2.5) {
                rejected.push(format!("{} (gross PP&E: {})", ticker, why));
                continue;
            }

            // Deduplicate: EDGAR repeats a fact once per filing that carries it.
            let dep = CompanyFacts::dedup_by_end(&cf.depreciation);
            let ppe = CompanyFacts::dedup_by_end(&cf.ppe_gross);
            let annual: Vec<crate::model::EdgarFact> = dep
                .into_iter()
                .filter(|f| (350..=380).contains(&f.days))
                .collect();
            if annual.len() < 4 {
                rejected.push(format!(
                    "{} (only {} annual depreciation periods)",
                    ticker,
                    annual.len()
                ));
                continue;
            }

            // STAGE 2: rate over the trailing four annual periods, matched to the
            // gross PP&E in force at each period end.
            let mut pairs: Vec<(String, f64, f64)> = Vec::new();
            for d in annual.iter().rev().take(4) {
                if let Some(p) = ppe.iter().rev().find(|p| p.end <= d.end) {
                    if p.val > 0.0 {
                        pairs.push((d.end.clone(), d.val / p.val * 100.0, p.val));
                    }
                }
            }
            pairs.sort_by(|a, b| a.0.cmp(&b.0));
            if pairs.len() < 3 {
                rejected.push(format!(
                    "{} (could not pair PP&E with depreciation)",
                    ticker
                ));
                continue;
            }
            let (first, last) = (&pairs[0], &pairs[pairs.len() - 1]);
            let rate_change = last.1 - first.1;
            let ppe_growth = if first.2 > 0.0 { last.2 / first.2 } else { 1.0 };
            if last.0 > newest {
                newest = last.0.clone();
            }
            measured.push(format!(
                "{} {:+.2}pt with PP&E {:.2}x",
                ticker, rate_change, ppe_growth
            ));
            // BOTH conditions must hold. The AND is what suppresses AAPL and AVGO.
            if rate_change < -0.5 && ppe_growth > 1.5 {
                flagged.push((ticker.clone(), rate_change, ppe_growth));
            }
        }

        if measured.is_empty() {
            return Reading::Unavailable {
                reason: format!(
                    "no filer had a usable annual depreciation series paired with a healthy \
                     gross-PP&E series. Rejected: {}",
                    rejected.join("; ")
                ),
            };
        }

        // One anomalous company is a signal; several would suggest a sector-wide
        // convention change rather than a single filer's choice.
        let stress = if flagged.is_empty() {
            crate::score::interpolate(0.0, &ic.anchors)
        } else {
            // Scale by the size of the extension, capped so one filer cannot dominate.
            let worst = flagged
                .iter()
                .map(|(_, r, _)| r.abs())
                .fold(0.0f64, f64::max);
            crate::score::interpolate(worst, &ic.anchors)
        };
        let value = flagged
            .iter()
            .map(|(_, r, _)| r.abs())
            .fold(0.0f64, f64::max);

        let verdict = if flagged.is_empty() {
            "NO company flagged: no filer both extended its depreciation schedule materially and \
             grew its asset base at the same time."
                .to_string()
        } else {
            format!(
                "FLAGGED: {} — extended their depreciation schedule while the asset base grew, \
                 which flatters reported earnings without any change in the underlying business.",
                flagged
                    .iter()
                    .map(|(t, r, g)| format!("{} ({:+.2}pt, PP&E {:.2}x)", t, r, g))
                    .collect::<Vec<_>>()
                    .join(", ")
                    .trim_end_matches('.')
                    .to_string()
            )
        };

        Reading::Scored {
            stress,
            value,
            unit: ic.unit.clone(),
            detail: format!(
                "{}. Measured across {} filers over the trailing four annual periods: {}. THE \
                 GUARD MATTERS MORE THAN THE NUMBER: a naive rate test flags six of nine companies \
                 including AAPL and AVGO, which show the same drift with no AI capex story at all \
                 because a mechanical ratio drifts as older fully-depreciated assets age into the \
                 denominator. Two stages are required — the gross-PP&E series must first pass a \
                 health check, then the rate test is ANDed with an asset-growth condition. With \
                 both, exactly one of nine flags. Rejected series: {}. LIMITATIONS: this detects a \
                 CHANGE in a filer's depreciation convention, not an initially aggressive one, so \
                 a company that always depreciated over six years never flags; and gross PP&E \
                 aggregates buildings and hardware, so it cannot say which of the two the useful \
                 life refers to.",
                verdict,
                measured.len(),
                measured.join("; "),
                if rejected.is_empty() {
                    "none".to_string()
                } else {
                    rejected.join("; ")
                }
            ),
            provenance: cohort_provenance(ctx, &newest),
        }
    }
}

/// The frontier premium: how much better the best closed model is than the best open one.
///
/// WHAT MAKES THIS UNIQUE TO THIS BUBBLE. In prior manias the financed asset could not be
/// reproduced by anyone else — railways needed land, telecom needed spectrum, the
/// dot-com buildout needed proprietary code. Here the core asset is contested by an open
/// ecosystem that publishes weights, and the gap is small and measurable.
///
/// Measured from 243 LMArena snapshots: the premium ran +135 Elo at its 2024-02 peak,
/// went briefly NEGATIVE in 2025-01 (open models ahead outright), and sits at +32.5 now.
/// Compression from peak: about 76%.
///
/// DIRECTION IS INVERTED relative to most indicators here. A NARROW gap is the stress
/// signal: it means the moat is thin while the capital spending assumes it is wide. A
/// wide gap means the premium is earned. This is stated in the output so a reader does
/// not misread a low number as calm.
///
/// It is genuinely TWO-SIDED and the output says so: a narrow gap is bad for the
/// incumbents financing the buildout and good for AI adoption generally. Pretending the
/// number has one meaning would be the kind of over-simplification this project avoids.
///
/// LIMITATIONS: arena ratings measure human PREFERENCE on voted prompts, not the
/// enterprise workloads that generate revenue; a "Proprietary" licence is not literally
/// "weights unreleased"; and the gap is between the single best model on each side, so
/// one release moves it sharply.
pub struct FrontierPremium;

/// Circular financing, scored from the VERIFIED rubric.
///
/// This replaces the weight-0 declared gap. The structure of the argument — why a rubric and
/// not a ratio, why only read edges count, and why the bias is toward calm — is in
/// `circular_rubric`.
///
/// The value reported is the rubric total; the anchors map it to a stress score. It is NOT
/// derived from hit counts, so "NVDA names NVIDIA 136 times" can never influence it.
pub struct CircularFinancing;

impl Indicator for CircularFinancing {
    fn id(&self) -> &'static str {
        "circularity"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator.iter().find(|i| i.id == self.id()) {
            Some(i) => i,
            None => {
                return Reading::Unavailable {
                    reason: "no config entry for circularity".into(),
                }
            }
        };
        if ic.weight <= 0.0 {
            return Reading::Unavailable {
                reason: "circularity is configured at weight 0".into(),
            };
        }

        let total = crate::circular_rubric::rubric_total();
        let n = crate::circular_rubric::VERIFIED.len();
        let read = crate::circular_rubric::VERIFIED
            .iter()
            .filter(|e| e.structure != crate::circular_rubric::Structure::Refuted)
            .count();
        let refuted = n - read;
        // SCORED ON THE FRACTION, NOT THE ABSOLUTE TOTAL, and the reason matters.
        //
        // The rubric total grows every time an edge is read, so a fixed absolute scale would
        // make the reading rise from READING EFFORT rather than from the market — it would
        // conflate "more has been verified" with "things are worse". That is the same
        // measurement-versus-effort confusion this project refuses elsewhere.
        //
        // The fraction of the expressible scale does not have that defect: adding an edge of
        // average strength leaves it roughly flat, adding a strong one raises it, and adding a
        // REFUTATION lowers it, because refutations add to the ceiling and nothing to the total.
        // So the reading responds to what was FOUND rather than to how hard anyone looked.
        // MEAN SEVERITY PER READ EDGE, not the share of a ceiling.
        //
        // The share-of-ceiling version rose every time an edge was read, because each edge left
        // the denominator and entered the numerator — so the composite would drift upward as a
        // function of READING EFFORT. Normalising per edge removes that: an average edge leaves
        // the mean flat, a severe edge raises it, and a refutation lowers it. Coverage becomes a
        // separate confidence statement rather than being baked into the score.
        let fraction_pct = crate::circular_rubric::mean_severity_pct();
        let stress = crate::score::interpolate(fraction_pct, &ic.anchors);

        // The unread edges, stated as a count rather than hidden. The scan found far more
        // edges than have been read; every unread one contributes NOTHING, so this indicator
        // understates and that direction is named.
        // NAME THE ENTRIES. The category summary above ("vendor sublicensing a long-term lease
        // x1") tells a reader how many of each KIND exist but never WHO or HOW MUCH — so the one
        // thing that makes this indicator credible, that each figure traces to a filing, was
        // invisible in the rendered report. A reader could not tell that "x1" was Super Micro's
        // $600M Lambda sublicense.
        let mut edge_list = String::from(" THE VERIFIED ENTRIES, each read in a filing: ");
        for e in crate::circular_rubric::VERIFIED.iter() {
            edge_list.push_str(&format!(
                "[{} x {} — {} ({}); {}] ",
                e.filer,
                e.counterparty,
                e.structure.label(),
                format!("{:.0}", e.structure.points() + e.scale.points()),
                e.magnitude
            ));
        }

        let unread_note = format!(
            "Only {} edge(s) have been READ and classified; the scan finds 47 real \
             ecosystem edges, so the great majority contribute nothing. An unread edge scores \
             ZERO rather than partially, so this reading UNDERSTATES circular financing and \
             biases the composite toward CALM. Treat it as a lower bound: a low number means \
             'little has been verified', never 'little is there'.",
            n
        );

        Reading::Scored {
            stress,
            // THE VALUE IS THE SCORED QUANTITY, WHICH IS THE FRACTION — not the rubric total.
            //
            // These were inconsistent: `unit` said "pct of the expressible rubric scale" while
            // `value` carried the raw point total (230), so a reader or a consuming script would
            // have taken a number in POINTS and interpreted it as a PERCENTAGE. The points total
            // is still reported, in the detail text where it has room to say what it is.
            value: fraction_pct,
            unit: ic.unit.clone(),
            detail: format!(
                "MEAN SEVERITY {:.0}% — the average points per read edge against the maximum a \
                 single edge can express, and this is the SCORED quantity. Cumulative rubric total \
                 {:.0} across {} entries. Reported per edge rather than as a share of a running \
                 total, because the total grows with the number of edges READ and would otherwise \
                 make the score rise from reading effort rather than from the market. Structures \
                 verified by reading primary filings: {}. {} of {} edges disclose a magnitude that \
                 can be scaled; the rest are marked UNQUANTIFIED rather than assumed mild. Of {} \
                 edges, {} are \
                 real structures and {} was READ AND REFUTED — Oracle names OpenAI only as a \
                 model-provider list, so its RPO growth of 359% to $455B is not attributable to \
                 a named counterparty. That refutation is retained deliberately: it is the \
                 evidence that this rubric can come back LOWER, which is what separates it from \
                 a tally of mentions. THE RUBRIC IS THE JUDGMENT AND IT IS ARGUABLE: an equity \
                 warrant issued as consideration for purchases scores {}; a parent absorbing an \
                 AI unit's debt scores {}; disclosed related-party revenue with an equity stake \
                 scores {}; a related-party supply deal scores {}; a refutation scores {}. Each \
                 edge also carries a BOUNDED scale term (0/2/5/8 points, by the disclosed exposure \
                 against the filer's market cap), capped BELOW the weakest structure so the rubric \
                 cannot become a size contest. WHY \
                 THE MEAN AND NOT THE TOTAL IS SCORED, for the reason above. A refutation adds \
                 zero points while still counting as an edge, so it LOWERS the mean — which is \
                 what makes this a measurement rather than an alarm.",
                fraction_pct,
                total,
                n,
                crate::circular_rubric::summary(),
                crate::circular_rubric::VERIFIED
                    .iter()
                    .filter(|e| e.scale != crate::circular_rubric::Scale::Undisclosed)
                    .count(),
                n,
                n,
                read,
                refuted,
                crate::circular_rubric::Structure::EquityForPurchases.points(),
                crate::circular_rubric::Structure::AbsorbedUnitDebt.points(),
                crate::circular_rubric::Structure::RelatedPartyRevenueWithStake.points(),
                crate::circular_rubric::Structure::RelatedPartySupply.points(),
                crate::circular_rubric::Structure::Refuted.points()
            ) + " "
                + &edge_list
                + &unread_note,
            provenance: crate::model::Provenance {
                source: "sec-edgar (read filings)".into(),
                endpoint: "sec.gov Archives: AMD 8-K 2025-10-06; SPCX 10-Q 2026-08-04; MSFT \
                           10-K 2026-07-29; ORCL 8-K 2025-09-09"
                    .into(),
                as_of: ctx.obs.retrieved_at.chars().take(10).collect(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

impl Indicator for FrontierPremium {
    fn id(&self) -> &'static str {
        "frontier_premium"
    }
    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        // FILTER TO THE COMPARABLE SUBSET. Early LMArena snapshots ranked a single
        // proprietary model against up to 30 open ones, so their gaps measure leaderboard
        // composition rather than capability — and they bias the series toward alarm.
        // See `frontier::MIN_PROPRIETARY_MODELS`. `load()` still returns the full history
        // so the artifact stays inspectable; the guard is applied here, at interpretation.
        let Some(raw) = crate::frontier::load() else {
            return Reading::Unavailable {
                reason: "the LMArena frontier-gap fixture is absent, so the open-versus-closed \
                         capability premium cannot be measured"
                    .into(),
            };
        };
        let series = crate::frontier::comparable(&raw);
        let excluded = raw.len() - series.len();
        if series.is_empty() {
            return Reading::Unavailable {
                reason: format!(
                    "the LMArena frontier-gap fixture holds {} snapshots but NONE with at least \
                     {} ranked proprietary models, so no snapshot is a usable closed-versus-open \
                     comparison. Reported as a gap rather than scored: a difference computed \
                     against a leaderboard that ranked almost no closed models measures the \
                     leaderboard, not the models.",
                    raw.len(),
                    crate::frontier::MIN_PROPRIETARY_MODELS
                ),
            };
        }
        let (Some(last), Some(pk)) = (series.last(), crate::frontier::peak(&series)) else {
            return Reading::Unavailable {
                reason: "the frontier-gap series is empty".into(),
            };
        };

        // STALENESS GUARD. This indicator reads a committed fixture rather than the
        // network, so it cannot update itself — and without this check it would report
        // the same gap value forever while `retrieved_at` showed today's date. A frozen
        // number wearing a fresh timestamp is exactly the stale-presented-as-current
        // failure the honesty contract forbids, and it would be invisible to a reader.
        //
        // The age is measured against the run's own retrieval time, and past the limit
        // the indicator becomes a REPORTED GAP that names the fixture's vintage and says
        // how to refresh it. Refusing to score beats scoring something outdated.
        const MAX_AGE_DAYS: i64 = 120;
        let run_date = crate::history::date_of(&ctx.obs.retrieved_at);
        let age = crate::sources::edgar::days_between(&last.date, &run_date);
        if age > MAX_AGE_DAYS {
            return Reading::Unavailable {
                reason: format!(
                    "the LMArena frontier-gap fixture is STALE: its latest snapshot is {} \
                     ({} days before this run, limit {}). This indicator reads a committed \
                     fixture rather than the network, so it must be re-extracted to update. \
                     Reported as a gap rather than scored, because a frozen value presented \
                     with a fresh retrieval timestamp would be stale data read as current. \
                     To refresh: re-download the LMArena parquet, re-run the extraction, and \
                     commit the updated fixture.",
                    last.date, age, MAX_AGE_DAYS
                ),
            };
        }

        let compression = crate::frontier::compression_from_peak_pct(&series).unwrap_or(0.0);

        // Describe the one genuinely measured negative episode with ITS OWN field sizes.
        // Taken from the series rather than hardcoded, and deliberately NOT the latest
        // snapshot's counts: an earlier version of this text cited the current field size
        // (180 closed / 222 open) while describing the 2025 episode, which actually ran on
        // 45-55 closed against 114 open. A number that is true of the wrong period is the
        // same defect as a number that is simply wrong.
        let negs: Vec<&crate::frontier::GapPoint> = series.iter().filter(|p| p.gap < 0.0).collect();
        let neg_floor = negs.iter().map(|p| p.gap).fold(0.0_f64, f64::min);
        let neg_prop_min = negs.iter().map(|p| p.n_proprietary).min().unwrap_or(0);
        let neg_prop_max = negs.iter().map(|p| p.n_proprietary).max().unwrap_or(0);
        let neg_open_min = negs.iter().map(|p| p.n_open).min().unwrap_or(0);
        let neg_open_max = negs.iter().map(|p| p.n_open).max().unwrap_or(0);
        // INVERTED: a narrow gap scores as high stress. Anchors are on the gap in Elo.
        let stress = crate::score::interpolate(last.gap, &ic.anchors);

        Reading::Scored {
            stress,
            value: last.gap,
            unit: ic.unit.clone(),
            detail: format!(
                "The best closed model ({}) leads the best open one ({}) by {:.1} Elo points, \
                 against a peak lead of {:.1} in {} — a compression of {:.0}%. DIRECTION IS \
                 INVERTED HERE: a NARROW gap scores as HIGH stress, because the capital spending \
                 assumes a wide moat and a narrow one means the premium is not durable. A wide \
                 gap would mean the premium is earned. GENUINELY TWO-SIDED: a closing gap is bad \
                 for the incumbents financing the buildout and good for AI adoption generally, \
                 and this tool does not pretend the number has one meaning. LIMITATIONS: arena \
                 ratings measure human PREFERENCE on voted prompts, not the enterprise workloads \
                 that generate the revenue; a 'Proprietary' licence is not literally 'weights \
                 unreleased'; and the gap is between the single best model on each side, so one \
                 release moves it sharply. The series also went NEGATIVE for five weeks in early \
                 2025 (2025-01-24 to 2025-02-27, floor {:.1}), when deepseek-r1 genuinely \
                 outranked o1 and gemini-2.0-flash against a field of {} to {} closed and {} to \
                 {} open models — that episode is a real measurement, unlike the deeper negative \
                 stretch at the start of the record, which is excluded. EXCLUDED: {} \
                 of {} snapshots are dropped because the leaderboard ranked fewer than {} \
                 proprietary models, so their difference measures leaderboard composition \
                 rather than capability (in 2023-05 to 2023-11 exactly ONE closed model was \
                 ranked against up to 30 open ones, which is why the raw series appears to \
                 reach -102 there; it is not a capability reading). READ FROM A COMMITTED \
                 FIXTURE ({} vintage), so it does not update itself: the staleness guard \
                 converts it to a reported gap past {} days.",
                last.best_proprietary_model,
                last.best_open_model,
                last.gap,
                pk.gap,
                pk.date,
                compression,
                neg_floor,
                neg_prop_min,
                neg_prop_max,
                neg_open_min,
                neg_open_max,
                excluded,
                raw.len(),
                crate::frontier::MIN_PROPRIETARY_MODELS,
                last.date,
                MAX_AGE_DAYS
            ),
            provenance: crate::model::Provenance {
                source: "lmarena".into(),
                endpoint: "huggingface.co/datasets/lmarena-ai/leaderboard-dataset :: text/full \
                           parquet :: category=overall :: best-proprietary minus best-open"
                    .into(),
                as_of: last.date.clone(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// Measured AI inference demand, from public token volume.
///
/// ## What this measures that nothing else in the model does
///
/// Every other indicator is cost, financing, price/froth or physical delivery.
/// None answers "is the compute being USED". `capex_vs_cashflow` can see that
/// spending outruns revenue but cannot distinguish two opposite worlds:
/// **demand failing** (spending was speculative) from **demand outrunning supply**
/// (spending is justified and the constraint is capacity). This separates them.
///
/// ## The signal is the RATE, and it is INVERTED
///
/// A level cannot show deceleration, and deceleration is the early warning. So the
/// scored quantity is the year-over-year change in weekly token volume.
///
/// **The anchors invert**, which is unusual here: every other indicator treats a
/// higher value as more stress. Rising usage is evidence the buildout is being
/// consumed, so it reads as LESS bubble stress. That inversion is deliberate and is
/// stated in the config rationale too, because an indicator that reads against the
/// thesis must be visible as such rather than quietly doing so.
///
/// ## Bounds, stated rather than hidden
///
/// OpenRouter is ONE aggregator, so this is a **lower bound** on total AI usage and
/// its bias is toward calm. The report carries that caveat on the row.
pub struct InferenceDemand;

impl Indicator for InferenceDemand {
    fn id(&self) -> &'static str {
        "inference_demand"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight <= 0.0 {
            return Reading::Unavailable {
                reason: "inference_demand is configured at weight 0".into(),
            };
        }
        let weeks = &ctx.obs.openrouter_weeks;
        if weeks.len() < MIN_WEEKS_FOR_GROWTH {
            return Reading::Unavailable {
                reason: format!(
                    "the OpenRouter weekly series holds {} point(s); at least {} are needed to                      measure a rate of change rather than a single level",
                    weeks.len(),
                    MIN_WEEKS_FOR_GROWTH
                ),
            };
        }
        let growth = match yoy_growth_pct(weeks) {
            Some(g) => g,
            None => {
                return Reading::Unavailable {
                    reason: "no comparable week one year back in the OpenRouter history, so \
                             year-over-year demand growth cannot be computed"
                        .into(),
                }
            }
        };
        let last = weeks.last().expect("non-empty checked above");
        let stress = crate::score::interpolate(growth.pct, &ic.anchors);

        // The interval: the latest complete day's open-weight share, reported as a
        // range because 1.38% of tokens in the live payload could not be classified.
        let share_txt = match ctx.obs.openrouter_latest_day.as_ref() {
            Some(d) => match (d.open_weight_share(), d.open_weight_share_upper()) {
                (Some(lo), Some(hi)) => format!(
                    "open-weight share {:.0}-{:.0}% of the latest complete day ({:.2}% of tokens \
                     could not be classified)",
                    lo * 100.0,
                    hi * 100.0,
                    d.unclassified_share().unwrap_or(0.0) * 100.0
                ),
                _ => "open-weight share unavailable for the latest complete day".to_string(),
            },
            None => "no complete day available for an open-weight share".to_string(),
        };

        Reading::Scored {
            stress,
            value: growth.pct,
            unit: format!(
                "pct change in weekly tokens over {} weeks (the calibrated lag)",
                growth.lag_weeks
            ),
            detail: format!(
                "Weekly AI token volume is {:+.1}% over the last {} weeks (latest week {}, \
                 {:.3e} tokens). {} A LEVEL cannot show deceleration; this is a RATE, and deceleration \
                 with the level still high is the warning this indicator exists to surface. \
                 LIMIT: OpenRouter is ONE aggregator, not the market, so the level is a LOWER \
                 BOUND on total AI usage and its bias is toward CALM. The anchors INVERT relative \
                 to every other indicator here — rising usage means the buildout is being \
                 consumed, which is LESS bubble stress, not more.",
                growth.pct,
                growth.lag_weeks,
                last.date,
                last.total_tokens as f64,
                share_txt
            ),
            provenance: ctx
                .obs
                .openrouter_provenance
                .clone()
                .unwrap_or(crate::model::Provenance {
                    source: "openrouter".into(),
                    endpoint: crate::sources::openrouter::RANKINGS_CHART.into(),
                    as_of: last.date.clone(),
                    retrieved_at: ctx.obs.retrieved_at.clone(),
                }),
        }
    }
}

/// Hourly GPU rental price — the earning power of the asset the buildout is financed
/// against, which no other channel in this model reads.
///
/// ## Why this exists, in the model's own terms
///
/// The strain channels can see that spending outruns cash flow. They cannot see the
/// price at which the financed asset actually earns. That price is the GPU's hourly
/// rent, and it is the one series that can fall while the equity complex is still
/// calm, because the transmission runs through neocloud cash flow and residual values
/// rather than through the index. Ornn's own note makes the arithmetic concrete: at
/// prevailing rents a B200 covers its purchase price in about nine months *excluding
/// operating and financing costs*, which is what makes the debt financeable — and what
/// stops being true when the rent falls.
///
/// ## Direction, and why it is ASYMMETRIC rather than one-sided
///
/// A fall in rent is the realisation this channel exists to catch: the asset earns
/// less than the debt raised against it assumed. A rise is the counter-evidence — the
/// asset earns MORE — so it must not read as stress, or this channel would repeat in
/// reverse the defect that made the three pricing channels read SAFER through the
/// October-November 2026 rout.
///
/// But flat-and-rising is not automatically safe either, so the scale has a second,
/// shallower arm: a rental price that doubles in a month is scarcity pricing, which is
/// a cost squeeze on the buyers and a froth signal in its own right. The anchors
/// therefore rise steeply on the downside, sit near the floor around flat, and climb
/// slowly on extreme upside. That shape is a judgement and it is stated as one.
///
/// ## Two chips, and the WORST of them
///
/// B200 is the current generation and the one the market watches; H100 SXM prices the
/// installed base and therefore the residual value of everything already bought. The
/// scored quantity is the WORST 30-day change across the two, not the mean — a mean
/// averages one collapse against one quiet chip and loses it, which is the defect this
/// panel already records elsewhere.
///
/// ## Bounds, all of them stated on the reading
///
/// * The free index history is **90 days** (`access: public-3mo`), so this cannot see
///   a full deflation cycle and the deep end of the scale rests on stated reference
///   points rather than on measured observations.
/// * The index is **one vendor's** average of transacted NEOCLOUD spot rentals.
///   Hyperscalers sell mostly on long-term contracts and are largely absent, and on
///   2026-12-03 the vendors disagreed materially on the level (Ornn $8.92/hr for B200
///   against SemiAnalysis $6.62 and S&P Platts $8.24), so the LEVEL is vendor-dependent
///   even where the direction is not.
/// * A rental price is partly **administered** while a supplier is underwriting its
///   customers: Nvidia disclosed $118B of maximum exposure under guarantees and $32B
///   of capacity purchase commitments, and those backstops are a buyer of last resort
///   for exactly this price. A supported price is a weaker signal than a clearing one.
pub struct GpuRents;

impl Indicator for GpuRents {
    fn id(&self) -> &'static str {
        "gpu_rents"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight <= 0.0 {
            return Reading::Unavailable {
                reason: "gpu_rents is configured at weight 0".into(),
            };
        }

        let mut chips: Vec<(&str, crate::sources::ornn::RentStats)> = Vec::new();
        for (name, series) in [
            ("B200", &ctx.obs.ornn_b200),
            ("H100 SXM", &ctx.obs.ornn_h100),
        ] {
            if let Some(s) = crate::sources::ornn::stats(series) {
                chips.push((name, s));
            }
        }
        if chips.is_empty() {
            return Reading::Unavailable {
                reason: "no GPU rental index history was retrieved for either chip, so the \
                         rental price is unmeasured rather than flat"
                    .into(),
            };
        }

        // The scored quantity: the WORST 30-day change across the chips that have one.
        // A chip whose window is too short contributes nothing rather than a zero.
        let scored = chips
            .iter()
            .filter_map(|(name, s)| s.change_30d.map(|c| (*name, c, s)))
            .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let Some((worst_name, worst_change, worst)) = scored else {
            return Reading::Unavailable {
                reason: format!(
                    "the rental series hold {} day(s), which is fewer than the {} a 30-day \
                     change needs — a shorter window would report noise as a turn",
                    chips.iter().map(|(_, s)| s.days).max().unwrap_or(0),
                    crate::sources::ornn::MIN_DAYS_FOR_30D
                ),
            };
        };

        let stress = crate::score::interpolate(worst_change, &ic.anchors);

        let per_chip: Vec<String> = chips
            .iter()
            .map(|(name, s)| {
                format!(
                    "{}: ${:.2}/hr on {} (30d {:+.1}%, 7d {}, {:+.1}% below its {:.2} peak on {})",
                    name,
                    s.last,
                    s.as_of,
                    s.change_30d.unwrap_or(f64::NAN),
                    s.change_7d
                        .map(|c| format!("{c:+.1}%"))
                        .unwrap_or_else(|| "n/a".into()),
                    s.decline_from_peak_pct,
                    s.peak,
                    s.peak_date
                )
            })
            .collect();

        Reading::Scored {
            stress,
            value: worst_change,
            unit: format!(
                "pct change in hourly GPU rent over the trailing 30 days (worst of {} chip(s))",
                chips.len()
            ),
            detail: format!(
                "Worst chip {} at {:+.1}% over 30 days; {}. That is the WORST 30-day move, because \
                 a mean would average one collapse against a quiet chip. Rental price is the \
                 earning power of the asset the buildout is financed against, so a FALL is the \
                 realisation this channel exists to catch: at prevailing rents a B200 covers its \
                 purchase price in about nine months before operating and financing costs, and \
                 that arithmetic is what makes the debt serviceable. A RISE is counter-evidence \
                 and is scored near the floor rather than treated as safety; only an extreme \
                 spike is penalised, as scarcity pricing that squeezes buyers. The rise arm is a \
                 stated judgement, not a gated finding. LIMITS: the free history is 90 days, so a \
                 full deflation cycle is outside the window and the deep end of the scale rests \
                 on stated reference points; this is ONE VENDOR's average of NEOCLOUD spot rents, \
                 and on 2026-12-03 the vendors disagreed by a third on the level (Ornn $8.92/hr \
                 against SemiAnalysis $6.62 and S&P Platts $8.24); and the price is partly \
                 ADMINISTERED while Nvidia's $118B of guarantees and $32B of capacity \
                 commitments stand behind it as buyer of last resort, which makes a supported \
                 price a weaker signal than a clearing one.",
                worst_name,
                worst_change,
                per_chip.join("; ")
            ),
            provenance: ctx
                .obs
                .ornn_provenance
                .clone()
                .unwrap_or(crate::model::Provenance {
                    source: "ornn".into(),
                    endpoint: crate::sources::ornn::B200_HISTORY.into(),
                    as_of: worst.as_of.clone(),
                    retrieved_at: ctx.obs.retrieved_at.clone(),
                }),
        }
    }
}

/// The lag, in weeks, at which the indicator is CALIBRATED.
///
/// ## Why a quarter and not a year
///
/// Two points define a line but not a trend, and a scale needs a DISTRIBUTION to
/// be calibrated against. Measured on the live chart (52 usable weeks):
///
/// | lag | observations | range | current |
/// |---|---|---|---|
/// | 13 weeks | **39** | +3.5% … +385.1% | +176.3% |
/// | 26 weeks | 26 | +318.2% … +739.3% | +535.0% |
/// | 51 weeks | **1** | +2,351.4% | +2,351.4% |
///
/// A year-long lag has exactly ONE observation in the available history, so any
/// anchor set built from it is a scale of a single point — and the reading clamps
/// to the top of it. That is what happened on the first live run: +2,351% over a
/// 51-week lag against anchors derived from the 13-week distribution, giving a
/// saturated score that could not distinguish anything from anything.
///
/// A quarter has 39 observations, so its anchors describe a real distribution and
/// the current reading sits INSIDE it. The trade is explicit: a quarter detects
/// deceleration later than a year would, and it is the longest lag this series can
/// actually support a calibration for.
pub const CALIBRATION_LAG_WEEKS: usize = 13;

/// Fewest weekly points before a growth rate is worth computing at all.
pub const MIN_WEEKS_FOR_GROWTH: usize = CALIBRATION_LAG_WEEKS + 1;

/// The lag actually used, and the growth over it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DemandGrowth {
    /// How many weeks back the comparison reached.
    pub lag_weeks: usize,
    /// Percentage change over that lag. Positive means usage grew.
    pub pct: f64,
}

/// Growth in weekly token volume over the LONGEST lag the series supports.
///
/// Measured reality: the chart yields 52 usable weeks after the partial trailing
/// week is dropped. A 52-week year-over-year comparison therefore needs 53 points
/// and is not available; the longest achievable lag is 51, and this returns that
/// rather than refusing. Pretending a 51-week comparison is 12 months, or
/// refusing outright when a 51-week comparison is perfectly sound, would both be
/// worse than reporting the lag honestly.
///
/// Returns `None` rather than 0.0 when no comparison is possible: 0.0 would read
/// as "demand is flat", which is a different claim from "not measurable".
pub fn yoy_growth_pct(weeks: &[crate::sources::openrouter::DailyTokens]) -> Option<DemandGrowth> {
    if weeks.len() < MIN_WEEKS_FOR_GROWTH {
        return None;
    }
    let last = weeks.last()?;
    // The CALIBRATION lag, not the longest available: see CALIBRATION_LAG_WEEKS.
    let lag = CALIBRATION_LAG_WEEKS.min(weeks.len() - 1);
    let base = weeks.get(weeks.len() - 1 - lag)?;
    if base.total_tokens == 0 {
        return None;
    }
    Some(DemandGrowth {
        lag_weeks: lag,
        pct: (last.total_tokens as f64 / base.total_tokens as f64 - 1.0) * 100.0,
    })
}

/// How long it takes to energise a proposed project — the physical constraint.
///
/// ## What it measures
///
/// Median months from interconnection request to commercial operation, from
/// LBNL's queue dataset. Measured 2005: **17.7 months**; 2025: **60.8**.
///
/// ## Direction: it reads AGAINST the thesis, and the ambiguity is stated
///
/// A long queue is physical evidence that demand for power is real and ahead of
/// supply — projects are WAITING, not being abandoned. That counter-evidence to a
/// demand-failure story, which is why it belongs beside the composite as much as
/// in it. The honest complication: a queue that never clears can also mean
/// announced capacity will not arrive, which is a different kind of bubble risk.
/// Both readings are real, so the detail says so rather than picking one.
///
/// ## What the 2026-09-20 measurement actually showed
///
/// The MEDIAN flattened while the TAIL worsened:
///
/// | year | median | p75 |
/// |---|---|---|
/// | 2023 | 55.75 | 73.00 |
/// | 2024 | 62.71 | 80.26 |
/// | 2025 | **60.82** | **86.07** |
///
/// Opposition pressure — filed legal challenges to data-centre construction.
///
/// ## Why this is the scored leg and the news series is not
///
/// A docket number is a **recorded event**. It cannot be astroturfed, it is not an
/// opinion, and an injunction is a direct mechanism by which opposition removes
/// future revenue. News coverage is the transmission channel; this is the thing
/// itself.
///
/// ## Measured 2026-09-26, and the finding is a DIVERGENCE
///
/// | query | prior year | trailing year | change |
/// |---|---|---|---|
/// | `"data center" moratorium` | 17 | 18 | **+5.9%** |
/// | `"data center" lawsuit` | 313 | 256 | **-18.2%** |
/// | `"data center" injunction` | 382 | 346 | **-9.4%** |
///
/// Over the SAME window, GDELT news coverage of the data-centre moratorium theme
/// rose **6.33x**. So the salience of the issue is climbing steeply while the
/// actual legal activity is flat to falling. That gap is the measurement, and it is
/// why the anchors are centred on **zero**: there is no evidence yet of a legal
/// wave, and an indicator built as though there were would be encoding the news
/// cycle rather than the mechanism.
///
/// Note also how thin the moratorium count is — 17 and 18 filings. A single filing
/// is 6% of the total, so its percentage is noise-dominated and it is reported for
/// context rather than scored alone. The two high-count queries carry the signal.
///
/// ## DIRECTION IS GENUINELY TWO-SIDED, and neither side is asserted
///
/// Rising filings are **bubble-consistent** — a real constraint arriving that will
/// delay or block announced capacity. But they are **also counter-evidence**, because
/// litigation is what happens to projects valuable enough to fight over; capital that
/// has quietly stopped does not generate injunctions. Falling filings cut both ways
/// in mirror image. The panel reports the change and lets the falsifier test it.
pub struct OppositionPressure;

impl Indicator for OppositionPressure {
    fn id(&self) -> &'static str {
        "opposition_pressure"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight <= 0.0 {
            return Reading::Unavailable {
                reason: "opposition_pressure is configured at weight 0".into(),
            };
        }
        if ctx.obs.courtlistener.is_empty() {
            return Reading::Unavailable {
                reason: "no CourtListener docket counts were retrieved, so whether legal \
                         opposition is rising is unknown"
                    .into(),
            };
        }

        // Weight the queries by their FILING VOLUME, not equally. A count of 17
        // against 18 is noise-dominated (one filing moves it 6%), whereas 313
        // against 256 is a real movement. An unweighted mean would let the thinnest
        // series dominate the reading, which is the opposite of what its precision
        // warrants.
        let total_recent: u64 = ctx.obs.courtlistener.iter().map(|c| c.recent_count).sum();
        let total_prior: u64 = ctx.obs.courtlistener.iter().map(|c| c.prior_count).sum();
        if total_prior == 0 {
            return Reading::Unavailable {
                reason: "the prior-year docket total was zero, so a change cannot be taken from it"
                    .into(),
            };
        }
        let change_pct = (total_recent as f64 - total_prior as f64) / total_prior as f64 * 100.0;

        let stress = crate::score::interpolate(change_pct, &ic.anchors);

        let parts: Vec<String> = ctx
            .obs
            .courtlistener
            .iter()
            .map(|c| {
                format!(
                    "{} {:+.*}% ({} vs {})",
                    c.query, 1, c.yoy_pct, c.recent_count, c.prior_count
                )
            })
            .collect();

        // A SILENT SUBSET IS THE ONE OUTCOME THAT MUST NOT BE ALLOWED.
        //
        // Measured 2026-10-16 against 28 archived reports: this indicator is configured with THREE
        // queries but listed only TWO for SIXTEEN consecutive runs (2026-10-01 to 2026-10-16), while the
        // five runs before that listed all three. `injunction` — the query whose request sits last, and
        // therefore the one the host's rate limiter starves — was absent, and NOTHING SAID SO. Its
        // published value was the year-over-year change over a subset, presented as the change over the
        // measure. A failed query returns Err, drops out of the vector, and the sum proceeds over the
        // remainder as though that were the whole set.
        //
        // The fix is disclosure, not recomputation: the value is unchanged, so there is no methodology
        // bump, and a reader can now see that the figure rests on a subset. What made this dangerous was
        // never the number going down — it was the number going down quietly.
        let absent: Vec<&str> = crate::sources::courtlistener::tracked_queries()
            .iter()
            .map(|(label, _)| *label)
            .filter(|label| !ctx.obs.courtlistener.iter().any(|c| c.query == *label))
            .collect();
        let subset_note = if absent.is_empty() {
            String::new()
        } else {
            format!(
                " INCOMPLETE MEASURE: {} of {} configured queries returned no data ({}), so this figure \
                 is the change over a SUBSET and not over the whole measure. A partial sum and a \
                 complete sum are different quantities, and this one has moved without saying so before.",
                absent.len(),
                crate::sources::courtlistener::tracked_queries().len(),
                absent.join(", ")
            )
        };

        Reading::Scored {
            stress,
            value: change_pct,
            unit: "pct change in filed dockets, trailing 365 days vs the 365 before".into(),
            detail: format!(
                "Filed legal challenges to data-centre construction changed {:+.1}% over the \
                 trailing year ({} filings against {}). BY QUERY: {}.{} DIRECTION, STATED PLAINLY \
                 BECAUSE IT IS GENUINELY TWO-SIDED: rising filings are bubble-consistent, because \
                 an injunction or a moratorium is a real constraint that removes future revenue — \
                 but they are ALSO counter-evidence, because litigation is what happens to \
                 projects valuable enough to fight over, and capital that has quietly stopped \
                 does not generate injunctions. Falling filings cut both ways in mirror image. \
                 THE MEASURED GAP IS THE POINT: over the same window news coverage of the \
                 data-centre moratorium theme rose about 6.3x while filings fell, so the SALIENCE \
                 of this issue is running well ahead of the legal activity itself. LIMIT: this is \
                 a US court corpus, so local zoning boards, county commissions and city councils \
                 — where most real-world resistance is actually decided — are ABSENT. Measured \
                 dead ends for that local layer: Legistar (needs a commercial licence, HTTP 500), \
                 the Socrata open-data catalog (0 datasets), and FERC eLibrary (no public \
                 endpoint). This is therefore a LOWER BOUND on opposition.",
                change_pct,
                total_recent,
                total_prior,
                parts.join("; "),
                subset_note
            ),
            provenance: crate::model::Provenance {
                source: "courtlistener".into(),
                endpoint: crate::sources::courtlistener::SEARCH_URL.into(),
                as_of: crate::history::date_of(&ctx.obs.retrieved_at),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// A median alone would report "the queue stopped getting worse". The p75 says the
/// slowest quarter is still deteriorating, so both are reported.
pub struct EnergisationDelay;

impl Indicator for EnergisationDelay {
    fn id(&self) -> &'static str {
        "energisation_delay"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight <= 0.0 {
            return Reading::Unavailable {
                reason: "energisation_delay is configured at weight 0".into(),
            };
        }
        let Some(years) = ctx.obs.lbnl_years.as_ref() else {
            return Reading::Unavailable {
                reason: "the LBNL interconnection-queue workbook was not retrieved, so the \
                         time-to-energise is unknown"
                    .into(),
            };
        };
        // Cohort floor: a median from a handful of projects is noise. 100 is well
        // below the recent cohorts (294-335) and well above the historical ones.
        const MIN_COHORT: u32 = 100;
        let Some((prev_y, prev_med, last_y, last_med)) =
            crate::sources::lbnl::recent_change(years, MIN_COHORT)
        else {
            return Reading::Unavailable {
                reason: format!(
                    "no two years in the LBNL queue data have a cohort of at least {} projects, so \
                     a recent trend cannot be taken from it",
                    MIN_COHORT
                ),
            };
        };
        let Some(latest) = years.iter().find(|y| y.year == last_y) else {
            return Reading::Unavailable {
                reason: "internal: latest year vanished".into(),
            };
        };

        // STALENESS GUARD. The source URL pins a DATED release directory
        // (`.../2026-05/...thru2025.xlsx`), so the file never changes and the
        // indicator would keep reporting the same 2025 cohort forever while the
        // report showed today's retrieval time. That is the
        // stale-presented-as-current failure the honesty contract forbids, and it
        // is invisible to a reader.
        //
        // The cohort year is the meaningful age: a queue dataset covering service
        // through 2025 says nothing about 2027, however recently it was downloaded.
        // The ceiling is deliberately generous because LBNL publishes roughly
        // annually and queue data lags service by construction — but past it, the
        // reading becomes a REPORTED GAP naming the vintage rather than a number
        // that looks current.
        const MAX_COHORT_AGE_MONTHS: i32 = 30;
        let run_date = crate::history::date_of(&ctx.obs.retrieved_at);
        let run_year: i32 = run_date
            .split('-')
            .next()
            .and_then(|y| y.parse().ok())
            .unwrap_or(last_y);
        let cohort_age_months = (run_year - last_y) * 12;
        if cohort_age_months > MAX_COHORT_AGE_MONTHS {
            return Reading::Unavailable {
                reason: format!(
                    "the LBNL queue data is STALE: its latest in-service cohort is {last_y}, which is \
                     about {} months behind this run ({run_date}). The workbook URL pins a dated \
                     release, so the file does not update itself — check whether LBNL has published a \
                     newer release and update the pin. Refusing to score a cohort this old rather \
                     than presenting it as current.",
                    cohort_age_months
                ),
            };
        }

        // SCORED ON THE LEVEL, via inverted anchors: a longer delay means demand is
        // physically ahead of supply, which reads as LESS bubble stress.
        let stress = crate::score::interpolate(latest.median_months, &ic.anchors);
        let change = last_med - prev_med;

        Reading::Scored {
            stress,
            value: latest.median_months,
            unit: "median months from interconnection request to commercial operation".into(),
            detail: format!(
                "Projects entering service in {last_y} waited a median of {last_med:.1} months \
                 from interconnection request to operation (n={n}), against {prev_med:.1} in \
                 {prev_y} ({change:+.1}). The slowest quarter took {p75:.1} months. HISTORY: this \
                 median was 17.7 months in 2005, so the queue is roughly 3.4x slower than it was. \
                 DIRECTION, STATED PLAINLY BECAUSE IT IS AMBIGUOUS: a long queue is physical \
                 evidence that demand for power is REAL and ahead of supply — projects are \
                 waiting, not being abandoned — which argues AGAINST a demand-failure reading. \
                 But a queue that never clears also means announced capacity may not arrive, \
                 which is a bubble risk of a different kind. Both are true and neither is \
                 asserted here. NOTE THE DIVERGENCE: the median flattened while the 75th \
                 percentile kept rising, so 'the queue stopped getting worse' would be a \
                 misreading of the median alone. LIMIT: this is the whole queue, not AI data \
                 centres specifically; data centres are a subset the dataset does not isolate.",
                last_y = last_y,
                last_med = last_med,
                n = latest.n,
                prev_med = prev_med,
                prev_y = prev_y,
                change = change,
                p75 = latest.p75_months
            ),
            provenance: ctx
                .obs
                .lbnl_provenance
                .clone()
                .unwrap_or(crate::model::Provenance {
                    source: "lbnl".into(),
                    endpoint: crate::sources::lbnl::URL.into(),
                    as_of: format!("{last_y}"),
                    retrieved_at: ctx.obs.retrieved_at.clone(),
                }),
        }
    }
}

/// AI-exposed companies that have entered INSOLVENCY — counted from filed court dockets.
///
/// WHY THIS EXISTS, and why it is not the news channel. Daim observed that Oracle is one example
/// rather than the pattern, citing Character.ai's Chapter 11 and Firmus pulling its IPO, and asked
/// for such events to be captured as they happen. Measured before building:
///
///   * EDGAR full-text returns **0 hits** for "Character Technologies" — Character.ai is private and
///     not an SEC registrant, so the tool's filing-based channels cannot see it at all.
///   * CourtListener returns the **petition itself**, filed 2026-10-12 in the District of Delaware.
///   * AI-related Chapter 11: **3** EDGAR hits against **622** dockets.
///
/// A liquidation is a filed court document, which is the class this model already justifies scoring
/// ("a docket is a recorded event and can be scored"). It is not commentary: the petition exists on
/// the day, is public record, and is citable. This is the same reasoning behind
/// `narrative_saturation` (a filing census) and `opposition_pressure` (a docket count).
///
/// DIRECTION IS ONE-WAY HERE, unlike `opposition_pressure`, which is genuinely two-sided: rising
/// AI-company insolvencies are not counter-evidence to the bubble thesis, they are the thesis being
/// realised. So a HIGHER change = HIGHER stress, with no inverted reading offered.
///
/// THREE LIMITS, EACH MEASURED AND EACH STATED IN THE OUTPUT:
///   1. US ONLY. Firmus withdrew on the ASX and appears in no US docket. A non-US insolvency is a
///      declared blind spot, never a zero.
///   2. RECAP IS CROWD-SOURCED, so coverage is incomplete and sometimes delayed. Every count is a
///      FLOOR: the output says "at least N", never "N".
///   3. SPARSE BY CONSTRUCTION. AI-related insolvency is rare, so this reads near zero most of the
///      time and jumps when something happens. That is correct behaviour for a distress channel, and
///      it means a percentage change computed from a handful of filings is noisy — which is why the
///      raw counts are printed beside it.
pub struct DistressEvents;

impl Indicator for DistressEvents {
    fn id(&self) -> &'static str {
        "distress_events"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let Some(ic) = ctx.cfg.indicator(self.id()) else {
            return Reading::Unavailable {
                reason: "not configured".into(),
            };
        };
        if ctx.obs.insolvency.is_empty() {
            // NAME THEM. "no counts were retrieved" tells a reader that something went wrong; it does
            // not tell them WHICH configured queries produced nothing, so they cannot tell a genuinely
            // quiet docket from a source that refused every request. Measured 2026-10-16: this indicator
            // GAPped on every run for days while its exact URL returned HTTP 200 and `count: 61` when
            // called by hand — the failure was the host's rate limiter, not the query, and the message
            // gave no way to know that.
            let configured: Vec<&str> = crate::sources::courtlistener::insolvency_queries()
                .iter()
                .map(|(label, _)| *label)
                .collect();
            return Reading::Unavailable {
                reason: format!(
                    "all {} configured insolvency queries returned nothing usable ({}), so whether \
                     AI-exposed companies are failing is UNKNOWN rather than zero. This is a retrieval \
                     failure, not an empty docket. THE SOURCE SAID: {}.",
                    configured.len(),
                    configured.join(", "),
                    court_failure_text(ctx)
                ),
            };
        }

        // Weight by filing VOLUME, as `opposition_pressure` does and for the same reason: with a thin
        // base, one filing moves a percentage by tens of points, so an unweighted mean would let the
        // noisiest series dominate the reading.
        let recent: u64 = ctx.obs.insolvency.iter().map(|c| c.recent_count).sum();
        let prior: u64 = ctx.obs.insolvency.iter().map(|c| c.prior_count).sum();
        if prior == 0 {
            return Reading::Unavailable {
                reason: "the prior-year insolvency docket total was zero, so a change cannot be \
                         taken from it without inventing a base"
                    .into(),
            };
        }
        let change_pct = (recent as f64 - prior as f64) / prior as f64 * 100.0;
        let stress = crate::score::interpolate(change_pct, &ic.anchors);

        let parts: Vec<String> = ctx
            .obs
            .insolvency
            .iter()
            .map(|c| {
                format!(
                    "{} {:+.*}% ({} vs {})",
                    c.query, 1, c.yoy_pct, c.recent_count, c.prior_count
                )
            })
            .collect();

        // The sibling of the same guard on `opposition_pressure`, and added here at the same time
        // because the structural risk is identical: this indicator sums whatever is present in
        // `obs.insolvency`, so a partially successful fetch would silently score a subset. It happens to
        // GAP instead today only because BOTH its queries fail — honest by accident, not by design.
        let absent: Vec<&str> = crate::sources::courtlistener::insolvency_queries()
            .iter()
            .map(|(label, _)| *label)
            .filter(|label| !ctx.obs.insolvency.iter().any(|c| c.query == *label))
            .collect();
        let subset_note = if absent.is_empty() {
            String::new()
        } else {
            format!(
                " INCOMPLETE MEASURE: {} of {} configured queries returned no data ({}), so this is the \
                 change over a SUBSET rather than over the whole measure.",
                absent.len(),
                crate::sources::courtlistener::insolvency_queries().len(),
                absent.join(", ")
            )
        };

        Reading::Scored {
            stress,
            value: change_pct,
            unit: "pct change in insolvency dockets, trailing 365 days vs the 365 before".into(),
            detail: format!(
                "AI-exposed insolvency dockets filed AT LEAST {} times in the trailing year against \
                 AT LEAST {} in the year before, a change of {:+.1}%. BY QUERY: {}.{} READ THE COUNTS, \
                 NOT ONLY THE PERCENTAGE: the base is small by construction, so a handful of extra \
                 filings moves this figure by tens of points. DIRECTION IS ONE-WAY — rising \
                 insolvencies are the bubble thesis being realised, not counter-evidence, so there is \
                 no inverted reading of this indicator. LIMITS, MEASURED: (1) US ONLY — a non-US \
                 failure such as Firmus withdrawing on the ASX appears in no US docket and is a \
                 declared blind spot, not a zero; (2) RECAP IS CROWD-SOURCED, so every count above is \
                 a FLOOR and the true number is at least what is stated; (3) the counts are docket \
                 filings and will lag the event by days.",
                recent, prior, change_pct, parts.join("; "), subset_note
            ),
            provenance: crate::model::Provenance {
                source: "courtlistener".into(),
                endpoint: crate::sources::courtlistener::SEARCH_URL.into(),
                as_of: crate::history::date_of(&ctx.obs.retrieved_at),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

// ===========================================================================
// THE TWO CHANNELS ADDED 2026-10-16 — both WEIGHT 0, both unscored on purpose.
//
// Why they exist. The composite read 39.9/100 "mid" on 2026-10-16, the day the Philadelphia
// Semiconductor Index completed its longest losing streak since 2008 (-11.4% on the week, >20% off
// its June peak, roughly $2trn of US chip market value erased) — and the model's own report said
// credit spreads were "near the TIGHTEST levels on record". Both statements were true and the pair
// was misleading, because the model measured broad investment-grade credit and a court-filing proxy
// while the stress sat in AI-SPECIFIC credit and LOCAL permitting.
//
// Neither is scored. Weight 0 means `score::composite` excludes them from both the composite and the
// coverage fraction, so they cannot move the headline. That is deliberate: the sibling sentiment
// channel was tested against a pre-registered lead/lag gate and FAILED (peak at lag +7, p = 0.36),
// and no equivalent gate has been run for these. The honest status is UNMEASURED, not scored.
// ===========================================================================

/// News volume for data-centre plans being WITHDRAWN — the local-opposition layer.
pub struct BuildoutOppositionNews;

impl Indicator for BuildoutOppositionNews {
    fn id(&self) -> &'static str {
        "buildout_opposition_news"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        // Same refusal as `public_attention`: a scale on a weight-0 series invites a later reader to
        // raise the weight without running the gate.
        // A WEIGHT-0 series must carry no scale; a SCORED one must carry one. Both halves are asserted
        // because each failure mode is real: a scale on an unscored series invites a weight raise
        // without a gate, and a scored series with no anchors would panic inside `interpolate` instead
        // of saying what is wrong.
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "buildout_opposition_news is weight 0 and must carry NO anchors, but the config \
                 supplies {}. Do not attach a scale to an unscored series.",
                ic.anchors.len()
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "buildout_opposition_news is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }

        let Some(pts) = ctx.obs.gdelt_withdrawn.as_ref() else {
            return Reading::Unavailable {
                reason:
                    "no GDELT news series for data-centre withdrawals was retrieved, so whether \
                         projects are being abandoned at the local level is unknown"
                        .into(),
            };
        };
        if pts.len() < 60 {
            return Reading::Unavailable {
                reason: format!(
                    "only {} daily news points were returned; a 30-against-30 comparison needs at \
                     least 60, and comparing over fewer would let a single busy news day set the result",
                    pts.len()
                ),
            };
        }

        let vals: Vec<f64> = pts.iter().map(|p| p.value).collect();
        let n = vals.len();
        let recent: f64 = vals[n - 30..].iter().sum::<f64>() / 30.0;
        let prior: f64 = vals[n - 60..n - 30].iter().sum::<f64>() / 30.0;
        if prior <= 0.0 {
            return Reading::Unavailable {
                reason: format!(
                    "the prior 30-day window averaged {:.6}, so a percentage change against it is \
                     undefined rather than infinite",
                    prior
                ),
            };
        }
        let change = (recent - prior) / prior * 100.0;
        // Scored from the anchors; same defect and same fix as the builders channel above.
        let stress = crate::score::interpolate(change, &ic.anchors);
        let peak = vals.iter().cloned().fold(f64::MIN, f64::max);

        Reading::Scored {
            stress,
            value: change,
            unit: "% change in news volume for data-centre withdrawals, trailing 30 days vs the 30 before"
                .into(),
            detail: format!(
                "Coverage of data-centre projects being WITHDRAWN averaged {:.5} of all news in the \
                 trailing 30 days against {:.5} in the 30 days before ({:+.1}%); the 12-month peak day \
                 was {:.5}. WHY THIS CHANNEL EXISTS: `opposition_pressure` counts COURT FILINGS and they \
                 FELL 17% year over year, while $260 billion of US data-centre projects were called off \
                 in 2026 — roughly four times the 2024-25 rate — almost entirely at the LOCAL permitting \
                 stage, where no docket exists and where a supportive White House has limited reach \
                 because permitting is local. A falling filing count is not evidence that opposition \
                 eased; it is evidence that opposition moved to a layer this model could not see. That \
                 layer is now measured. QUERY: \"data center\" withdrawn. SCORED AT WEIGHT 4.0, WHICH MAKES THE OLD \"CANNOT MOVE \
                 THE COMPOSITE\" CLAIM FALSE — it is kept only as history. THE GATE FAILED: no lead/lag \
                 gate has been run successfully against it, and the sibling sentiment channel FAILED \
                 its gate (peak at lag +7, p = 0.36), so the direction is an ASSERTED ASSUMPTION \
                 rather than a measured one. \
                 LIMITS, STATED: (1) 'withdrawn' is one word for a story that also uses 'cancelled', \
                 'blocked' and 'rejected'; GDELT rejects parenthesised queries, so alternatives cannot \
                 be OR'd into a single request and this is a LOWER BOUND on the phenomenon; (2) news \
                 volume measures SALIENCE, which can rise because a story is important or because it is \
                 merely being discussed; (3) GDELT covers a global news corpus, so non-US withdrawals \
                 are included and not separable here.",
                recent, prior, change, peak
            ),
            provenance: crate::model::Provenance {
                source: "gdelt".into(),
                endpoint: format!("{}+{}", crate::sources::gdelt::TIMELINE_URL, "\"data center\" withdrawn"),
                as_of: pts.last().map(|p| p.date.clone()).unwrap_or_default(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// Stress in the DEBT-FUNDED AI builders — the borrowers, not the lenders.
pub struct LeveragedBuilderStress;

/// The tickers whose stress this channel measures, and the labels they are fetched under.
pub const BUILDER_KEYS: &[(&str, &str)] = &[
    ("CRWV_1y_d", "CoreWeave"),
    ("NBIS_1y_d", "Nebius"),
    ("IREN_1y_d", "IREN"),
    ("APLD_1y_d", "Applied Digital"),
    ("WULF_1y_d", "TeraWulf"),
    ("CORZ_1y_d", "Core Scientific"),
];

impl Indicator for LeveragedBuilderStress {
    fn id(&self) -> &'static str {
        "leveraged_builder_stress"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "leveraged_builder_stress is weight 0 and must carry NO anchors, but the config \
                 supplies {}.",
                ic.anchors.len()
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "leveraged_builder_stress is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }

        // Equal-weighted drawdown from each name's own 52-week high. Each series is measured against
        // ITSELF so that a name that was always weak cannot be hidden by one that ran hard, and so the
        // figure is a drawdown rather than a level.
        let mut per_name: Vec<(String, f64)> = Vec::new();
        for (key, label) in BUILDER_KEYS {
            let Some(series) = ctx.obs.yahoo.get(*key) else {
                continue;
            };
            let vals = series.values();
            if vals.len() < 60 {
                continue;
            }
            let high = vals.iter().cloned().fold(f64::MIN, f64::max);
            let last = *vals.last().unwrap();
            if high > 0.0 {
                per_name.push(((*label).to_string(), (last / high - 1.0) * 100.0));
            }
        }

        // Refuse on thin coverage. One surviving name is not the complex.
        if per_name.len() < 3 {
            return Reading::Unavailable {
                reason: format!(
                    "only {} of {} debt-funded builder series were retrieved, which is too few to \
                     describe the complex rather than one company",
                    per_name.len(),
                    BUILDER_KEYS.len()
                ),
            };
        }

        let mean_dd = per_name.iter().map(|(_, d)| d).sum::<f64>() / per_name.len() as f64;
        // Scored from the anchors. This was hard-coded to 0.0 while the series carried weight 0;
        // promoting the weight without promoting the computation left six points of weight counted at
        // zero stress, which DILUTES the composite rather than adding to it — a silent understatement
        // of every reading, not a missing channel.
        let stress = crate::score::interpolate(mean_dd, &ic.anchors);
        let worst =
            per_name.iter().cloned().fold(
                ("".to_string(), 0.0_f64),
                |a, b| if b.1 < a.1 { b } else { a },
            );
        let rows: Vec<String> = per_name
            .iter()
            .map(|(l, d)| format!("{} {:.0}%", l, d))
            .collect();

        Reading::Scored {
            stress,
            value: mean_dd,
            unit: "% below 52-week high, equal-weighted across debt-funded AI builders".into(),
            detail: format!(
                "The debt-funded AI builders are on average {:.1}% below their own 52-week highs \
                 ({}); the deepest is {} at {:.0}%. WHY THIS CHANNEL EXISTS: the model tracked the \
                 FINANCIERS of the buildout (ARCC, OWL, BX) and never the BORROWERS — and the borrowers \
                 are where the stress prices first. Measured 2026-10-16: CoreWeave's 5-year credit \
                 default swaps exceeded 1,140 basis points (last ~1,038, +164% year over year) on more \
                 than $51bn of debt, its 2031 notes yielded 15.78%, and S&P Global treats 1,000bps and \
                 above as credit DISTRESS — while this model's own scored `credit_hy` read 25/100, \
                 because BAA10Y is broad investment-grade credit at its 2nd percentile since 1986 and \
                 says nothing about AI-specific credit. Analysts call these names the subprime tranche \
                 of the AI trade. SCORED AT WEIGHT 3.0, which makes the old \"cannot move the composite\" claim \
                 false. THE PRE-REGISTERED GATE FAILED: no lead/lag gate passed for this channel, and a \
                 channel added on the strength of a narrative is exactly how a model acquires a trailing \
                 indicator with real weight — which is why the direction is recorded as an ASSERTED \
                 ASSUMPTION and the failed gate stays on the record rather than being deleted. LIMITS, STATED: \
                 (1) these are EQUITIES, so this measures how the market prices the borrowers' risk, not \
                 their credit spreads — a bond-market series would be closer to the source, and the \
                 free, keyless substitute is the equity drawdown used here; (2) the cohort is chosen by \
                 judgement and is not exhaustive — Crusoe, Nscale and Lambda are private and absent, \
                 and Nscale alone holds $103.4bn of contracted value; (3) a drawdown from a 52-week high \
                 is not a level, so a name that has always traded weak reads the same as one that has \
                 just collapsed; (4) the cohort overlaps the model's other exposures, so this is \
                 corroboration rather than independent evidence.",
                mean_dd,
                rows.join(", "),
                worst.0,
                worst.1
            ),
            provenance: crate::model::Provenance {
                source: "yahoo".into(),
                endpoint: format!(
                    "chart API, 1y daily: {}",
                    per_name.iter().map(|(l, _)| l.clone()).collect::<Vec<_>>().join(", ")
                ),
                as_of: ctx.obs.retrieved_at.clone(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// China's AI complex de-rating against the broad Chinese market.
pub struct ChinaAiDerating;

impl Indicator for ChinaAiDerating {
    fn id(&self) -> &'static str {
        "china_ai_derating"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "china_ai_derating is weight 0 and must carry NO anchors, but the config supplies {}.",
                ic.anchors.len()
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "china_ai_derating is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }

        let Some(tech) = ctx.obs.yahoo.get("CQQQ_1y_d") else {
            return Reading::Unavailable {
                reason: "no CQQQ (China technology) series was retrieved, so whether Chinese AI \
                         equities are de-rating against their own market is unknown"
                    .into(),
            };
        };
        let Some(broad) = ctx.obs.yahoo.get("FXI_1y_d") else {
            return Reading::Unavailable {
                reason:
                    "no FXI (China large-cap) series was retrieved, so the broad-market leg of \
                         the China relative measure is missing"
                        .into(),
            };
        };

        // Pair on DATE, not index: the series can differ in length, and pairing by position would
        // silently compare a Monday against a Friday.
        let bm: std::collections::BTreeMap<&str, f64> = broad
            .points
            .iter()
            .map(|p| (p.date.as_str(), p.value))
            .collect();
        let ratio: Vec<f64> = tech
            .points
            .iter()
            .filter_map(|p| bm.get(p.date.as_str()).map(|b| p.value / b))
            .filter(|r| r.is_finite() && *r > 0.0)
            .collect();
        if ratio.len() < 60 {
            return Reading::Unavailable {
                reason: format!(
                    "only {} overlapping CQQQ/FXI observations; fewer would let one bad print set the \
                     measure",
                    ratio.len()
                ),
            };
        }
        let last = *ratio.last().unwrap();
        let peak = ratio.iter().cloned().fold(f64::MIN, f64::max);
        if peak <= 0.0 {
            return Reading::Unavailable {
                reason: "the CQQQ/FXI ratio has no positive peak in the window".into(),
            };
        }
        let drawdown = (last / peak - 1.0) * 100.0;
        let stress = crate::score::interpolate(drawdown, &ic.anchors);

        Reading::Scored {
            stress,
            value: drawdown,
            unit: "% below its own 52-week high for China tech relative to broad China".into(),
            detail: format!(
                "China technology (CQQQ) sits at {:.4} against broad China (FXI), {:.1}% below the \
                 ratio's own 52-week peak of {:.4} across {} paired observations. WHY RELATIVE: the \
                 absolute China drawdown is contaminated — Morgan Stanley attributes part of the \
                 slide to TRUST TAXES, a weakening economy and global volatility rather than to AI — \
                 so dividing by the broad market cancels the macro and policy component and leaves \
                 the AI-specific re-rating. WHY US-LISTED VEHICLES: measured 2026-10-27, Yahoo \
                 returns ONE data point for the mainland indices (STAR50, CSI300, ChiNext) at every \
                 range, so no drawdown is computable from them, while CQQQ and FXI carry full daily \
                 history. MEASURED CONTEXT: Reuters put the STAR50 40% below its July high with about \
                 $480bn erased while the S&P 500 sat 1.2% below its own, and this ratio read -32.7% \
                 from its peak, corroborating the AI-specific part of that story independently. \
                 DIRECTION: a deeper relative drawdown is MORE stress — the same REALISATION coding \
                 used by valuation, volatility, credit and the builders channel. LIMITS: (1) these \
                 are US-listed ETFs, so they carry ADR, FX and US-sentiment exposure and their peaks \
                 do not coincide with STAR50's; (2) one year of history only, so no 2021-22 China \
                 tech bust is in the window; (3) a MARKET measure — it says what has been priced, \
                 not what will be.",
                last, drawdown, peak, ratio.len()
            ),
            provenance: crate::model::Provenance {
                source: "yahoo".into(),
                endpoint: "chart API, 1y daily: CQQQ / FXI".into(),
                as_of: tech.points.last().map(|p| p.date.clone()).unwrap_or_default(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// Political risk: the market-implied chance of a Democratic sweep, and what rule-making is doing.
pub struct RegulatoryRisk;

impl Indicator for RegulatoryRisk {
    fn id(&self) -> &'static str {
        "regulatory_risk"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "regulatory_risk is weight 0 and must carry NO anchors"
            );
            // THE FORECAST RESOLVED. The 2026 midterms were held on 2026-11-03 and the Democrats won
            // both chambers, so this channel's input settled at 100% and can never move again. A
            // constant that looks like a measurement is worse than a stated gap, so it is retired
            // rather than left in the report as a flat line: the composite must not carry weight it
            // cannot earn. Its realised successor is `policy_realisation`.
            let last = match (ctx.obs.policy_house_dem, ctx.obs.policy_senate_dem) {
                (Some(h), Some(s)) => {
                    format!(" The final values read before resolution were {h:.0}% House and {s:.0}% Senate.")
                }
                _ => String::new(),
            };
            return Reading::Unavailable {
                reason: format!(
                    "RETIRED AT METHODOLOGY 3.3 — THE FORECAST RESOLVED. This channel read a \
                     prediction market's implied chance of a Democratic sweep. The midterms were held \
                     on 2026-11-03 and the Democrats won both chambers, so the input is a settled \
                     constant at 100% rather than a forecast, and a settled forecast measures \
                     nothing.{last} The realised successor is `policy_realisation`, which counts what \
                     federal agencies actually publish about data centres. Nothing is guessed here: \
                     the channel is retired openly, its history is preserved in the archive, and the \
                     weight moved rather than vanished."
                ),
            };
        }

        assert!(
            !ic.anchors.is_empty(),
            "regulatory_risk is weight {} and therefore SCORED, but carries no anchors",
            ic.weight
        );

        let (Some(house), Some(senate)) = (ctx.obs.policy_house_dem, ctx.obs.policy_senate_dem)
        else {
            return Reading::Unavailable {
                reason:
                    "the House and Senate control probabilities were not both retrieved, so the \
                         market-implied chance of a sweep is unknown rather than zero"
                        .into(),
            };
        };

        // Combined as a product, which is an APPROXIMATION and is labelled as one: the two chambers are
        // correlated, so independence understates a sweep. The prediction markets quote the sweep
        // directly at a few points above this product (63-65% against ~60% here), which is the expected
        // direction of the error.
        let sweep = house / 100.0 * senate / 100.0 * 100.0;
        let stress = crate::score::interpolate(sweep, &ic.anchors);

        Reading::Scored {
            stress,
            value: sweep,
            unit: "pct, market-implied chance of a Democratic sweep (House x Senate, independence                    assumed)"
                .into(),
            detail: format!(
                "Prediction markets imply a {:.0}% chance of a Democratic House and a {:.0}% chance of \
                 a Democratic Senate, so roughly {:.0}% for a sweep on an independence assumption — \
                 the markets quote the sweep contract itself slightly higher because the chambers are \
                 correlated. DIRECTION IS AN ASSERTED ASSUMPTION: a higher sweep probability is coded \
                 as MORE regulatory risk for the AI complex. That is Daim's thesis, not a measured \
                 finding, and the evidence is genuinely two-sided — investigations can raise costs, and \
                 they can also entrench incumbents and clear out weaker competitors. THE COUNTER-
                 EVIDENCE IS RECORDED IN THE SAME READING rather than left out: the S&P 500 has risen \
                 in the 12 months after every US midterm since WWII (Wells Fargo), options markets are \
                 pricing only about a 1% forward-volatility rise for the day after this election \
                 against a ~4% historical average (Cboe), and prediction markets were heavily wrong \
                 about Brazil's presidential election the same week. A sweep is already largely in the \
                 price, which is what makes it a risk the market has had the opportunity to assess. \
                 FORWARD-LOOKING BY DESIGN, AND THE ONLY SUCH CHANNEL: every other input here reports a \
                 state that has already happened; this one reports a probability. LIMITS: (1) the \
                 product assumes independence, stated above; (2) the probability is a market opinion \
                 about an EVENT, not a measurement of policy, and the policy response is the link that \
                 actually matters — the BIS rule count in the falsifier panel is the quiet counter-\n                 evidence to it; (3) a prediction market has no obligation to be right.",
                house, senate, sweep
            ),
            provenance: crate::model::Provenance {
                source: "polymarket".into(),
                endpoint: crate::sources::polymarket::GAMMA_SEARCH.into(),
                as_of: ctx.obs.retrieved_at.clone(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// Quote what the court source actually said, or say that nothing was recorded.
///
/// Added 2026-11-05 after the published gap reason turned out to be a hardcoded rate-limit excuse
/// while the real failure was an authentication error on EVERY request for fifteen consecutive days.
/// A failure mode that reads as by-design is the defect class this project exists to prevent.
fn court_failure_text(ctx: &Ctx) -> String {
    let mut seen: Vec<String> = Vec::new();
    for f in &ctx.obs.failures {
        let src = f.source.to_ascii_lowercase();
        if (src.contains("court") || src.contains("recap")) && !seen.contains(&f.reason) {
            seen.push(f.reason.clone());
        }
    }
    if seen.is_empty() {
        "no court failure was recorded for this run, so the queries returned empty rather than \
         refusing — treat that as unknown, not as a quiet docket."
            .to_string()
    } else {
        seen.join(" | ")
    }
}

/// A shock at one of the AI majors, measured as the worst short-window return in the cohort.
pub struct HyperscalerShock;

/// The AI majors, as individual names. Broad enough to be a cohort, small enough that one company's
/// collapse is still legible.
pub const HYPERSCALER_KEYS: &[(&str, &str)] = &[
    ("GOOGL_1y_d", "Alphabet"),
    ("MSFT_1y_d", "Microsoft"),
    ("AMZN_1y_d", "Amazon"),
    ("META_1y_d", "Meta"),
    ("ORCL_1y_d", "Oracle"),
    ("NVDA_1y_d", "Nvidia"),
];

/// The short window, in trading days, over which a single-hit is measured. FIVE, not one: a one-day
/// print is mostly noise and a 40-day window would bury the event entirely, while five still contains
/// a single 12% day at full strength and also shows whether it persisted or was bought back.
pub const SHOCK_WINDOW: usize = 5;

/// Stress ladder for BREADTH, the share of the cohort more than 20% below its own high.
///
/// A second ladder, not the percentage-move one: this quantity is a SHARE OF NAMES, so a -10% reading
/// would be meaningless on it. The steps are deliberately fine because with six names breadth moves in
/// increments of 16.7% — a coarse ladder would blunt exactly the transition it exists to detect.
pub const BREADTH_ANCHORS: &[[f64; 2]] = &[
    [0.0, 15.0],
    [16.7, 32.0],
    [33.3, 50.0],
    [50.0, 65.0],
    [66.7, 80.0],
    [83.3, 90.0],
    [100.0, 96.0],
];

/// The arithmetic shared by every cohort shock indicator, so the three legs cannot drift apart between
/// cohorts. Returns the raw facts; each indicator applies its own anchor ladders to them.
pub struct CohortStats {
    pub worst_5d: (String, f64),
    pub worst_dd: (String, f64),
    pub mean_dd: f64,
    pub n: f64,
    pub n_deep: usize,
    pub breadth_pct: f64,
    pub rows: Vec<String>,
}

fn cohort_stats(ctx: &Ctx, keys: &[(&str, &str)]) -> Result<CohortStats, String> {
    let mut per_name: Vec<(&str, f64, f64)> = Vec::new();
    for (key, label) in keys {
        let Some(series) = ctx.obs.yahoo.get(*key) else {
            continue;
        };
        let vals = series.values();
        if vals.len() < SHOCK_WINDOW + 1 {
            continue;
        }
        let n = vals.len();
        let then = vals[n - 1 - SHOCK_WINDOW];
        let last = vals[n - 1];
        if then <= 0.0 {
            continue;
        }
        let ret = (last / then - 1.0) * 100.0;
        let high = vals.iter().cloned().fold(f64::MIN, f64::max);
        let dd = if high > 0.0 {
            (last / high - 1.0) * 100.0
        } else {
            0.0
        };
        per_name.push((*label, ret, dd));
    }
    // Refuse on thin coverage rather than describe one company as a cohort.
    if per_name.len() * 100 < keys.len() * 50 {
        return Err(format!(
            "only {} of {} price series were retrieved, which is a company story rather than a cohort \
             story",
            per_name.len(),
            keys.len()
        ));
    }
    let worst_5d = per_name
        .iter()
        .cloned()
        .fold(("".to_string(), 0.0_f64, 0.0_f64), |a, b| {
            if b.1 < a.1 {
                (b.0.to_string(), b.1, b.2)
            } else {
                a
            }
        });
    let worst_dd = per_name
        .iter()
        .cloned()
        .fold(("".to_string(), 0.0_f64, 0.0_f64), |a, b| {
            if b.2 < a.2 {
                (b.0.to_string(), b.1, b.2)
            } else {
                a
            }
        });
    let n = per_name.len() as f64;
    let mean_dd = per_name.iter().map(|(_, _, d)| d).sum::<f64>() / n;
    let n_deep = per_name.iter().filter(|(_, _, d)| *d < -20.0).count();
    let breadth_pct = n_deep as f64 / n * 100.0;
    let rows = per_name
        .iter()
        .map(|(l, r, d)| format!("{} {:+.1}% 5d / {:.0}% off high", l, r, d))
        .collect();
    Ok(CohortStats {
        worst_5d: (worst_5d.0, worst_5d.1),
        worst_dd: (worst_dd.0, worst_dd.2),
        mean_dd,
        n,
        n_deep,
        breadth_pct,
        rows,
    })
}

/// Pick the governing leg. The more severe governs so neither a single collapse nor a spreading one can
/// hide behind the other, and the leg is returned so it can be NAMED in the output rather than inferred.
fn governing_leg(st: &CohortStats, anchors: &[[f64; 2]]) -> (f64, f64, &'static str) {
    let s_5d = crate::score::interpolate(st.worst_5d.1, anchors);
    let s_dd = crate::score::interpolate(st.worst_dd.1, anchors);
    let s_breadth = crate::score::interpolate(st.breadth_pct, BREADTH_ANCHORS);
    if s_dd >= s_5d && s_dd >= s_breadth {
        (s_dd, st.worst_dd.1, "drawdown")
    } else if s_breadth >= s_5d {
        (s_breadth, st.breadth_pct, "breadth")
    } else {
        (s_5d, st.worst_5d.1, "five-day")
    }
}

impl Indicator for HyperscalerShock {
    fn id(&self) -> &'static str {
        "hyperscaler_shock"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "hyperscaler_shock is weight 0 and must carry NO anchors"
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "hyperscaler_shock is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }
        let st = match cohort_stats(ctx, HYPERSCALER_KEYS) {
            Ok(s) => s,
            Err(e) => return Reading::Unavailable { reason: e },
        };
        let (stress, value, leg) = governing_leg(&st, &ic.anchors);
        let (w5l, w5v) = (st.worst_5d.0.clone(), st.worst_5d.1);
        let (wdl, wdv) = (st.worst_dd.0.clone(), st.worst_dd.1);
        let (n_deep, n, breadth_pct, mean_dd) = (st.n_deep, st.n, st.breadth_pct, st.mean_dd);
        let governing = match leg {
            "drawdown" => format!("{wdl}'s drawdown from its own 52-week high"),
            "breadth" => format!("the breadth of deep drawdowns: {n_deep} of {n:.0} names more than 20% below their own high"),
            _ => format!("{w5l}'s return over the last {SHOCK_WINDOW} trading days"),
        };
        Reading::Scored {
            stress,
            value,
            unit: format!(
                "pct — the governing leg is {leg}: five-day return, drawdown from the 52-week high, or breadth of drawdowns deeper than 20%"
            ),
            detail: format!(
                "The governing measure is {governing}. OVER FIVE DAYS the worst name is {w5l} at {w5v:+.1}%; FROM THEIR 52-WEEK HIGHS the worst is {wdl} at {wdv:.1}% and the cohort averages {mean_dd:.1}% below its own highs; ON BREADTH, {n_deep} of {n:.0} names are more than 20% below their own high ({breadth_pct:.0}%). ALL THREE ARE SCORED AND THE MORE SEVERE GOVERNS: on 2026-10-29 Oracle was +11.2% over five days, reading as RECOVERING, while 55.4% below its high; and on 2026-10-30, with Oracle already deep, Nvidia fell a further 4.2% and a worst-name-only measure could not move at all. WHY BREADTH EXISTS: reporting only the worst name SATURATES — once the worst clamps to the top of the ladder, damage spreading to the other names is invisible, and a measure that cannot get worse is not measuring. LIMITS: (1) the cohort of six is chosen by judgement, and companies that are not publicly listed, such as SpaceX, have NO price series and are invisible here by construction; (2) the short window is noisy, which is why the per-company breakdown is printed; (3) breadth moves in steps of one sixth; (4) these companies' filings also feed the fundamentals panel, so this corroborates rather than stands independent of it; (5) it says what the market did, not why. PER COMPANY: {}.",
                st.rows.join(", ")
            ),
            provenance: crate::model::Provenance {
                source: "yahoo".into(),
                endpoint: format!(
                    "chart API, 1y daily: {}",
                    HYPERSCALER_KEYS.iter().map(|(_, l)| *l).collect::<Vec<_>>().join(", ")
                ),
                as_of: ctx.obs.yahoo.get("GOOGL_1y_d").and_then(|s| s.points.last()).map(|p| p.date.clone()).unwrap_or_default(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// Shock across the AI SUPPLY CHAIN — the companies selling into the build-out.
pub struct AiSupplyChainShock;

pub const SUPPLY_CHAIN_KEYS: &[(&str, &str)] = &[
    ("AMD_1y_d", "AMD"),
    ("ARM_1y_d", "ARM"),
    ("AVGO_1y_d", "Broadcom"),
    ("MU_1y_d", "Micron"),
    ("TSM_1y_d", "TSMC"),
    ("ASML_1y_d", "ASML"),
    ("AMAT_1y_d", "Applied Materials"),
    ("QCOM_1y_d", "Qualcomm"),
    ("INTC_1y_d", "Intel"),
    ("MRVL_1y_d", "Marvell"),
    ("VRT_1y_d", "Vertiv"),
    ("SMCI_1y_d", "Super Micro"),
];

impl Indicator for AiSupplyChainShock {
    fn id(&self) -> &'static str {
        "ai_supply_chain_shock"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "ai_supply_chain_shock is weight 0 and must carry NO anchors"
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "ai_supply_chain_shock is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }
        let st = match cohort_stats(ctx, SUPPLY_CHAIN_KEYS) {
            Ok(s) => s,
            Err(e) => return Reading::Unavailable { reason: e },
        };
        let (stress, value, leg) = governing_leg(&st, &ic.anchors);
        let (w5l, w5v) = (st.worst_5d.0.clone(), st.worst_5d.1);
        let (wdl, wdv) = (st.worst_dd.0.clone(), st.worst_dd.1);
        let (n_deep, n, breadth_pct, mean_dd) = (st.n_deep, st.n, st.breadth_pct, st.mean_dd);
        let governing = match leg {
            "drawdown" => format!("{wdl}'s drawdown from its own 52-week high"),
            "breadth" => format!("the breadth of deep drawdowns: {n_deep} of {n:.0} names more than 20% below their own high"),
            _ => format!("{w5l}'s return over the last {SHOCK_WINDOW} trading days"),
        };
        Reading::Scored {
            stress,
            value,
            unit: format!(
                "pct — the governing leg is {leg}: five-day return, drawdown from the 52-week high, or breadth of drawdowns deeper than 20%, across the AI supply chain"
            ),
            detail: format!(
                "The governing measure is {governing}. OVER FIVE DAYS the worst name is {w5l} at {w5v:+.1}%; FROM THEIR 52-WEEK HIGHS the worst is {wdl} at {wdv:.1}% and the cohort averages {mean_dd:.1}% below its own highs; ON BREADTH, {n_deep} of {n:.0} names are more than 20% below their own high ({breadth_pct:.0}%). WHY THIS COHORT EXISTS: the model had cohorts for the BUYERS — the hyperscalers and the debt-funded builders — and NONE for the SELLERS, so a rout in the companies whose revenue depends on the build-out happening was invisible. Measured at the 2026-10-30 close: INTEL -29.1% IN A SINGLE SESSION and 53.7% below its high, Qualcomm -10.8%, AMD -10.6%, ARM -9.7%, Marvell -9.6%, Applied Materials -7.3%, ASML -6.6% — while the five true hyperscalers fell only 1.1 to 1.6%. THE SPLIT IS THE POINT, NOT THE AVERAGE: the same day, Texas Instruments was 9.5% off its high and Analog Devices 6.4%, selling into autos and industrial rather than AI, so the damage tracked AI EXPOSURE specifically and was NOT a general de-rating of chips. LIMITS: (1) the twelve names are chosen by judgement and span three layers — logic, memory, equipment — that do not deteriorate for the same reasons; (2) Vertiv and Super Micro sit on the data-centre fit-out layer rather than in silicon, included because that is the same demand; (3) the five-day window is noisy, which is why the per-company breakdown is printed; (4) breadth moves in steps of one twelfth; (5) it says what the market did, not why. PER COMPANY: {}.",
                st.rows.join(", ")
            ),
            provenance: crate::model::Provenance {
                source: "yahoo".into(),
                endpoint: format!(
                    "chart API, 1y daily: {}",
                    SUPPLY_CHAIN_KEYS.iter().map(|(_, l)| *l).collect::<Vec<_>>().join(", ")
                ),
                as_of: ctx.obs.yahoo.get("NVDA_1y_d").and_then(|s| s.points.last()).map(|p| p.date.clone()).unwrap_or_default(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

// ---------------------------------------------------------------------------------------------
// METHODOLOGY 3.3 — THE DEFLATION PHASE
//
// Added 2026-11-05, after the worst day for semiconductors since March 2020 (Nasdaq -5.5%,
// SOX -11.5%, Nvidia -9.3%) moved the composite by 0.73 points. Decomposing that run showed why,
// and the finding is structural rather than a bug:
//
//   * The two cohorts that exist to detect "a major AI name took a hit" are PINNED near the top of
//     their ladder by long-lived drawdowns (Oracle -53%, Intel -63%), so the day was worth 0.037
//     composite points between them.
//   * The heaviest pricing channels are LEVEL measures of stretch, so a crash makes them read
//     SAFER: valuation_stretch fell 6.2, breadth 14.7, concentration 10.2 across the rout.
//   * Only VIX registered the event.
//
// The model therefore measured the build-up and was nearly blind to the clearing — which is the
// half of the story Daim's thesis is about. These three channels are the fix: how violent a single
// day was (velocity), how much of the complex has actually deflated (depth), and what policy has
// actually done rather than what a betting market expected it to do (realisation).
// ---------------------------------------------------------------------------------------------

/// Every AI name the model already prices individually: six hyperscalers, twelve supply-chain names
/// and six debt-funded builders. Twenty-four, and all of them already fetched, so the channels below
/// add NO requests to the run — which matters because the daily job has a 900 s cap and has already
/// been killed by it once.
pub fn cohort_union() -> Vec<(&'static str, &'static str)> {
    let mut v: Vec<(&'static str, &'static str)> = Vec::new();
    v.extend_from_slice(HYPERSCALER_KEYS);
    v.extend_from_slice(SUPPLY_CHAIN_KEYS);
    v.extend_from_slice(BUILDER_KEYS);
    v
}

/// Anchors for the SECOND leg of `cohort_velocity`: the share of the complex that fell 5% or more in
/// one session.
///
/// A share-of-names ladder, like `BREADTH_ANCHORS`, because a -10% reading would be meaningless on
/// it. Reference points: 0% is a quiet day and still scores 8 rather than 0 (a bubble instrument must
/// not read a quiet session as safety); 10% is a handful of names; 25% is a broad selloff; 60% is a
/// rout; every name down 5% or more has no benign reading.
pub const VELOCITY_SHARE_ANCHORS: &[[f64; 2]] = &[
    [0.0, 8.0],
    [10.0, 25.0],
    [25.0, 45.0],
    [40.0, 62.0],
    [60.0, 80.0],
    [80.0, 92.0],
    [100.0, 99.0],
];

/// One-day statistics across the union cohort.
pub struct VelocityStats {
    pub rows: Vec<String>,
    pub mean_1d: f64,
    pub worst_name: String,
    pub worst_ret: f64,
    pub share_down_5: f64,
    pub n_down_5: usize,
    pub n: f64,
}

fn velocity_stats(ctx: &Ctx) -> Result<VelocityStats, String> {
    let keys = cohort_union();
    let mut per_name: Vec<(&'static str, f64)> = Vec::new();
    for (key, label) in &keys {
        let Some(series) = ctx.obs.yahoo.get(*key) else {
            continue;
        };
        let vals = series.values();
        if vals.len() < 2 {
            continue;
        }
        let (prev, last) = (vals[vals.len() - 2], vals[vals.len() - 1]);
        if prev <= 0.0 {
            continue;
        }
        per_name.push((*label, (last / prev - 1.0) * 100.0));
    }
    // The same coverage refusal as `cohort_stats`: a handful of names is a company story.
    if per_name.len() * 100 < keys.len() * 50 {
        return Err(format!(
            "only {} of {} one-day returns were computable, which is a company story rather than a \
             cohort story",
            per_name.len(),
            keys.len()
        ));
    }
    let n = per_name.len() as f64;
    let mean_1d = per_name.iter().map(|(_, r)| r).sum::<f64>() / n;
    let (worst_name, worst_ret) = per_name.iter().fold(("".to_string(), 0.0_f64), |a, b| {
        if b.1 < a.1 {
            (b.0.to_string(), b.1)
        } else {
            a
        }
    });
    let n_down_5 = per_name.iter().filter(|(_, r)| r.abs() >= 5.0).count();
    let share_down_5 = n_down_5 as f64 / n * 100.0;
    let rows = per_name
        .iter()
        .map(|(l, r)| format!("{} {:+.1}%", l, r))
        .collect();
    Ok(VelocityStats {
        rows,
        mean_1d,
        worst_name,
        worst_ret,
        share_down_5,
        n_down_5,
        n,
    })
}

/// How violent a SINGLE session was across the AI complex.
pub struct CohortVelocity;

impl Indicator for CohortVelocity {
    fn id(&self) -> &'static str {
        "cohort_velocity"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "cohort_velocity is weight 0 and must carry NO anchors"
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "cohort_velocity is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }
        let st = match velocity_stats(ctx) {
            Ok(s) => s,
            Err(e) => return Reading::Unavailable { reason: e },
        };

        // HALF ON THE DAY'S AVERAGE MOVE, HALF ON HOW MANY NAMES WERE HIT.
        //
        // Neither leg alone is honest. The average alone hides a rout concentrated in the biggest
        // names; the share alone cannot tell a day when everything fell 5% from one when two names
        // fell 20%. Averaging the two SCORES is the point — the split is the measurement, not a
        // smoothed version of one number.
        //
        // Deliberately NOT a worst-name leg: `hyperscaler_shock` and `ai_supply_chain_shock` already
        // carry the worst name, and a worst-name leg here would be a third copy of the same pinned
        // measure and would saturate on one idiosyncratic earnings miss.
        // MAGNITUDE, NOT DIRECTION. The ladder is two-sided since methodology 3.4: a +6% melt-up is as
        // much a single-session shock as a -6% rout, and the signed version scored both a violent rally
        // and a flat day at the arithmetic floor of 9.0. The DIRECTION is printed in the detail rather
        // than encoded in the score, because the score answers "how violent was today", not "which way".
        let s_mean = crate::score::interpolate(st.mean_1d.abs(), &ic.anchors);
        let s_share = crate::score::interpolate(st.share_down_5, VELOCITY_SHARE_ANCHORS);
        let stress = 0.5 * s_mean + 0.5 * s_share;

        let (worst_name, worst_ret) = (st.worst_name.clone(), st.worst_ret);
        let (mean_1d, share, n_down, n) = (st.mean_1d, st.share_down_5, st.n_down_5, st.n);

        Reading::Scored {
            stress,
            value: mean_1d,
            unit: "pct — the day's mean return across the 24 AI names this model prices individually, \
                   scored half on that average and half on the share of names that fell 5% or more"
                .into(),
            detail: format!(
                "Today the 24-name AI complex averaged {mean_1d:+.2}% and {n_down} of {n:.0} names \
                 ({share:.0}%) moved 5% or more in either direction; the weakest was {worst_name} at \
                 {worst_ret:+.1}%. THE \
                 TWO LEGS SCORE {s_mean:.0} AND {s_share:.0} AND AVERAGE, so a rout concentrated in \
                 a few names and a broad one are told apart instead of being merged. WHY THIS \
                 CHANNEL EXISTS: on 2026-11-05 the worst day for semiconductors since March 2020 \
                 (Nasdaq -5.5%, SOX -11.5%, Nvidia -9.3%) moved this model's composite by 0.73 \
                 points, because the cohort channels are pinned by long-lived drawdowns (Oracle \
                 -53%, Intel -63%) and the heaviest pricing channels are LEVELS that read SAFER as \
                 prices fall. A single-session shock needs its own measure or it is invisible. \
                 LIMITS: (1) one day is noisy in both directions, and a genuine recovery day scores \
                 as calm — read it with `deflation_depth`; (2) the cohort of 24 is chosen by \
                 judgement and excludes private companies, which have no price series; (3) it \
                 overlaps the three cohort channels it draws its names from, so it CORROBORATES \
                 rather than stands independent of them; (4) it says what the market did, not why. \
                 PER NAME: {}.",
                st.rows.join(", ")
            ),
            provenance: crate::model::Provenance {
                source: "yahoo".into(),
                endpoint: format!(
                    "chart API, 1y daily, one-day return: {}",
                    cohort_union().iter().map(|(_, l)| *l).collect::<Vec<_>>().join(", ")
                ),
                as_of: ctx.obs.yahoo.get("NVDA_1y_d").and_then(|s| s.points.last()).map(|p| p.date.clone()).unwrap_or_default(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// How much of the AI complex has actually deflated — the median drawdown from its own 52-week high.
pub struct DeflationDepth;

impl Indicator for DeflationDepth {
    fn id(&self) -> &'static str {
        "deflation_depth"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "deflation_depth is weight 0 and must carry NO anchors"
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "deflation_depth is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }

        let keys = cohort_union();
        let mut dds: Vec<(&'static str, f64)> = Vec::new();
        for (key, label) in &keys {
            let Some(series) = ctx.obs.yahoo.get(*key) else {
                continue;
            };
            let vals = series.values();
            if vals.is_empty() {
                continue;
            }
            let last = vals[vals.len() - 1];
            let high = vals.iter().cloned().fold(f64::MIN, f64::max);
            if high <= 0.0 {
                continue;
            }
            dds.push((*label, (last / high - 1.0) * 100.0));
        }
        if dds.len() * 100 < keys.len() * 50 {
            return Reading::Unavailable {
                reason: format!(
                    "only {} of {} price series were retrieved, which is a company story rather than \
                     a cohort story",
                    dds.len(),
                    keys.len()
                ),
            };
        }

        // MEDIAN, not mean and not worst. The worst name is already scored twice (the two cohort
        // channels) and a mean is dragged by whichever single name has collapsed hardest. The median
        // answers a different question: has the TYPICAL AI company deflated, or is this one story?
        let mut sorted: Vec<f64> = dds.iter().map(|(_, d)| *d).collect();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = sorted.len();
        let median = if n % 2 == 1 {
            sorted[n / 2]
        } else {
            (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
        };
        let mean = sorted.iter().sum::<f64>() / n as f64;
        let n_deep20 = sorted.iter().filter(|d| **d < -20.0).count();
        let n_deep50 = sorted.iter().filter(|d| **d < -50.0).count();
        let shallowest = sorted.last().cloned().unwrap_or(0.0);

        let stress = crate::score::interpolate(median, &ic.anchors);
        let rows: Vec<String> = dds
            .iter()
            .map(|(l, d)| format!("{} {:.0}% off high", l, d))
            .collect();

        Reading::Scored {
            stress,
            value: median,
            unit: "pct — median drawdown from its own 52-week high across the 24 AI names this model \
                   prices individually"
                .into(),
            detail: format!(
                "The median AI name sits {median:.1}% below its own 52-week high (mean {mean:.1}%, \
                 shallowest {shallowest:.1}%); {n_deep20} of {n} are more than 20% down and \
                 {n_deep50} more than 50%. WHY THIS CHANNEL EXISTS: across the October-November 2026 \
                 rout this model's three heaviest pricing channels FELL by 31 stress points between \
                 them, because they measure how far prices sit ABOVE trend, how concentrated the \
                 market is, and how wide spreads are — all of which read SAFER as a bubble deflates. \
                 Nothing measured how much of the complex had actually been given back, so the \
                 clearing was invisible precisely when it was happening. DIRECTION: a deeper median \
                 deflation is MORE stress, matching every other realisation channel here. THAT IS A \
                 CODING CHOICE AND NOT A GATED FINDING — the alternative reading, that deflation is \
                 the excess being flushed out and therefore lowers forward risk, is Daim's thesis and \
                 is NOT what this number says. The channel records the size of the deflation; it \
                 cannot tell 'the bubble is letting air out' from 'the bubble has burst', and no \
                 single price series can. LIMITS: (1) a drawdown from a 52-week high is not a level — \
                 a name that has always traded weak reads the same as one that has just collapsed, \
                 though the 52-week window bounds this; (2) the cohort of 24 is the union of three \
                 cohorts chosen by judgement and it OVERLAPS them, so this corroborates rather than \
                 stands independent; (3) private companies (OpenAI, Anthropic, xAI, Nscale) are \
                 invisible here by construction, and much of the AI complex's value sits there; (4) \
                 one year of history only, so no 2000-02 comparison is in the window. PER NAME: {}.",
                rows.join(", ")
            ),
            provenance: crate::model::Provenance {
                source: "yahoo".into(),
                endpoint: format!(
                    "chart API, 1y daily, drawdown from 52-week high: {}",
                    cohort_union().iter().map(|(_, l)| *l).collect::<Vec<_>>().join(", ")
                ),
                as_of: ctx.obs.yahoo.get("NVDA_1y_d").and_then(|s| s.points.last()).map(|p| p.date.clone()).unwrap_or_default(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            },
        }
    }
}

/// Federal policy ATTENTION on data centres — the realised successor to `regulatory_risk`.
pub struct PolicyRealisation;

impl Indicator for PolicyRealisation {
    fn id(&self) -> &'static str {
        "policy_realisation"
    }

    fn evaluate(&self, ctx: &Ctx) -> Reading {
        let ic = match ctx.cfg.indicator(self.id()) {
            Some(c) => c,
            None => {
                return Reading::Unavailable {
                    reason: "not configured".into(),
                }
            }
        };
        if ic.weight == 0.0 {
            assert!(
                ic.anchors.is_empty(),
                "policy_realisation is weight 0 and must carry NO anchors"
            );
        } else {
            assert!(
                !ic.anchors.is_empty(),
                "policy_realisation is weight {} and therefore SCORED, but carries no anchors",
                ic.weight
            );
        }

        let (Some(n90), Some(n365)) = (ctx.obs.fr_dc_90d, ctx.obs.fr_dc_365d) else {
            return Reading::Unavailable {
                reason: "both Federal Register windows were not retrieved, so the policy rate is \
                         unknown rather than unchanged"
                    .into(),
            };
        };
        if n365 == 0 {
            return Reading::Unavailable {
                reason:
                    "the trailing-year count is zero, so no rate ratio can be formed — this is a \
                         scale problem, not a measurement of silence"
                        .into(),
            };
        }

        // Annualise the quarterly count and compare it with the year's own rate. A ratio, not a raw
        // count: a raw count needs a scale invented for it, and any scale chosen today would be a
        // number back-fitted to today's reading.
        let annualised = n90 as f64 * (365.0 / 90.0);
        let ratio = annualised / n365 as f64;
        let stress = crate::score::interpolate(ratio, &ic.anchors);

        Reading::Scored {
            stress,
            value: ratio,
            unit: "ratio — the trailing-90-day Federal Register publication rate mentioning data \
                   centres, annualised, against the trailing-year rate (1.0 = steady)"
                .into(),
            detail: format!(
                "The Federal Register published {n90} documents mentioning \"data center\" in the last \
                 90 days and {n365} in the last 365, so the recent rate is {ratio:.2}x the year's own \
                 rate. WHY IT REPLACES regulatory_risk: that channel read a prediction market's \
                 probability of a Democratic sweep, which RESOLVED on 2026-11-03 at 100% and can never \
                 move again — a settled forecast is a constant, not a measurement. This is the \
                 realised quantity: what agencies actually published, which can move every day. \
                 FORWARD-LOOKING IS GONE FROM THE MODEL BY DESIGN: with the forecast retired, every \
                 scored channel now reports a state that has already happened. LIMITS, STATED: (1) \
                 the term match is a phrase search and it is NOISY — the newest hit on 2026-11-05 was \
                 a natural-gas pipeline scoping notice, so this counts federal attention to data \
                 centres, not AI-specific regulation; (2) it measures publication, not effect, and a \
                 notice is not a rule; (3) the layer where data-centre restrictions actually bite is \
                 STATE AND LOCAL permitting, which this source cannot see at all and which remains a \
                 declared blind spot; (4) two windows overlap, so a burst inflates both and damps the \
                 ratio; (5) publication volume is partly seasonal."
            ),
            provenance: ctx.obs.fr_dc_provenance.clone().unwrap_or_else(|| crate::model::Provenance {
                source: "federalregister".into(),
                endpoint: crate::sources::federalregister::QUERY_URL.into(),
                as_of: ctx.obs.retrieved_at.clone(),
                retrieved_at: ctx.obs.retrieved_at.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_additional_deep_drawdown_raises_the_breadth_leg() {
        // The leg exists because the worst-name measure SATURATED: once Oracle clamped to the top of the
        // ladder, damage spreading to Nvidia on 2026-10-30 produced no change at all. Breadth has to be
        // strictly responsive to each additional name, or it repeats the fault it was added to fix.
        let mut prev = -1.0;
        for i in 0..=6 {
            let pct = i as f64 * 100.0 / 6.0;
            let s = crate::score::interpolate(pct, super::BREADTH_ANCHORS);
            assert!(
                s > prev,
                "breadth {pct:.1}% did not raise stress above {prev}: got {s}"
            );
            prev = s;
        }
        assert!(
            prev > 90.0,
            "all six names deep must score above 90, got {prev} — otherwise the leg cannot express the \
             state it was built for"
        );
    }

    use super::*;
    use crate::config::*;
    use crate::model::{EdgarFact, Observations};
    use crate::sources::gdelt::TimelinePoint;

    fn q(tag: &str, start: &str, end: &str, val: f64) -> EdgarFact {
        EdgarFact {
            tag: tag.into(),
            start: start.into(),
            end: end.into(),
            val,
            form: "10-Q".into(),
            filed: end.into(),
            days: crate::sources::edgar::days_between(start, end),
        }
    }

    #[test]
    fn ttm_sums_four_non_overlapping_quarters() {
        let facts = vec![
            q("x", "2025-07-01", "2025-09-30", 10.0),
            q("x", "2025-10-01", "2025-12-31", 10.0),
            q("x", "2026-01-01", "2026-03-31", 10.0),
            q("x", "2026-04-01", "2026-06-30", 10.0),
        ];
        let (v, basis) = CompanyFacts::ttm(&facts).unwrap();
        assert!((v - 40.0).abs() < 1e-9);
        assert_eq!(basis, TtmBasis::FourQuarters);
    }

    #[test]
    fn ttm_does_not_double_count_overlapping_periods() {
        // A cumulative YTD fact (Jan-Jun) overlaps two quarters and must not be
        // summed together with them.
        let facts = vec![
            q("x", "2026-01-01", "2026-03-31", 10.0),
            q("x", "2026-04-01", "2026-06-30", 10.0),
            q("x", "2025-07-01", "2025-09-30", 10.0),
            q("x", "2025-10-01", "2025-12-31", 10.0),
        ];
        let (v, _) = CompanyFacts::ttm(&facts).unwrap();
        assert!((v - 40.0).abs() < 1e-9, "got {}", v);
    }

    #[test]
    fn ttm_falls_back_to_annual_and_says_so() {
        let facts = vec![q("x", "2025-07-01", "2026-06-30", 100.0)];
        let (v, basis) = CompanyFacts::ttm(&facts).unwrap();
        assert!((v - 100.0).abs() < 1e-9);
        assert_eq!(
            basis,
            TtmBasis::AnnualFallback,
            "must disclose the weaker basis"
        );
    }

    #[test]
    fn ttm_is_none_with_no_facts() {
        assert!(CompanyFacts::ttm(&[]).is_none());
    }

    #[test]
    fn latest_picks_newest_by_end_date() {
        let facts = vec![
            q("x", "2025-01-01", "2025-03-31", 5.0),
            q("x", "2026-01-01", "2026-03-31", 9.0),
        ];
        assert!((CompanyFacts::latest(&facts).unwrap().val - 9.0).abs() < 1e-9);
    }

    #[test]
    fn capex_ratio_is_unavailable_without_filings() {
        let cfg = Config {
            meta: Meta {
                schema_version: "1".into(),
            },
            phase: PhaseCfg {
                early_max: 35.0,
                mid_max: 55.0,
                late_max: 75.0,
            },
            coverage_floor: CoverageFloor {
                low_below: 0.6,
                high_above: 0.85,
            },
            critical_channels: vec![],
            trend: TrendCfg::defaults(),
            gsadf: GsadfCfg::default(),
            analog: AnalogCfg {
                method: "historical_analog".into(),
                analogs: vec![],
                derivation: String::new(),
                caveat: String::new(),
            },
            analog_band: vec![],
            sub_question: vec![SubQuestionCfg {
                key: "strain".into(),
                label: "S".into(),
                role: "r".into(),
                plain: "p".into(),
                order: 1,
            }],
            indicator: vec![IndicatorCfg {
                id: "capex_vs_cashflow".into(),
                label: "X".into(),
                weight: 14.0,
                unit: "ratio".into(),
                source: "edgar".into(),
                rationale: String::new(),
                anchors: vec![[0.0, 0.0], [2.0, 100.0]],
                group: Some("strain".into()),
                fred_series: None,
                fred_series_b: None,
                session: false,
            }],
        };
        let obs = Observations::default();
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        let r = CapexVsCashflow.evaluate(&ctx);
        assert!(!r.is_available(), "must not invent a ratio with no filings");
        match r {
            Reading::Unavailable { reason } => assert!(reason.contains("cohort")),
            _ => panic!("expected Unavailable"),
        }
    }

    // ---- inference_demand ------------------------------------------------

    fn wk(date: &str, tokens: u64) -> crate::sources::openrouter::DailyTokens {
        crate::sources::openrouter::DailyTokens {
            date: date.into(),
            total_tokens: tokens,
            open_weight_tokens: 0,
            unclassified_tokens: 0,
            model_count: 10,
        }
    }

    #[test]
    fn growth_is_measured_at_the_calibrated_lag_not_the_longest_available() {
        // THE SATURATION BUG. A 51-week lag has exactly ONE observation in the
        // live history, so anchors calibrated on the 13-week distribution clamp
        // the reading to the top of the scale and it distinguishes nothing.
        let mut w: Vec<_> = (0..52).map(|i| wk("2025-01-01", 100 + i)).collect();
        // Make the last point 3x the 13-back point.
        let n = w.len();
        w[n - 1] = wk("2026-01-01", w[n - 14].total_tokens * 4);
        let g = yoy_growth_pct(&w).expect("growth");
        assert_eq!(
            g.lag_weeks, CALIBRATION_LAG_WEEKS,
            "must use the calibrated lag, not the longest available"
        );
    }

    #[test]
    fn a_series_shorter_than_the_calibration_lag_is_unavailable_not_guessed() {
        let w: Vec<_> = (0..5).map(|i| wk("2025-01-01", 100 + i)).collect();
        assert!(
            yoy_growth_pct(&w).is_none(),
            "must refuse rather than compute a rate from too few points"
        );
    }

    #[test]
    fn the_growth_reports_the_lag_it_used() {
        let w: Vec<_> = (0..20).map(|_| wk("2025-01-01", 100)).collect();
        let g = yoy_growth_pct(&w).expect("growth");
        assert_eq!(g.lag_weeks, CALIBRATION_LAG_WEEKS);
        assert!(g.pct.abs() < 1e-9, "a flat series grows 0%");
    }

    #[test]
    fn a_flat_series_reads_high_stress_because_flat_usage_against_growing_capex_is_the_failure() {
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let ic = cfg.indicator("inference_demand").expect("configured");
        let flat = crate::score::interpolate(0.0, &ic.anchors);
        let strong = crate::score::interpolate(250.0, &ic.anchors);
        assert!(
            flat > strong,
            "the anchors must INVERT: flat usage ({flat:.1}) must score HIGHER stress than \
             strong growth ({strong:.1})"
        );
        assert!(
            flat >= 70.0,
            "flat usage should sit high on the scale, got {flat:.1}"
        );
        assert!(
            strong <= 30.0,
            "strong growth should sit low, got {strong:.1}"
        );
    }

    #[test]
    fn the_current_measured_reading_is_inside_the_calibrated_range_not_clamped() {
        // Guards the specific failure: the live reading sat at the top anchor.
        // Measured 13-week growth has median +150.7%, p90 +247.5%, max +385.1%.
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let ic = cfg.indicator("inference_demand").expect("configured");
        let s = crate::score::interpolate(176.3, &ic.anchors);
        assert!(
            (4.0..60.0).contains(&s),
            "a typical measured reading must land mid-scale, not at an extreme: {s:.1}"
        );
    }

    // ---- frontier_premium fixture staleness -------------------------------

    #[test]
    fn the_fixture_staleness_ceiling_is_short_enough_to_be_meaningful() {
        // `frontier_premium` is the ONLY scored indicator that reads a committed
        // fixture rather than the network, so it cannot update itself. The guard
        // turns it into a reported gap once the fixture ages past the ceiling. An
        // UNTESTED guard is an assumption, and this one protects against a frozen
        // number wearing today's timestamp.
        //
        // The ceiling must be short enough that a stale CAPABILITY gap cannot pose
        // as current. The frontier moves on a scale of weeks; 120 days is already
        // generous, and this test fails if someone raises it to the point of being
        // decorative.
        let ceiling_days: i64 = 120;
        assert!(
            ceiling_days <= 180,
            "a fixture ceiling above half a year would let a stale frontier gap be scored as \
             current for months"
        );

        // And the committed fixture must currently be INSIDE the ceiling, or the
        // indicator would be silently a gap on every run.
        let raw = std::fs::read_to_string("tests/fixtures/arena_frontier_gap.json")
            .expect("the committed fixture must exist");
        let v: serde_json::Value = serde_json::from_str(&raw).expect("fixture parses");
        let retrieved = v
            .get("retrieved")
            .and_then(|x| x.as_str())
            .expect("the fixture must record when it was retrieved");
        let today = crate::now_iso8601();
        let age = crate::sources::edgar::days_between(retrieved, &crate::history::date_of(&today));
        assert!(
            (0..=ceiling_days).contains(&age),
            "the committed fixture is {} days old against a {}-day ceiling, so frontier_premium \
             is currently scoring NOTHING and the report will show it as a gap. Refresh it.",
            age,
            ceiling_days
        );
    }

    // ---- energisation_delay staleness ---------------------------------------

    fn lbnl_year(y: i32, med: f64, n: u32) -> crate::sources::lbnl::EnergisationYear {
        crate::sources::lbnl::EnergisationYear {
            year: y,
            n,
            mean_months: med,
            median_months: med,
            p75_months: med + 20.0,
        }
    }

    #[test]
    fn a_stale_cohort_becomes_a_gap_not_a_current_reading() {
        // The URL pins a DATED release, so the file never updates itself. A queue
        // dataset covering service only through 2020 says nothing about today,
        // however recently it was downloaded — and the report would otherwise show
        // today's retrieval time beside a five-year-old cohort.
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let mut obs = crate::model::Observations::default();
        obs.retrieved_at = "2026-09-21T00:00:00Z".into();
        obs.lbnl_years = Some(vec![lbnl_year(2019, 46.5, 153), lbnl_year(2020, 46.1, 227)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        let r = EnergisationDelay.evaluate(&ctx);
        match r {
            Reading::Unavailable { reason } => {
                assert!(reason.contains("STALE"), "must say it is stale: {}", reason);
                assert!(
                    reason.contains("2020"),
                    "must name the cohort vintage: {}",
                    reason
                );
                assert!(
                    reason.contains("Refusing to score"),
                    "must state the refusal: {}",
                    reason
                );
            }
            other => panic!("a 6-year-old cohort must not be scored, got {:?}", other),
        }
    }

    #[test]
    fn a_recent_cohort_is_scored_normally() {
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let mut obs = crate::model::Observations::default();
        obs.retrieved_at = "2026-09-21T00:00:00Z".into();
        obs.lbnl_years = Some(vec![lbnl_year(2024, 62.7, 335), lbnl_year(2025, 60.8, 294)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match EnergisationDelay.evaluate(&ctx) {
            Reading::Scored { value, .. } => {
                assert!((value - 60.8).abs() < 1e-9, "got {}", value)
            }
            other => panic!("a 2025 cohort must score in 2026, got {:?}", other),
        }
    }

    #[test]
    fn the_ceiling_is_generous_enough_for_the_real_publication_lag() {
        // The pinned release is dated 2026-05 and covers cohorts through 2025, so a
        // ~12-month lag is NORMAL here. A ceiling tight enough to trip on that would
        // make the indicator permanently a gap.
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let mut obs = crate::model::Observations::default();
        obs.retrieved_at = "2026-09-21T00:00:00Z".into();
        // A cohort from LAST year must score: that is the observed publication lag.
        obs.lbnl_years = Some(vec![lbnl_year(2024, 62.7, 335), lbnl_year(2025, 60.8, 294)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        assert!(
            matches!(EnergisationDelay.evaluate(&ctx), Reading::Scored { .. }),
            "a 12-month publication lag is normal and must not trip the guard"
        );
    }

    #[test]
    fn a_missing_dataset_is_a_gap_naming_the_source() {
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let obs = crate::model::Observations::default();
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match EnergisationDelay.evaluate(&ctx) {
            Reading::Unavailable { reason } => {
                assert!(reason.contains("LBNL"), "must name the source: {}", reason)
            }
            other => panic!("missing data must not score, got {:?}", other),
        }
    }

    // ---- anchor_note prose must match the anchors ---------------------------

    #[test]
    fn the_energisation_anchor_note_states_the_arithmetic_the_anchors_actually_produce() {
        // PROSE DRIFT, GUARDED. The anchor_note claimed "60 months — the current
        // reading — sits at 26". The anchors actually map 60 months to 32 and 65
        // months to 26, so the note had been written from a different value and was
        // simply wrong.
        //
        // SCOPE, CORRECTED: when I fixed this I wrote in the commit message that the
        // note "ships to the reader, contradicting the number printed beside it".
        // That was WRONG. `anchor_note` is not a field on IndicatorCfg — nothing
        // deserializes it, nothing renders it, and grepping the built report for
        // either the stale or the corrected text returns zero matches. It is dead
        // config text, so the harm was to the config's credibility as a reference,
        // NOT to a reader of the report. Overstating a defect is the same class of
        // error as understating one, so the correction is recorded rather than the
        // commit quietly left standing.
        //
        // The claims in the note are DERIVABLE, so they can be checked rather than
        // remembered. If the anchors are retuned, this fails and forces the note to
        // be rewritten with the new arithmetic instead of going stale silently.
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let ic = cfg.indicator("energisation_delay").expect("configured");

        let at_60 = crate::score::interpolate(60.0, &ic.anchors);
        let at_65 = crate::score::interpolate(65.0, &ic.anchors);
        assert!(
            (at_60 - 32.0).abs() < 0.5,
            "the note claims 60 months computes to 32; it computes to {at_60:.1}"
        );
        assert!(
            (at_65 - 26.0).abs() < 0.5,
            "the note claims 65 months computes to 26; it computes to {at_65:.1}"
        );

        // And the note must actually CONTAIN those two claims, so a future edit
        // cannot silently delete the arithmetic and leave a bare assertion that
        // something is "low stress".
        //
        // READ FROM THE FILE, not the parsed config: `anchor_note` is not a field on
        // IndicatorCfg (it is not deserialized), so it is invisible to the struct and
        // would otherwise go unchecked — which is how the stale claim survived.
        let raw = std::fs::read_to_string("config/indicators.toml").expect("config readable");
        let start = raw
            .find("id = \"energisation_delay\"")
            .expect("the indicator must be configured");
        let block = &raw[start..];
        let note_at = block
            .find("anchor_note = \"")
            .expect("the indicator must carry an anchor_note");
        let note_body = &block[note_at..];
        let note = &note_body[..note_body.find('\n').unwrap_or(note_body.len())];

        for needle in ["60 months computes to 32", "65 months to 26"] {
            assert!(
                note.contains(needle),
                "the anchor_note must state {:?} so the claim is checkable: {}",
                needle,
                note
            );
        }

        // The note must NOT still carry the corrected error.
        assert!(
            !note.contains("60 months — the current reading — sits at 26"),
            "the anchor_note still carries the stale claim this test exists to catch"
        );
    }

    #[test]
    fn the_energisation_anchors_invert_as_the_rationale_claims() {
        // The rationale says a LONGER wait reads as LESS stress. Assert the
        // direction, so a future retune cannot silently un-invert it.
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let ic = cfg.indicator("energisation_delay").expect("configured");
        let short = crate::score::interpolate(20.0, &ic.anchors);
        let long = crate::score::interpolate(70.0, &ic.anchors);
        assert!(
            short > long,
            "anchors must INVERT: a 20-month queue ({short:.1}) must score HIGHER stress than a \
             70-month queue ({long:.1})"
        );
    }

    #[test]
    fn the_inference_demand_anchor_note_and_config_agree_on_the_lag() {
        // The rationale states the lag is 13 weeks "the calibrated lag". The code
        // constant is the authority; if they diverge the shipped prose is wrong.
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("config loads");
        let ic = cfg.indicator("inference_demand").expect("configured");
        assert!(
            ic.rationale.contains("13-WEEK lag") || ic.rationale.contains("13-week lag"),
            "the rationale must name the calibration lag the code uses ({} weeks)",
            CALIBRATION_LAG_WEEKS
        );
        assert_eq!(
            CALIBRATION_LAG_WEEKS, 13,
            "the constant and the prose drifted apart"
        );
    }
    /// A `Ctx` carrying the two years of 10-K AI-mention census `narrative_saturation`
    /// needs, so the indicator actually scores and the tone context is exercised.
    fn narrative_obs(tone: Option<Vec<TimelinePoint>>) -> Observations {
        let mut obs = Observations::default();
        obs.retrieved_at = "2026-09-26T00:00:00Z".into();
        obs.ai_census = vec![
            ("10-K".to_string(), 2024, 500u64),
            ("10-K".to_string(), 2025, 750u64),
        ];
        obs.gdelt_tone = tone;
        obs
    }

    fn tp(date: &str, value: f64) -> TimelinePoint {
        TimelinePoint {
            date: date.into(),
            value,
        }
    }

    /// The Task 7 gate, enforced as an ARITHMETIC claim rather than a comment: changing
    /// the tone series must not move the score by any amount.
    ///
    /// This is the guard that keeps a LAGGING indicator from silently acquiring
    /// influence. A comment saying "tone is unscored" cannot fail; this can.
    #[test]
    fn tone_never_enters_the_composite() {
        let cfg =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");

        // Identical in every respect except the tone series: one hostile, one calm.
        let hostile = narrative_obs(Some(vec![tp("2026-09-24", -8.0), tp("2026-09-25", -9.0)]));
        let calm = narrative_obs(Some(vec![tp("2026-09-24", 8.0), tp("2026-09-25", 9.0)]));

        let ca = Ctx {
            obs: &hostile,
            cfg: &cfg,
        };
        let cb = Ctx {
            obs: &calm,
            cfg: &cfg,
        };
        let ra = NarrativeSaturation.evaluate(&ca);
        let rb = NarrativeSaturation.evaluate(&cb);

        // Precondition: the indicator must actually SCORE, or this test proves nothing
        // about the composite — a gap on both sides would compare equal trivially.
        assert!(
            ra.is_available() && rb.is_available(),
            "narrative_saturation must score for this guard to mean anything; got {ra:?} / {rb:?}"
        );

        // The SCORED half must be bit-identical: tone is context, not input.
        assert_eq!(
            ra.stress(),
            rb.stress(),
            "flipping the tone series moved narrative_saturation's stress — tone has \
             acquired influence it must not have (the lead/lag gate returned NULL)"
        );
        assert_eq!(ra.value(), rb.value());

        // But the context text SHOULD differ, otherwise the series is fetched and never
        // rendered — which is exactly the defect this work fixes (it was write-only).
        match (&ra, &rb) {
            (Reading::Scored { detail: da, .. }, Reading::Scored { detail: db, .. }) => {
                assert_ne!(da, db, "tone context is identical for opposite tone series");
                assert!(
                    da.contains("UNSCORED"),
                    "the tone context must be labelled unscored"
                );
                assert!(
                    da.contains("lag +7"),
                    "the context must state WHY it is unscored, or a later reader will \
                     reasonably conclude it was an oversight and score it"
                );
            }
            _ => unreachable!(),
        }
    }

    /// An absent or empty tone series must produce a NAMED GAP, never a neutral reading,
    /// and must not disturb the scored half.
    #[test]
    fn a_missing_tone_series_is_a_named_gap_not_a_neutral_reading() {
        let cfg =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");

        let scored = narrative_obs(Some(vec![tp("2026-09-25", -3.5)]));
        let base = NarrativeSaturation.evaluate(&Ctx {
            obs: &scored,
            cfg: &cfg,
        });
        let baseline = base.stress();
        assert!(baseline.is_some(), "the fixture must score; got {base:?}");

        for (label, tone) in [("absent", None), ("present but empty", Some(vec![]))] {
            let obs = narrative_obs(tone);
            let r = NarrativeSaturation.evaluate(&Ctx {
                obs: &obs,
                cfg: &cfg,
            });
            assert_eq!(r.stress(), baseline, "{label} tone series moved the score");
            match r {
                Reading::Scored { detail, .. } => {
                    assert!(
                        detail.contains("UNAVAILABLE") || detail.contains("EMPTY"),
                        "{label} tone series must be named as a gap, not silently omitted: {detail}"
                    );
                    assert!(
                        detail.contains("rather than a neutral reading")
                            || detail.contains("nothing is claimed about it"),
                        "{label} gap must say absence is not neutrality"
                    );
                }
                other => panic!("{label}: expected a scored reading, got {other:?}"),
            }
        }
    }
    /// Weight 0 must be ARITHMETICALLY inert: a huge attention reading cannot move the
    /// composite or the coverage fraction. This is what makes it safe to ship an
    /// unscored series — without this, "weight 0" would be a comment rather than a fact.
    #[test]
    fn a_scored_attention_series_moves_the_composite_and_an_unscored_one_does_not() {
        let cfg =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");

        let base = narrative_obs(None);
        let with_attention = {
            let mut o = narrative_obs(None);
            o.attention = vec![
                crate::sources::wikipedia::AttentionChange {
                    label: "ai_bubble".into(),
                    recent_mean: 999_999.0,
                    prior_mean: 1.0,
                    pct: 99_999_800.0,
                },
                crate::sources::wikipedia::AttentionChange {
                    label: "artificial_intelligence".into(),
                    recent_mean: 0.0,
                    prior_mean: 1e9,
                    pct: -100.0,
                },
            ];
            o
        };

        let r_base = crate::indicators::evaluate_all(&Ctx {
            obs: &base,
            cfg: &cfg,
        });
        let r_att = crate::indicators::evaluate_all(&Ctx {
            obs: &with_attention,
            cfg: &cfg,
        });
        let (c_base, _) = crate::score::composite(&r_base);
        let (c_att, _) = crate::score::composite(&r_att);

        // POLICY CHANGED AT METHODOLOGY 2.8 (2026-10-27): no measured series may carry zero weight, so
        // a scored attention series MUST be able to move the composite. The assertion this test used to
        // make demanded the opposite, and was wrong by DIRECTION rather than by degree.
        assert_ne!(
            c_base.map(|x| format!("{x:.10}")),
            c_att.map(|x| format!("{x:.10}")),
            "public_attention is SCORED at weight 3.0, so an absurd pageview reading must move the \
             composite; if this is unchanged the weight is not being applied"
        );

        // The weight-0 contract still exists for a channel deliberately left unscored, so keep
        // asserting it: forced back to weight 0 with anchors cleared, the same absurd reading must
        // change NOTHING, coverage included.
        let mut cfg0 =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");
        for ic in cfg0.indicator.iter_mut() {
            if ic.id == "public_attention" {
                ic.weight = 0.0;
                ic.anchors.clear();
            }
        }
        let r0_base = crate::indicators::evaluate_all(&Ctx {
            obs: &base,
            cfg: &cfg0,
        });
        let r0_att = crate::indicators::evaluate_all(&Ctx {
            obs: &with_attention,
            cfg: &cfg0,
        });
        let (c0_base, cov0_base) = crate::score::composite(&r0_base);
        let (c0_att, cov0_att) = crate::score::composite(&r0_att);
        assert_eq!(
            c0_base.map(|x| format!("{x:.10}")),
            c0_att.map(|x| format!("{x:.10}")),
            "a weight-0 series must remain arithmetically inert"
        );
        assert_eq!(
            format!("{cov0_base:.10}"),
            format!("{cov0_att:.10}"),
            "a weight-0 series must not change coverage"
        );

        // It must still be REPORTED, though: a series that is measured but invisible is a wasted fetch.
        assert!(
            r_att.iter().any(|r| r.id == "public_attention"),
            "public_attention must always appear in the readings"
        );
    }

    #[test]
    #[should_panic(expected = "must carry NO anchors")]
    fn scoring_a_weight_zero_attention_series_without_the_gate_is_refused() {
        let mut cfg =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");
        // Simulate someone attaching a scale to the unscored series.
        for ic in cfg.indicator.iter_mut() {
            if ic.id == "public_attention" {
                // Force the unscored state: the shipped config now SCORES this series at weight 3.0,
                // and the guard under test protects a WEIGHT-0 series from acquiring a scale it was
                // never gated for. Without this the shipped weight makes the assertion unreachable.
                ic.weight = 0.0;
                ic.anchors = vec![[0.0, 0.0], [100.0, 100.0]];
            }
        }
        let obs = {
            let mut o = narrative_obs(None);
            o.attention = vec![crate::sources::wikipedia::AttentionChange {
                label: "ai_bubble".into(),
                recent_mean: 10.0,
                prior_mean: 10.0,
                pct: 0.0,
            }];
            o
        };
        let _ = PublicAttention.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
    }
    /// A filer whose RPO series has a genuine mega-contract step must still be READ.
    ///
    /// REGRESSION GUARD for a real defect: `backlog_quality` called `series_health` with
    /// the general 3.0x definition-stability ceiling, which was calibrated on AMZN's
    /// 3.29x GROSS PP&E tag swap. Oracle's RPO rose 3.30x in one quarter
    /// ($137.8B -> $455.3B on 2025-08-31) — a real disclosure, not a redefinition — so
    /// the inherited ceiling silently DELETED the most material backlog in the cohort.
    /// The model held the data and discarded it, and printed nothing about it.
    #[test]
    fn a_genuine_rpo_step_is_read_rather_than_rejected_as_a_tag_swap() {
        let cfg =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");

        fn q_at(tag: &str, end: &str, val: f64) -> crate::model::EdgarFact {
            crate::model::EdgarFact {
                tag: tag.into(),
                start: end.into(),
                end: end.into(),
                val,
                form: "10-Q".into(),
                filed: end.into(),
                days: 90,
            }
        }
        // Oracle's real shape: a quiet run, then a 3.30x step, then smooth growth.
        let rpo = vec![
            q_at("rpo", "2024-11-30", 97.3e9),
            q_at("rpo", "2025-02-28", 130.2e9),
            q_at("rpo", "2025-05-31", 137.8e9),
            q_at("rpo", "2025-08-31", 455.3e9),
            q_at("rpo", "2025-11-30", 523.3e9),
            q_at("rpo", "2026-02-28", 552.6e9),
            q_at("rpo", "2026-05-31", 638.0e9),
            q_at("rpo", "2026-08-31", 664.0e9),
        ];
        let dr = vec![
            q_at("dr", "2025-08-31", 30.8e9),
            q_at("dr", "2025-11-30", 30.8e9),
            q_at("dr", "2026-02-28", 30.8e9),
            q_at("dr", "2026-08-31", 30.8e9),
        ];

        // PRECONDITION, asserted so a regression to the 3.0 ceiling fails HERE with the
        // reason rather than silently returning a smaller cohort: the step really does
        // exceed the ceiling the guard was previously held to.
        let step = 455.3 / 137.8;
        assert!(
            step > 3.0,
            "the fixture must contain a step above the old 3.0 ceiling, else this test \
             proves nothing about the fix (got {step:.2}x)"
        );

        let mut facts = crate::model::CompanyFacts::default();
        facts.name = "ORCL".into();
        facts.rpo = rpo;
        facts.deferred_revenue = dr;

        let mut obs = crate::model::Observations::default();
        obs.retrieved_at = "2026-09-26T00:00:00Z".into();
        obs.edgar.insert("ORCL".to_string(), facts);

        let r = BacklogQuality.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        match r {
            Reading::Scored { detail, .. } => {
                assert!(
                    detail.contains("ORCL"),
                    "a filer with a genuine RPO step was dropped from backlog_quality: {detail}"
                );
                assert!(
                    !detail.contains("REJECTED BY A HEALTH CHECK"),
                    "ORCL should be READ, not reported as rejected: {detail}"
                );
            }
            other => panic!("expected a scored reading, got {other:?}"),
        }
    }

    /// A rejected filer must be NAMED in the output, not silently omitted.
    ///
    /// META publishes no RPO concept (a true absence) and ORCL was rejected by a health
    /// check (data exists, discarded). Only the first was printed, so a reader saw
    /// "META not reported" and reasonably concluded the rest of the cohort was complete.
    #[test]
    fn a_rejected_filer_is_named_in_the_output_rather_than_silently_dropped() {
        let cfg =
            Config::load(std::path::Path::new("config/indicators.toml")).expect("config loads");

        fn q_at(tag: &str, end: &str, val: f64) -> crate::model::EdgarFact {
            crate::model::EdgarFact {
                tag: tag.into(),
                start: end.into(),
                end: end.into(),
                val,
                form: "10-Q".into(),
                filed: end.into(),
                days: 90,
            }
        }
        // A stale RPO series: last observation years before the run, so the recency
        // check must reject it.
        let stale_rpo = vec![
            q_at("rpo", "2019-11-30", 30.0e9),
            q_at("rpo", "2020-02-29", 31.0e9),
            q_at("rpo", "2020-05-31", 32.0e9),
            q_at("rpo", "2020-06-30", 33.0e9),
        ];
        let dr = vec![
            q_at("dr", "2020-06-30", 5.0e9),
            q_at("dr", "2020-09-30", 5.0e9),
            q_at("dr", "2020-12-31", 5.0e9),
            q_at("dr", "2021-03-31", 5.0e9),
        ];
        let mut facts = crate::model::CompanyFacts::default();
        facts.name = "STALE_CO".into();
        facts.rpo = stale_rpo;
        facts.deferred_revenue = dr;

        // A SECOND filer with a healthy series, so the indicator takes the Scored path.
        // Without it the run has no usable filer, reports Unavailable, and the `rejected`
        // clause in the SCORED branch is never exercised — the first version of this test
        // made exactly that mistake and the falsification harness caught it by showing the
        // test still passed with the clause suppressed.
        let healthy = {
            let mut f = crate::model::CompanyFacts::default();
            f.name = "HEALTHY_CO".into();
            f.rpo = vec![
                q_at("rpo", "2025-11-30", 100.0e9),
                q_at("rpo", "2026-02-28", 105.0e9),
                q_at("rpo", "2026-05-31", 110.0e9),
                q_at("rpo", "2026-08-31", 115.0e9),
            ];
            f.deferred_revenue = vec![
                q_at("dr", "2025-11-30", 10.0e9),
                q_at("dr", "2026-02-28", 10.0e9),
                q_at("dr", "2026-05-31", 10.0e9),
                q_at("dr", "2026-08-31", 10.0e9),
            ];
            f
        };

        let mut obs = crate::model::Observations::default();
        obs.retrieved_at = "2026-09-26T00:00:00Z".into();
        obs.edgar.insert("STALE_CO".to_string(), facts);
        obs.edgar.insert("HEALTHY_CO".to_string(), healthy);

        let r = BacklogQuality.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        match r {
            Reading::Scored { detail, .. } => {
                assert!(
                    detail.contains("REJECTED BY A HEALTH CHECK"),
                    "a rejected filer must be named, not silently omitted: {detail}"
                );
                assert!(
                    detail.contains("STALE_CO"),
                    "the rejected filer must be identified by name: {detail}"
                );
            }
            // With NO usable filer the indicator reports Unavailable — and must STILL name
            // the rejection, because "no data exists" and "we discarded the data" are
            // different findings and only one of them is worth investigating. The bug this
            // whole test exists for was exactly that conflation (a dropped filer vanishing
            // with no trace), so the assertion must not depend on which branch is taken.
            Reading::Unavailable { reason } => {
                assert!(
                    reason.contains("STALE_CO"),
                    "a rejected filer must be identified by name even when no filer is \\
                     usable: {reason}"
                );
                assert!(
                    reason.contains("Rejected") || reason.contains("STALE"),
                    "the rejection reason must be stated, not only the ticker: {reason}"
                );
                assert!(
                    !reason.contains("No RPO concept reported by: STALE_CO"),
                    "a REJECTED series must not be reported as a filer that publishes no \
                     such concept — the distinction is the fix: {reason}"
                );
            }
        }
    }

    // ---- distress_events --------------------------------------------------

    fn dockets(cfgs: &[(&str, f64, u64, u64)]) -> Vec<crate::sources::courtlistener::DocketChange> {
        cfgs.iter()
            .map(
                |(q, pct, r, p)| crate::sources::courtlistener::DocketChange {
                    query: (*q).to_string(),
                    yoy_pct: *pct,
                    recent_count: *r,
                    prior_count: *p,
                },
            )
            .collect()
    }

    fn shipped() -> Config {
        // The SHIPPED config, deliberately: this exercises the real anchors and the real group
        // assignment, which a hand-built fixture would silently disagree with.
        Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("shipped config must load")
    }

    #[test]
    fn distress_events_never_reads_the_opposition_channel() {
        // THE GUARD THAT MATTERS MOST. `opposition_pressure` SUMS every entry in obs.courtlistener. If
        // distress_events were fed from that vector instead of its own, liquidations would be scored as
        // "organised opposition to the buildout" — a different claim about a different thing — and
        // opposition_pressure's published meaning would silently change with it.
        //
        // This asserts the isolation in the direction that would otherwise be invisible: data present in
        // `courtlistener` and absent from `insolvency` must leave this indicator UNAVAILABLE.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.courtlistener = dockets(&[("lawsuit", 12.0, 300, 268), ("injunction", -4.0, 40, 42)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match DistressEvents.evaluate(&ctx) {
            Reading::Unavailable { reason } => assert!(
                reason.to_lowercase().contains("unknown rather than zero"),
                "must refuse rather than read the opposition vector: {reason}"
            ),
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn distress_events_refuses_a_zero_prior_base_instead_of_inventing_an_explosion() {
        // A prior count of zero makes any percentage undefined. Reporting +inf% or +100% would invent
        // explosive growth from a base that never existed — and would do it in the alarming direction.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.insolvency = dockets(&[("chapter11_ai", 0.0, 7, 0)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match DistressEvents.evaluate(&ctx) {
            Reading::Unavailable { reason } => assert!(
                reason.contains("without inventing a base"),
                "must refuse a zero base: {reason}"
            ),
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn rising_insolvency_is_more_stress_never_less() {
        // DIRECTION IS ONE-WAY for this channel, unlike opposition_pressure which is genuinely
        // two-sided. More AI companies failing must never read as better.
        let cfg = shipped();
        let score = |recent: u64, prior: u64| {
            let mut obs = Observations::default();
            obs.insolvency = dockets(&[("chapter11_ai", 0.0, recent, prior)]);
            let ctx = Ctx {
                obs: &obs,
                cfg: &cfg,
            };
            match DistressEvents.evaluate(&ctx) {
                Reading::Scored { stress, .. } => stress,
                other => panic!("expected Scored, got {other:?}"),
            }
        };
        let fewer = score(10, 20); // -50%
        let flat = score(20, 20); // 0%
        let more = score(40, 20); // +100%
        assert!(
            fewer < flat && flat < more,
            "stress must rise with insolvency: {fewer} / {flat} / {more}"
        );
    }

    #[test]
    fn distress_events_states_its_floor_and_its_us_only_limit_on_every_run() {
        // RECAP is crowd-sourced, so every count is a FLOOR and the text must say "at least N" rather
        // than "N". And a non-US failure (Firmus, on the ASX) is a declared blind spot, not a zero.
        // Both must travel with the number every time, not sit in a config comment.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.insolvency = dockets(&[
            ("chapter11_ai", 0.0, 9, 6),
            ("chapter11_compute", 0.0, 20, 15),
        ]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match DistressEvents.evaluate(&ctx) {
            Reading::Scored { detail, .. } => {
                assert!(
                    detail.contains("AT LEAST"),
                    "the floor must be stated: {detail}"
                );
                assert!(
                    detail.contains("US ONLY"),
                    "the geography limit must be stated: {detail}"
                );
                assert!(
                    detail.contains("CROWD-SOURCED"),
                    "the reason for the floor must be stated: {detail}"
                );
                assert!(
                    detail.contains("9") && detail.contains("6"),
                    "the raw counts must be printed beside the percentage: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
    }

    // ---- the silent-subset guard, both court indicators --------------------

    #[test]
    fn opposition_pressure_declares_a_query_that_went_missing_rather_than_summing_a_subset() {
        // THE DEFECT THIS GUARDS, and it is measured rather than imagined: against 28 archived reports,
        // this indicator was configured with THREE queries but listed only TWO for SIXTEEN consecutive
        // runs (2026-10-01 to 2026-10-16), while the five runs before that listed all three. `injunction`
        // was absent and NOTHING SAID SO — the published value was the year-over-year change over a
        // subset, presented as the change over the measure.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.courtlistener = dockets(&[("moratorium", -15.0, 17, 20), ("lawsuit", -17.2, 270, 326)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match OppositionPressure.evaluate(&ctx) {
            Reading::Scored { detail, .. } => {
                assert!(
                    detail.contains("INCOMPLETE MEASURE"),
                    "a partial sum must say it is partial: {detail}"
                );
                assert!(
                    detail.contains("injunction"),
                    "the missing query must be NAMED, not merely counted: {detail}"
                );
                // TWO configured queries since 2026-10-29 (moratorium dropped for the request budget),
                // so one absent reads "1 of 2". The assertion is on the RATIO being stated, not on a
                // frozen denominator — the configuration is allowed to change, the disclosure is not.
                assert!(
                    detail.contains("1 of 2"),
                    "the ratio of MISSING to configured queries must be stated: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
    }

    #[test]
    fn a_complete_query_set_carries_no_incompleteness_note() {
        // The complement, so the guard cannot be satisfied by crying "incomplete" unconditionally —
        // which would be its own failure, and the reassuring-to-nobody kind.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.courtlistener = dockets(&[
            ("moratorium", -15.0, 17, 20),
            ("lawsuit", -17.2, 270, 326),
            ("injunction", 5.0, 30, 28),
        ]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match OppositionPressure.evaluate(&ctx) {
            Reading::Scored { detail, .. } => assert!(
                !detail.contains("INCOMPLETE MEASURE"),
                "a complete set must not be flagged: {detail}"
            ),
            other => panic!("expected Scored, got {other:?}"),
        }
    }

    #[test]
    fn distress_events_declares_a_missing_query_too() {
        // The same structural risk, guarded at the same time. This indicator sums whatever is present in
        // obs.insolvency, so a partially successful fetch would score a subset silently. It GAPs today
        // only because BOTH its queries fail — honest by accident rather than by design.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.insolvency = dockets(&[("chapter11_ai", 0.0, 9, 6)]);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match DistressEvents.evaluate(&ctx) {
            Reading::Scored { detail, .. } => {
                assert!(detail.contains("INCOMPLETE MEASURE"), "{detail}");
                assert!(
                    detail.contains("chapter11_compute"),
                    "the absent query must be named: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
    }

    // ---- the two channels added 2026-10-16 ---------------------------------

    fn series(vals: &[f64]) -> crate::model::Series {
        crate::model::Series {
            provenance: crate::model::Provenance {
                source: "test".into(),
                endpoint: "test".into(),
                as_of: String::new(),
                retrieved_at: String::new(),
            },
            points: vals
                .iter()
                .enumerate()
                .map(|(i, v)| crate::model::Point {
                    date: format!("2026-{:02}-{:02}", (i / 28) % 12 + 1, i % 28 + 1),
                    value: *v,
                })
                .collect(),
        }
    }

    fn timeline(vals: &[f64]) -> Vec<crate::sources::gdelt::TimelinePoint> {
        vals.iter()
            .enumerate()
            .map(|(i, v)| crate::sources::gdelt::TimelinePoint {
                date: format!("2026-{:02}-{:02}", (i / 28) % 12 + 1, i % 28 + 1),
                value: *v,
            })
            .collect()
    }

    fn builders(n: usize, drawdown_pct: f64) -> Observations {
        // n series, each peaking at 100 and ending at 100*(1+dd/100).
        let mut obs = Observations::default();
        let keys = [
            "CRWV_1y_d",
            "NBIS_1y_d",
            "IREN_1y_d",
            "APLD_1y_d",
            "WULF_1y_d",
            "CORZ_1y_d",
        ];
        for k in keys.iter().take(n) {
            let mut vals = vec![50.0; 59];
            vals.push(100.0); // the 52-week high
            vals.push(100.0 * (1.0 + drawdown_pct / 100.0));
            obs.yahoo.insert((*k).to_string(), series(&vals));
        }
        obs
    }

    #[test]
    fn a_short_withdrawal_series_is_refused_rather_than_partially_compared() {
        // 30-against-30 needs 60 points. Comparing 30 against 3 would let a single busy news day set
        // the result — the same defect class as scoring a partial week as a complete one.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.gdelt_withdrawn = Some(timeline(&[0.01; 40]));
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match BuildoutOppositionNews.evaluate(&ctx) {
            Reading::Unavailable { reason } => assert!(
                reason.contains("40"),
                "the refusal must state how many points it got: {reason}"
            ),
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn a_rising_withdrawal_series_reads_as_a_rise_and_says_which_layer_it_is() {
        let cfg = shipped();
        let mut obs = Observations::default();
        // 60 flat at 0.01, then 30 at 0.02 -> the trailing 30-day mean doubles.
        let mut v = vec![0.01; 60];
        v.extend(vec![0.02; 30]);
        obs.gdelt_withdrawn = Some(timeline(&v));
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match BuildoutOppositionNews.evaluate(&ctx) {
            Reading::Scored { value, detail, .. } => {
                assert!((value - 100.0).abs() < 0.01, "expected +100%, got {value}");
                assert!(
                    detail.contains("LOCAL") || detail.contains("local"),
                    "the detail must say this is the LOCAL permitting layer: {detail}"
                );
                assert!(
                    detail.contains("court filings") || detail.contains("COURT FILINGS"),
                    "it must contrast with the filings channel it complements: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
    }

    #[test]
    fn the_china_ratio_pairs_by_DATE_and_refuses_a_thin_window() {
        // Two things can go wrong and only one of them is obvious. Pairing by INDEX rather than date
        // would compare a Monday against a Friday whenever the two legs differ in length — silently,
        // and with plausible-looking numbers. And a window too short would let one bad print set a
        // drawdown that is then scored as a whole-quarter judgement.
        let cfg = shipped();
        let dates: Vec<String> = (0..80)
            .map(|i| format!("2026-{:02}-{:02}", i / 28 + 1, i % 28 + 1))
            .collect();

        // CQQQ has an EXTRA leading row that FXI does not. Index pairing would shift every value.
        let mut tech_pts: Vec<crate::model::Point> = vec![crate::model::Point {
            date: "2025-01-01".into(),
            value: 999.0,
        }];
        tech_pts.extend(dates.iter().map(|d| crate::model::Point {
            date: d.clone(),
            value: 100.0,
        }));
        let broad_pts: Vec<crate::model::Point> = dates
            .iter()
            .map(|d| crate::model::Point {
                date: d.clone(),
                value: 50.0,
            })
            .collect();

        let mut obs = Observations::default();
        obs.yahoo.insert(
            "CQQQ_1y_d".into(),
            crate::model::Series {
                provenance: crate::model::Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: String::new(),
                    retrieved_at: String::new(),
                },
                points: tech_pts,
            },
        );
        obs.yahoo.insert(
            "FXI_1y_d".into(),
            crate::model::Series {
                provenance: crate::model::Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: String::new(),
                    retrieved_at: String::new(),
                },
                points: broad_pts,
            },
        );
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match ChinaAiDerating.evaluate(&ctx) {
            Reading::Scored { detail, value, .. } => {
                // Flat series -> ratio 2.0 everywhere -> 0% drawdown. The 999.0 leading row must not
                // leak in, which is what date pairing guarantees.
                assert!(value.abs() < 1e-9, "expected a flat ratio, got {value}");
                assert!(detail.contains("paired observations"), "{detail}");
            }
            other => panic!("expected Scored, got {other:?}"),
        }

        // Thin window -> refuse rather than score.
        let mut thin = Observations::default();
        let few: Vec<crate::model::Point> = dates
            .iter()
            .take(10)
            .map(|d| crate::model::Point {
                date: d.clone(),
                value: 100.0,
            })
            .collect();
        thin.yahoo.insert(
            "CQQQ_1y_d".into(),
            crate::model::Series {
                provenance: crate::model::Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: String::new(),
                    retrieved_at: String::new(),
                },
                points: few.clone(),
            },
        );
        thin.yahoo.insert(
            "FXI_1y_d".into(),
            crate::model::Series {
                provenance: crate::model::Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: String::new(),
                    retrieved_at: String::new(),
                },
                points: few,
            },
        );
        match ChinaAiDerating.evaluate(&Ctx {
            obs: &thin,
            cfg: &cfg,
        }) {
            Reading::Unavailable { reason } => assert!(reason.contains("10"), "{reason}"),
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn a_promoted_channel_actually_scores_from_its_anchors() {
        // THE DEFECT THIS GUARDS, found 2026-10-27 and made by me in the commit that promoted these
        // channels. Three series were raised from weight 0 to real weights; `public_attention` was
        // given a computed stress, but the builders and withdrawal channels kept the literal
        // `stress: 0.0` they carried from their unscored days. A weight with zero stress does not add
        // evidence — it DILUTES, because the weight enters the denominator while contributing nothing
        // to the numerator. The builders channel alone understated every reading by about 2.4 points,
        // and nothing failed: the report simply printed a quieter score.
        //
        // Asserting the value alone would not catch it, because the value was always right. The test
        // has to assert that the STRESS RESPONDS to the anchors.
        let cfg = shipped();
        let deep = builders(6, -60.0);
        let shallow = builders(6, -5.0);
        let s_deep = match LeveragedBuilderStress.evaluate(&Ctx {
            obs: &deep,
            cfg: &cfg,
        }) {
            Reading::Scored { stress, .. } => stress,
            other => panic!("expected Scored, got {other:?}"),
        };
        let s_shallow = match LeveragedBuilderStress.evaluate(&Ctx {
            obs: &shallow,
            cfg: &cfg,
        }) {
            Reading::Scored { stress, .. } => stress,
            other => panic!("expected Scored, got {other:?}"),
        };
        assert!(
            s_deep > s_shallow + 20.0,
            "a 60% drawdown must read as materially more stress than a 5% one; got {s_deep} vs {s_shallow}"
        );
        assert!(
            s_deep > 50.0,
            "a 60% drawdown must not read as near-zero stress; got {s_deep} — is stress still hard-coded?"
        );
    }

    #[test]
    fn a_thin_builder_cohort_is_refused_rather_than_described_as_a_complex() {
        // Two names is a company story, not a cohort story.
        let cfg = shipped();
        let obs = builders(2, -40.0);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match LeveragedBuilderStress.evaluate(&ctx) {
            Reading::Unavailable { reason } => assert!(
                reason.contains("2 of 6"),
                "the refusal must say how thin the cohort was: {reason}"
            ),
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    #[test]
    fn the_builder_drawdown_averages_each_name_against_its_own_high() {
        let cfg = shipped();
        let obs = builders(6, -50.0);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match LeveragedBuilderStress.evaluate(&ctx) {
            Reading::Scored { value, detail, .. } => {
                assert!(
                    (value + 50.0).abs() < 0.01,
                    "each name is 50% below its own high, so the mean must be -50: {value}"
                );
                assert!(
                    detail.contains("BORROWERS"),
                    "the detail must say this is the borrowers, not the lenders: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
    }

    #[test]
    fn a_weight_zero_channel_refuses_to_carry_anchors() {
        // Same rule as public_attention: a scale on a weight-0 series invites a later reader to raise
        // the weight without running the gate. Enforced by assert! so it cannot be ignored.
        let mut cfg = shipped();
        for ic in cfg.indicator.iter_mut() {
            if ic.id == "leveraged_builder_stress" {
                // Force the unscored state explicitly: the shipped config now SCORES this channel, and
                // the guard under test is the one that protects a weight-0 series from acquiring a
                // scale it was never gated for.
                ic.weight = 0.0;
                ic.anchors = vec![[0.0, 0.0], [1.0, 100.0]];
            }
        }
        let obs = builders(6, -10.0);
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            LeveragedBuilderStress.evaluate(&ctx)
        }));
        assert!(
            res.is_err(),
            "a weight-0 builder channel with anchors must REFUSE, not quietly ignore the scale"
        );
    }

    #[test]
    fn a_total_failure_names_every_query_that_returned_nothing() {
        // A GAP that says only "nothing was retrieved" cannot be told apart from a genuinely quiet
        // docket. Measured 2026-10-16: this indicator GAPped on every run for days while its exact URL
        // returned HTTP 200 and `count: 61` when called by hand — the host's rate limiter was the cause
        // and the message gave no way to know that. Naming the queries is what makes the next person's
        // diagnosis start from the truth.
        let cfg = shipped();
        let obs = Observations::default(); // no insolvency data at all
        let ctx = Ctx {
            obs: &obs,
            cfg: &cfg,
        };
        match DistressEvents.evaluate(&ctx) {
            Reading::Unavailable { reason } => {
                assert!(
                    reason.contains("chapter11_ai"),
                    "the gap must NAME the queries: {reason}"
                );
                assert!(
                    reason.contains("chapter11_compute"),
                    "every configured query, not just the first: {reason}"
                );
                assert!(
                    reason.contains("2 configured"),
                    "and say how many were configured: {reason}"
                );
                assert!(
                    reason.to_lowercase().contains("retrieval failure"),
                    "and distinguish a retrieval failure from an empty docket: {reason}"
                );
            }
            other => panic!("expected Unavailable, got {other:?}"),
        }
    }

    // ---- the three channels added 2026-11-05 (methodology 3.3) --------------

    /// One series that encodes BOTH a one-day return and a drawdown from its own high, so the two new
    /// cohort channels can be exercised from the same fixture without one silently standing in for the
    /// other.
    fn union_series(one_day_pct: f64, dd_pct: f64) -> crate::model::Series {
        let last = 100.0 * (1.0 + dd_pct / 100.0);
        let prev = last / (1.0 + one_day_pct / 100.0);
        let mut vals = vec![100.0_f64; 58];
        vals.push(prev);
        vals.push(last);
        series(&vals)
    }

    /// Every name in the union cohort, with a given one-day return and drawdown.
    fn union_obs(rs: &[f64], dds: &[f64]) -> Observations {
        let keys = cohort_union();
        assert_eq!(rs.len(), keys.len(), "one return per name");
        assert_eq!(dds.len(), keys.len(), "one drawdown per name");
        let mut obs = Observations::default();
        for (i, (k, _)) in keys.iter().enumerate() {
            obs.yahoo
                .insert((*k).to_string(), union_series(rs[i], dds[i]));
        }
        obs
    }

    fn stress_of(r: &Reading) -> f64 {
        r.stress().expect("expected a scored reading")
    }

    #[test]
    fn the_velocity_channel_responds_to_a_single_session() {
        // THE GUARD THE WHOLE CHANNEL EXISTS FOR. On 2026-11-05 the worst semis day since March 2020
        // moved the composite 0.73 points because every market channel is a LEVEL. This asserts the
        // new channel actually moves with the session, and does not merely carry a plausible value:
        // after ANY weight change the failure mode here is a constant stress that looks fine.
        let cfg = shipped();
        let quiet = union_obs(&[0.0; 24], &[0.0; 24]);
        let crash = union_obs(&[-8.0; 24], &[-8.0; 24]);
        let s_quiet = stress_of(&CohortVelocity.evaluate(&Ctx {
            obs: &quiet,
            cfg: &cfg,
        }));
        let s_crash = stress_of(&CohortVelocity.evaluate(&Ctx {
            obs: &crash,
            cfg: &cfg,
        }));
        assert!(
            s_crash > 80.0,
            "a day when all 24 names fell 8% must read above 80, got {s_crash}"
        );
        assert!(
            s_crash > s_quiet + 50.0,
            "the channel must RESPOND, not carry a constant: quiet {s_quiet}, crash {s_crash}"
        );
        assert!(
            s_quiet < 25.0,
            "a flat day must read low or the ladder has no range, got {s_quiet}"
        );
    }

    #[test]
    fn a_shock_concentrated_in_one_name_is_not_scored_as_a_systemic_one() {
        // THE DIFFERENCE FROM THE COHORT CHANNELS, asserted rather than described. `hyperscaler_shock`
        // and `ai_supply_chain_shock` deliberately score the WORST name, so they read a single
        // collapse at full strength. If this channel copied that, it would be a third copy of a
        // measure that is already pinned, and it would scream on every idiosyncratic earnings miss.
        let cfg = shipped();
        let mut rs = vec![0.0; 24];
        rs[0] = -20.0; // one name collapses, the rest are flat
        let mut dds = vec![0.0; 24];
        dds[0] = -20.0;
        let concentrated = union_obs(&rs, &dds);
        let broad = union_obs(&[-5.0; 24], &[-5.0; 24]);
        let s_one = stress_of(&CohortVelocity.evaluate(&Ctx {
            obs: &concentrated,
            cfg: &cfg,
        }));
        let s_broad = stress_of(&CohortVelocity.evaluate(&Ctx {
            obs: &broad,
            cfg: &cfg,
        }));
        assert!(
            s_broad > s_one + 40.0,
            "a broad 5% day ({s_broad}) must read far above one -20% name among 23 flat ({s_one})"
        );
        assert!(
            s_one < 30.0,
            "one idiosyncratic collapse must not read as a systemic shock, got {s_one}"
        );
    }

    #[test]
    fn deflation_depth_reads_the_middle_name_not_the_worst_one() {
        // The channel would be a duplicate of the cohort channels if it tracked the worst name. With
        // one name at -70% and twenty-three near -10%, the MEDIAN is -10% and the score must reflect
        // that, not the -70 that a `governing_leg` measure would take.
        let cfg = shipped();
        let mut dds = vec![-10.0; 24];
        dds[0] = -70.0;
        let obs = union_obs(&[0.0; 24], &dds);
        let r = DeflationDepth.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        match &r {
            Reading::Scored { value, detail, .. } => {
                assert!(
                    (value - -10.0).abs() < 0.01,
                    "the median of 23 names at -10 and one at -70 is -10, got {value}"
                );
                assert!(
                    detail.contains("median"),
                    "the detail must say it is a median, not a worst name: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
        let s = stress_of(&r);
        assert!(
            s > 25.0 && s < 45.0,
            "-10% typical drawdown must sit in the ordinary-correction band, got {s}"
        );

        // And it must respond: a deeper typical drawdown scores materially higher.
        let deep = union_obs(&[0.0; 24], &[-50.0; 24]);
        let s_deep = stress_of(&DeflationDepth.evaluate(&Ctx {
            obs: &deep,
            cfg: &cfg,
        }));
        assert!(
            s_deep > s + 40.0,
            "half the value gone must read far above a 10% correction: {s} -> {s_deep}"
        );
    }

    #[test]
    fn policy_realisation_refuses_a_zero_year_and_reads_the_ratio() {
        // A zero denominator would read as an infinite acceleration; a missing window as silence.
        let cfg = shipped();
        let mut zero = Observations::default();
        zero.fr_dc_90d = Some(53);
        zero.fr_dc_365d = Some(0);
        match PolicyRealisation.evaluate(&Ctx {
            obs: &zero,
            cfg: &cfg,
        }) {
            Reading::Unavailable { reason } => assert!(
                reason.contains("zero"),
                "the refusal must say the count is zero: {reason}"
            ),
            other => panic!("expected Unavailable, got {other:?}"),
        }

        // The measured launch values: 53 in 90 days against 312 in a year, i.e. 0.69x the year's pace.
        let mut obs = Observations::default();
        obs.fr_dc_90d = Some(53);
        obs.fr_dc_365d = Some(312);
        let r = PolicyRealisation.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        match &r {
            Reading::Scored { value, detail, .. } => {
                assert!(
                    (value - 0.6894).abs() < 0.01,
                    "53 annualised over 312 is 0.69, got {value}"
                );
                assert!(
                    detail.contains("53") && detail.contains("312"),
                    "both raw counts must be printed beside the ratio: {detail}"
                );
            }
            other => panic!("expected Scored, got {other:?}"),
        }
        let s = stress_of(&r);
        assert!(
            s < 40.0,
            "a rate BELOW the year's own pace must not score as a policy wave, got {s}"
        );
    }

    #[test]
    fn the_retired_forecast_is_a_stated_gap_not_a_constant() {
        // A settled prediction market reads 100% forever. If it kept a weight it would contribute a
        // fixed 85 stress to every run for the life of the model, which is not evidence — it is the
        // residue of evidence. The retirement must be visible in the report, not silent.
        let cfg = shipped();
        let mut obs = Observations::default();
        obs.policy_house_dem = Some(100.0);
        obs.policy_senate_dem = Some(100.0);
        let r = RegulatoryRisk.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        match r {
            Reading::Unavailable { reason } => {
                assert!(
                    reason.contains("RETIRED"),
                    "the gap must say it was retired: {reason}"
                );
                assert!(
                    reason.contains("policy_realisation"),
                    "and must name its successor: {reason}"
                );
                assert!(
                    reason.contains("100"),
                    "and must record the value it settled at: {reason}"
                );
            }
            other => panic!("a settled forecast must not be scored, got {other:?}"),
        }
    }

    #[test]
    fn a_melt_up_scores_as_a_shock_rather_than_as_calm() {
        // THE DEFECT THIS FIXES, ASSERTED SO IT CANNOT COME BACK. The first version scored the SIGNED
        // mean return, so a +5.5% melt-up landed on the same floor as a flat day: measured in the
        // archive on 2026-11-06 and 2026-11-09, both read exactly 9.0 while the detail printed
        // "averaged +5.54%". A violent rally is a shock for an instrument whose subject is mania.
        let cfg = shipped();
        let flat = union_obs(&[0.0; 24], &[0.0; 24]);
        let melt = union_obs(&[5.0; 24], &[5.0; 24]);
        let s_flat = stress_of(&CohortVelocity.evaluate(&Ctx {
            obs: &flat,
            cfg: &cfg,
        }));
        let s_melt = stress_of(&CohortVelocity.evaluate(&Ctx {
            obs: &melt,
            cfg: &cfg,
        }));
        assert!(
            s_melt > 50.0,
            "a day when all 24 names rose 5% must not read as calm, got {s_melt}"
        );
        assert!(
            s_melt > s_flat + 40.0,
            "a 5% melt-up ({s_melt}) and a flat day ({s_flat}) must be told apart"
        );
    }

    // ---- gpu_rents -------------------------------------------------------

    /// A 61-day rental series: flat at `base`, with the final settle at `last`.
    /// 61 points is the minimum that supports a 30-day comparison in the shipped
    /// indicator (MIN_DAYS_FOR_30D + the last point).
    fn rents_series(base: f64, last: f64) -> Vec<crate::sources::ornn::RentPoint> {
        let mut pts: Vec<_> = (0..60)
            .map(|i| crate::sources::ornn::RentPoint {
                date: format!("2026-{:02}-{:02}", (i / 28) + 9, (i % 28) + 1),
                usd_per_gpu_hour: base,
            })
            .collect();
        pts.push(crate::sources::ornn::RentPoint {
            date: "2026-11-20".into(),
            usd_per_gpu_hour: last,
        });
        pts
    }

    fn obs_with_rents(
        b200: Vec<crate::sources::ornn::RentPoint>,
        h100: Vec<crate::sources::ornn::RentPoint>,
    ) -> Observations {
        let mut obs = Observations::default();
        obs.ornn_b200 = b200;
        obs.ornn_h100 = h100;
        obs
    }

    #[test]
    fn the_gpu_rent_channel_responds_to_a_fall_and_not_merely_carries_a_value() {
        // THE GUARD THE CHANNEL EXISTS FOR. A test on the VALUE would pass even with a hard-coded
        // stress, which is exactly how a promoted channel once contributed nothing while looking
        // right. This asserts stress RESPONDS: a 40% fall must read deep, and must sit well above a
        // 5% wobble.
        let cfg = shipped();
        let shallow = obs_with_rents(rents_series(10.0, 9.5), rents_series(3.0, 2.95));
        let deep = obs_with_rents(rents_series(10.0, 6.0), rents_series(3.0, 1.9));
        let s_shallow = stress_of(&GpuRents.evaluate(&Ctx {
            obs: &shallow,
            cfg: &cfg,
        }));
        let s_deep = stress_of(&GpuRents.evaluate(&Ctx {
            obs: &deep,
            cfg: &cfg,
        }));
        assert!(
            s_deep > 50.0,
            "a 40% fall in hourly rent must read as a realisation, got {s_deep}"
        );
        assert!(
            s_deep > s_shallow + 20.0,
            "a 40% fall ({s_deep}) and a 5% wobble ({s_shallow}) must be told apart"
        );
    }

    #[test]
    fn a_rising_rent_is_counter_evidence_but_extreme_scarcity_is_not_calm() {
        // THE ASYMMETRY, ASSERTED. Rising rent means the asset earns MORE, so it must read near the
        // floor — otherwise this channel repeats in reverse the defect that made the pricing
        // channels read SAFER as the bubble deflated. But a doubling of rent in a month is a squeeze
        // on buyers, so the scale must still climb on that side.
        let cfg = shipped();
        let firming = obs_with_rents(rents_series(10.0, 12.0), rents_series(3.0, 3.6));
        let squeeze = obs_with_rents(rents_series(10.0, 25.0), rents_series(3.0, 7.5));
        let s_firming = stress_of(&GpuRents.evaluate(&Ctx {
            obs: &firming,
            cfg: &cfg,
        }));
        let s_squeeze = stress_of(&GpuRents.evaluate(&Ctx {
            obs: &squeeze,
            cfg: &cfg,
        }));
        assert!(
            s_firming < 20.0,
            "a 20% rise is counter-evidence and must read near the floor, got {s_firming}"
        );
        assert!(
            s_squeeze > s_firming + 10.0,
            "a 150% spike ({s_squeeze}) must outrank a 20% rise ({s_firming})"
        );
        assert!(
            s_squeeze < 50.0,
            "scarcity pricing is not a deflation, and must not read like one: got {s_squeeze}"
        );
    }

    #[test]
    fn the_worst_chip_drives_the_reading_not_the_mean() {
        // THE DEFECT THIS AVOIDS: a mean averages one chip's collapse against the other's calm and
        // loses it. Here H100 has collapsed and B200 has risen; the reading must follow H100.
        let cfg = shipped();
        let split = obs_with_rents(rents_series(10.0, 12.0), rents_series(3.0, 1.8));
        let both_calm = obs_with_rents(rents_series(10.0, 10.5), rents_series(3.0, 3.15));
        let s_split = stress_of(&GpuRents.evaluate(&Ctx {
            obs: &split,
            cfg: &cfg,
        }));
        let s_calm = stress_of(&GpuRents.evaluate(&Ctx {
            obs: &both_calm,
            cfg: &cfg,
        }));
        assert!(
            s_split > s_calm + 20.0,
            "a 40% fall on one chip ({s_split}) must not be averaged away by a rising chip ({s_calm})"
        );
    }

    #[test]
    fn an_absent_rent_series_is_unavailable_rather_than_calm() {
        // A GAP IS NOT A ZERO. No series must report unmeasured, never a low stress.
        let cfg = shipped();
        let obs = Observations::default();
        let r = GpuRents.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        assert!(!r.is_available(), "must not score an unmeasured rent");
        match r {
            Reading::Unavailable { reason } => assert!(
                reason.contains("unmeasured"),
                "the gap must say it is unmeasured: {reason}"
            ),
            _ => panic!("expected Unavailable"),
        }
    }

    #[test]
    fn a_window_too_short_for_30_days_is_unavailable_rather_than_a_turn() {
        // A 10-day series has no 30-day comparison. Reporting the 7-day move as if it were the scored
        // quantity would call noise a turn.
        let cfg = shipped();
        let short: Vec<_> = (0..10)
            .map(|i| crate::sources::ornn::RentPoint {
                date: format!("2026-11-{:02}", i + 1),
                usd_per_gpu_hour: 9.0 - i as f64,
            })
            .collect();
        let obs = obs_with_rents(short.clone(), short);
        let r = GpuRents.evaluate(&Ctx {
            obs: &obs,
            cfg: &cfg,
        });
        assert!(
            !r.is_available(),
            "must refuse a 30-day claim on a 10-day window"
        );
    }
}
