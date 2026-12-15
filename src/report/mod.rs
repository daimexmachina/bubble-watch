pub mod charts;
pub mod html;
pub mod json;
pub mod layman;

use crate::config::Config;
use crate::model::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const DISCLAIMER: &str = "This tool is a state descriptor, not a forecast and not investment \
advice. It measures where a set of published indicators currently sit relative to documented \
historical reference points, and it says so plainly when it cannot measure something. It has no \
ability to tell you if or when a market reversal will occur, and it should not be the sole basis \
for any financial decision.";

/// Assemble the final report from evaluated readings. Pure.
///
/// History is not consulted: the trend is reported as absent with a reason, so
/// a caller that wants direction of travel must use `build_with_history`.
/// Keeping this signature means every existing caller keeps working unchanged.
pub fn build(
    readings: Vec<IndicatorReading>,
    obs: &Observations,
    cfg: &Config,
    generated_at: &str,
) -> Report {
    build_with_history(readings, obs, cfg, generated_at, &[], false, false)
}

/// Assemble the final report, including direction of travel against a baseline
/// drawn from `archive`.
///
/// PURE — the caller loads the archive and appends the new run. `recorded`
/// records whether this run was written to the archive, and `warnings` carries
/// any non-fatal problems found while reading it.
///
/// `history_consulted` says whether the CALLER actually read the run archive.
/// It exists because an empty slice is ambiguous: a command that never looks at
/// history and a command that looked and found nothing both pass `&[]`, and the
/// honest explanation of "no direction of travel" is completely different in
/// the two cases. Passing `false` makes the report say so instead of claiming
/// the history is empty.
///
/// The trend NEVER enters the composite. It is derived from the composite, so
/// scoring it inside the composite would make the score partly a function of its
/// own past; the composite is byte-identical with and without history, and
/// `tests/integration_tests.rs` asserts that.
pub fn build_with_history(
    readings: Vec<IndicatorReading>,
    obs: &Observations,
    cfg: &Config,
    generated_at: &str,
    archive: &[TrendPoint],
    recorded: bool,
    history_consulted: bool,
) -> Report {
    let mut readings = readings;
    let (comp_opt, coverage) = crate::score::composite(&readings);
    crate::score::attribute(&mut readings);

    // THE SPAN THE COMPOSITE CAN ACTUALLY OCCUPY, and the phase labels it can never reach.
    //
    // Every ladder deliberately starts above 0 and stops below 100, so the weighted mean inherits that
    // ceiling: measured 2026-11-10 it was 30.0 to 73.3 against bands at 35/55/75, which made `late` and
    // `critical` unreachable while the report said "out of 100". Tuning the bands to fit would be moving
    // a goalpost (see `phase::band_margin`); publishing the span is the honest alternative, and it is
    // printed beside the score rather than buried.
    let attainable = cfg.attainable_band().map(|(lo, hi)| {
        let c = comp_opt.unwrap_or(lo);
        let span = hi - lo;
        let position_pct = if span.abs() < f64::EPSILON {
            0.0
        } else {
            ((c - lo) / span * 100.0).clamp(0.0, 100.0)
        };
        let p = &cfg.phase;
        let mut unreachable = Vec::new();
        if lo >= p.early_max {
            unreachable.push("early".to_string());
        }
        if hi <= p.early_max || lo >= p.mid_max {
            unreachable.push("mid".to_string());
        }
        if hi <= p.mid_max || lo >= p.late_max {
            unreachable.push("late".to_string());
        }
        if hi < p.late_max {
            unreachable.push("critical".to_string());
        }
        crate::model::Attainable {
            low: lo,
            high: hi,
            position_pct,
            unreachable_phases: unreachable,
        }
    });

    // Sub-question scores. Computed from the SAME readings the composite uses, and
    // deliberately NOT fed back into it — a test asserts the composite is byte-identical
    // with and without them, exactly as it is for the trend.
    //
    // WHY THEY EXIST. A single number blends questions whose answers disagree, and the
    // blend hides the disagreement. Measured 2026-09-26: strain 53.3 vs pricing 25.2,
    // blended to 40.2. The strain block is the PRECONDITION for a bust and the pricing
    // block is its REALISATION, so averaging them understates the precondition for
    // exactly as long as the realisation has not arrived.
    let sub_questions: Vec<(String, u32)> = cfg
        .sub_question
        .iter()
        .map(|s| (s.key.clone(), s.order))
        .collect();
    let sub_scores = crate::score::sub_scores(&readings, &sub_questions);
    let sub_question_labels: Vec<(String, String, String, String)> = cfg
        .sub_question
        .iter()
        .map(|s| {
            (
                s.key.clone(),
                s.plain.clone(),
                s.label.clone(),
                s.role.clone(),
            )
        })
        .collect();

    // How much of this score is LIVE. CONTEXT ONLY, never an input to the composite.
    //
    // The composite blends indicators on different cadences, so a flat reading can mean
    // "nothing happened" or "most of this weight cannot move until the next filings". Those
    // two demand opposite responses, and without this field the headline cannot tell them
    // apart. Measured 2026-10-15: 55% of weight had not moved in weeks while the headline read
    // 40.5 as though it had been measured that day.
    //
    // Only computed when the caller actually read the archive: with no history there is
    // nothing to compare against, and claiming a freshness figure would invent one.
    let freshness = if history_consulted && !archive.is_empty() {
        Some(crate::history::freshness(
            archive,
            &readings,
            &crate::history::date_of(generated_at),
            crate::history::FRESHNESS_WINDOW_DAYS,
        ))
    } else {
        None
    };

    // How fast the inputs are moving. CONTEXT ONLY, never an input to the composite.
    //
    // Every indicator scores a LEVEL, and the config says outright that the level is not the signal
    // ("watch the change" / "catching the direction of travel is not implemented"). This supplies the
    // change the instrument already tells the reader to look at. Reported with `gross` beside `net`
    // because a weighted mean absorbs opposing moves, and net alone is what hid a +19.6 stress move.
    let velocity = if history_consulted && !archive.is_empty() {
        // Which channels read ONE session. Declared in config (`session = true`) rather than named
        // here, so the correction lives with the measurement rather than with the arithmetic.
        let session_ids: Vec<&str> = cfg
            .indicator
            .iter()
            .filter(|i| i.session)
            .map(|i| i.id.as_str())
            .collect();
        Some(crate::history::velocity(
            archive,
            &readings,
            &crate::history::date_of(generated_at),
            crate::history::VELOCITY_WINDOW_DAYS,
            &cfg.meta.schema_version,
            &session_ids,
        ))
    } else {
        None
    };

    let composite = comp_opt.unwrap_or(0.0);
    // CONFIDENCE IS COVERAGE **AND** FRESHNESS, NOT COVERAGE ALONE.
    //
    // Measured 2026-11-11: coverage 91.8% produced "high" while 94 of 201 weight (47%) had not moved
    // since 18 September, and the plain-English summary two paragraphs later said the slow half "has
    // not been re-measured". One word said confident, the prose said not really. A band that ignores
    // half the evidence is not a band; it is a restatement of the coverage number that already sits
    // beside it, which is why the downgrade below is conditional rather than decorative.
    const FRESH_ENOUGH: f64 = 0.6;
    let live_share = freshness
        .as_ref()
        .and_then(|f| (f.total_weight > 0.0).then(|| f.live_weight / f.total_weight));
    let confidence = crate::score::confidence_with_freshness(
        coverage,
        live_share,
        cfg.coverage_floor.low_below,
        cfg.coverage_floor.high_above,
        FRESH_ENOUGH,
    );

    let phase = match comp_opt {
        Some(c) => crate::phase::Phase::classify(c, cfg),
        None => crate::phase::Phase::Early,
    };

    let analog = crate::phase::analog_window(comp_opt, coverage, cfg);

    // Per-company exposure. A different level of analysis from the composite —
    // market-level configuration versus who carries the risk — so it is context
    // and never folded in.
    let exposure = crate::exposure::build(obs, &crate::history::date_of(generated_at));

    // Declared judgment. Reported beside the composite, never inside it.
    let judgments = crate::subjective::build();

    // Falsification tests. Reported beside the composite, never inside it.
    let falsifiers = crate::falsifiers::build(obs);

    // GSADF explosiveness test. A second, independent method: a formal test with
    // a published pedigree, rather than an anchored judgement. Reported alongside
    // the composite and never reconciled with it, because the tension between the
    // two is exactly what a reader should see.
    let mut gsadf_note: Option<String> = None;
    let explosiveness = if cfg.gsadf.enabled {
        let series_key = if obs.yahoo.contains_key("SPX_MAX_mo") {
            "SPX_MAX_mo"
        } else if obs.yahoo.contains_key("SPX_5y_mo") {
            "SPX_5y_mo"
        } else {
            ""
        };
        match obs.yahoo.get(series_key) {
            None => {
                gsadf_note = Some(
                    "the explosiveness test DID NOT RUN: no long-history price series was \
                     retrieved. That is a missing second method, not evidence either way, and \
                     the composite above is unaffected by its absence."
                        .into(),
                );
                None
            }
            Some(s) => {
                let r = crate::gsadf::run(&s.points, cfg.gsadf.monte_carlo_reps, cfg.gsadf.seed);
                if r.is_none() {
                    gsadf_note = Some(format!(
                        "the explosiveness test DID NOT RUN: the available series ({} \
                         observations) is too short to test. That is a missing second method, \
                         not evidence either way.",
                        s.points.len()
                    ));
                }
                r
            }
        }
    } else {
        gsadf_note = Some(
            "the explosiveness test DID NOT RUN in this build, by decision. Measured 2026-11-11: it returned the \
             same statistic in all 52 archived reports — 6.02 against a 1% critical value of 2.46, \
             window 1984-12 to 2026-03-01 — because the only long-history series reachable here is a \
             3-month-granularity index whose last observation is five months old. A test whose answer \
             cannot change is not a second opinion, so the card is removed rather than reprinted \
             daily. THE LAST RESULT IS RECORDED HERE ONCE, so the finding is not lost: significant at \
             the 1% level, on market-level data, for a window ending 2026-03-01. Re-enabling needs a \
             monthly series with a current observation."
                .into(),
        );
        None
    };

    // Direction of travel. Computed from the composite that was just produced,
    // and deliberately NOT fed back into it.
    let trend = if !history_consulted {
        // This command path never reads the archive at all. Say THAT, rather than
        // claiming no previous run exists — which would be false whenever a
        // previous run does exist, and would promise a comparison that this
        // command can never produce however many times it is re-run.
        crate::model::Trend::empty(
            "direction of travel was NOT computed because this command does not consult the \
             run archive. Use `report` or `trend` for a comparison against a recorded run. \
             This is a property of the command, not a statement about whether history exists.",
        )
    } else {
        let current = crate::history::point_from(
            &readings,
            composite,
            coverage,
            phase.id(),
            generated_at,
            &cfg.meta.schema_version,
            &sub_scores,
        );
        crate::history::compute(
            archive,
            &current,
            &readings,
            &cfg.trend,
            recorded,
            Vec::new(),
        )
    };

    // Model-versus-market attribution over the archive. Cheap, pure, and reported beside the
    // trend so a reader cannot see the history table without also seeing that most of its
    // movement is the instrument.
    let drift = if archive.is_empty() {
        None
    } else {
        Some(crate::drift::attribute_with_cfg(archive, cfg))
    };

    // How close the label is to flipping. Uses the model drift just computed as the reference, so
    // the margin is judged against this project's own measured behaviour rather than a guess.
    let band_margin = drift
        .as_ref()
        .and_then(|d| crate::phase::band_margin(composite, d.model_change.abs(), cfg));

    // Data quality: what is missing, and how much weight it carried.
    let total_weight = cfg.total_weight();
    let available_weight: f64 = readings
        .iter()
        .filter(|r| r.reading.is_available() && r.weight > 0.0)
        .map(|r| r.weight)
        .sum();

    let unavailable: Vec<UnavailableItem> = readings
        .iter()
        .filter(|r| !r.reading.is_available())
        .map(|r| UnavailableItem {
            id: r.id.clone(),
            label: r.label.clone(),
            weight: r.weight,
            critical: cfg.critical_channels.contains(&r.id),
            reason: match &r.reading {
                Reading::Unavailable { reason } => reason.clone(),
                _ => String::new(),
            },
        })
        .collect();

    // REAL GAPS vs RETIREMENTS vs MEASURED-BUT-UNSCORED. Only the first is missing evidence, and only
    // the first may be counted in the headline. Measured 2026-12-12: "4 indicator(s) unavailable" was
    // 1.33% of the model, because three of the four carried weight 0 by decision.
    let gap_weight: f64 = unavailable
        .iter()
        .filter(|u| u.weight > 0.0)
        .map(|u| u.weight)
        .sum();

    // Measured but deliberately unscored: a reading exists, the weight is zero by decision. Named
    // rather than inferred from `weight == 0`, because a weight-0 channel with NO reading is retired,
    // not measured, and a consumer reading only `status: "scored"` cannot tell the two apart.
    let measured_unscored: Vec<String> = readings
        .iter()
        .filter(|r| r.weight <= 0.0 && r.reading.is_available())
        .map(|r| r.id.clone())
        .collect();

    // Split once, used by the artifact, the hero and the headline — three renderers of one fact.
    let gaps: Vec<UnavailableItem> = unavailable.iter().filter(|u| u.weight > 0.0).cloned().collect();
    let retired: Vec<UnavailableItem> = unavailable
        .iter()
        .filter(|u| u.weight <= 0.0)
        .cloned()
        .collect();
    // Which CRITICAL channels are dark. Separated from coverage because coverage cannot rank
    // questions: 14 of 225 weight is 6% whether it is two event channels or a pageview feed.
    let critical_dark: Vec<String> = gaps
        .iter()
        .filter(|g| g.critical)
        .map(|g| g.id.clone())
        .collect();

    let sources = crate::sources::source_health(obs);
    // Caveats are generated from the actual state of the data, not boilerplate.
    let mut caveats = Vec::new();

    // Equity-only bias when credit is missing.
    let credit_missing = readings
        .iter()
        .any(|r| (r.id == "credit_hy" || r.id == "credit_ig") && !r.reading.is_available());
    let credit_present = readings
        .iter()
        .any(|r| (r.id == "credit_hy" || r.id == "credit_ig") && r.reading.is_available());
    if credit_missing {
        if credit_present {
            caveats.push(
                "PARTIAL CREDIT COVERAGE: one of the two credit-spread indicators is \
                 unavailable. The composite therefore leans more heavily on equity-price \
                 measures than intended."
                    .into(),
            );
        } else {
            caveats.push(
                "EQUITY-PRICE BIAS: both credit-spread indicators are unavailable (FRED is an \
                 optional source and is not currently answering from this host). The composite \
                 is consequently computed almost entirely from equity-market data, which is the \
                 half of the picture that reflects sentiment rather than financing conditions. \
                 Treat the level as provisional and compare only against other runs with the \
                 same coverage."
                    .into(),
            );
        }
    }

    // Comparability warning whenever coverage is imperfect.
    if coverage < 0.999 {
        caveats.push(format!(
            "COMPARABILITY: this run has {:.0}% weighted coverage. Because the composite is \
             renormalized over available weight, a run with different coverage is NOT directly \
             comparable to this one at the decimal level. Compare direction and the \
             per-indicator stresses, or re-run with all sources healthy.",
            coverage * 100.0
        ));
    }

    let fallbacks: Vec<String> = Vec::new();
    if !fallbacks.is_empty() {
        caveats.push(format!(
            "FILING BASIS: some cohort fundamentals came from annual filings rather than four \
             summed quarters ({}).",
            fallbacks.join(", ")
        ));
    }

    caveats.push(
        "PROXIES IN USE: valuation is price-stretch versus trend (no free earnings series); \
         concentration and breadth use cap-weight versus equal-weight returns (not a free-float \
         share). Issuance is no longer a proxy: it is computed from reported cash flows (cash \
         raised from stock issuance minus cash paid to repurchase stock, over operating cash flow), \
         which are available for every scored filer except AMZN, whose equity-issuance concept does \
         not exist because it does not issue equity. Each indicator's row names its own limitation."
            .into(),
    );
    // Double-counting disclosure. The config carries the full note, but a reader
    // of the report must not read these two rows as independent confirmations, so
    // it is stated where the numbers are.
    caveats.push(
        "NOT INDEPENDENT, AND NOW NOT DOUBLE-COUNTED: `concentration` and `breadth` measure the same \
         underlying quantity — equal-weight versus cap-weight performance — over different windows, \
         at r = -0.70 over 12 months and -0.93 over 6. The pair was first halved from 22 to 11 weight \
         at methodology 1.2, which treated the symptom; at methodology 3.5 `concentration` was retired \
         to weight 0 and `breadth` carries the signal alone. A reader should not treat the two names \
         appearing in this report as two pieces of evidence."
            .into(),
    );
    if let Some(n) = &gsadf_note {
        // A second method that silently vanishes is worse than one that reports
        // nothing: a reader would infer agreement where there is only absence.
        caveats.push(format!("EXPLOSIVENESS TEST: {}", n));
    }
    // The range the composite has ACTUALLY taken, which is the more useful fact than the arithmetic
    // span: the anchors permit 7.9-95.5, but over 54 recorded days the score has never left 35-48.
    let mut observed: Vec<f64> = archive.iter().map(|p| p.composite).collect();
    if let Some(c) = comp_opt {
        observed.push(c);
    }
    // One value per date: a September development burst wrote 29 runs on one day, and those re-runs
    // would otherwise widen the "empirical span" with runs that were never a new observation.
    let mut by_date: std::collections::BTreeMap<&str, f64> = std::collections::BTreeMap::new();
    for (i, p) in archive.iter().enumerate() {
        by_date.insert(p.date.as_str(), observed[i]);
    }
    if let Some(c) = comp_opt {
        by_date.insert(generated_at.split('T').next().unwrap_or(""), c);
    }
    let observed: Vec<f64> = by_date.into_values().collect();

    if let Some(a) = &attainable {
        caveats.push(format!(
            "SCALE SPAN. The anchors permit this composite to occupy {:.1}-{:.1}, so the ends of the \
             nominal 0-100 axis are not reachable — a quiet reading is deliberately not scored as \
             safety. This reading sits at {:.0}% of that span. THE EMPIRICAL SPAN IS THE MORE USEFUL \
             FACT: across {} recorded day(s) it has only ever occupied {:.1}-{:.1}.{}",
            a.low,
            a.high,
            a.position_pct,
            observed.len(),
            observed.iter().cloned().fold(f64::INFINITY, f64::min),
            observed.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
            if a.unreachable_phases.is_empty() {
                String::new()
            } else {
                format!(
                    " CONSEQUENCE, STATED PLAINLY: the phase label(s) {} CANNOT be produced by any \
                     value this composite can take. A reader should treat those words as unavailable \
                     in this build rather than as conditions that have not yet occurred.",
                    a.unreachable_phases.join(", ")
                )
            }
        ));
    }
    // THE EXPLOSIVENESS CARD CAN BE MONTHS STALE AND NEVER SAY SO.
    //
    // Measured 2026-11-11: the GSADF block was byte-identical across all 52 archived reports — one value,
    // window ending 2026-03-01 — because the series it reads resolves to 3-month granularity and its last
    // observation is five months before the run that displays it. A test statistic presented beside a
    // daily score, unchanging and undated, reads as a live second opinion. It is not.
    if let Some(s) = live_share {
        if s < 0.6 {
            caveats.push(format!(
                "CONFIDENCE IS COVERAGE AND FRESHNESS, AND THE BAND HAS BEEN DOWNGRADED FOR \
                 FRESHNESS: {:.0}% of the weight answered this run, but only {:.0}% of it has moved \
                 within the last 7 days. The rest is pinned to an older measurement, so 'high' would \
                 describe the sources rather than the reading. A flat headline is partly a statement \
                 about filing cadence.",
                coverage * 100.0,
                s * 100.0
            ));
        }
    }
    if let Some(r) = velocity.as_ref().and_then(|v| v.reason.as_ref()) {
        caveats.push(format!(
            "RECENT MOVEMENT NOT REPORTED: {}. The movement figures are withheld rather than \
             computed against a run that measured a different model.",
            r
        ));
    }
    if let Some(e) = &explosiveness {
        let end = crate::history::date_of(&e.window_end_date);
        let age_days = crate::history::days_between(&end, &crate::history::date_of(generated_at));
        if age_days.is_some_and(|d| d > 45.0) {
            caveats.push(format!(
                "EXPLOSIVENESS TEST IS STALE AND IS NOT AI-SPECIFIC. Its window ends {} — {:.0} days \
                 before this run — on a long history of the S&P 500, so it says nothing about the AI \
                 complex and nothing about the last {} months. It is printed because a second method \
                 that disagrees with the composite is informative; it is dated here because a \
                 constant statistic beside a daily score otherwise reads as a fresh finding.",
                e.window_end_date,
                age_days.unwrap_or(0.0),
                age_days.unwrap_or(0.0) / 30.0
            ));
        }
    }
    // WHAT THIS INSTRUMENT HAS NEVER SHOWN: PREDICTIVE POWER.
    //
    // `src/backtest.rs` is the most honest result in the repository and, until now, nothing in the
    // report ever mentioned it. Three historical peaks, three candidate precursors, all measured:
    //
    //     A  credit widening 3m > 0.25pp     31 episodes   caught 3/3   precision 10%
    //     C  widening FROM A TIGHT BASE       4 episodes   caught 1/3   precision 25%
    //     E  SPX 10% off its 12m high        25 episodes   caught 1/3   precision  4%
    //
    // A catches every peak and is still near-useless because it is on in 16% of months; E fires at or
    // after a peak rather than before it. The conclusion the module reaches — this data can REJECT a
    // predictor but cannot VALIDATE one — is a claim about THIS instrument's limits, and a reader who
    // is about to act on a stress score is entitled to it. Quoted rather than recomputed per run: the
    // figures come from the committed Shiller fixture and are covered by their own tests, and a
    // per-run recomputation would add minutes for a number that cannot change.
    caveats.push(
        "NO DEMONSTRATED PREDICTIVE POWER. This tool has been tested against the three bubble peaks \
         available in its own data — 2000-03, 2007-10, 2020-02 — and none of the candidate precursors \
         reached a usable precision: credit widening caught 3 of 3 peaks but fires in 16% of months, \
         widening from a tight base caught 1 of 3, and an SPX drawdown fires AT or AFTER a peak rather \
         than before it. Measured conclusion, unchanged since it was run: this data can REJECT a \
         predictor but cannot VALIDATE one, because three peaks is three anecdotes, not a sample. The \
         score describes a state; it has never been shown to time anything, and this line exists so \
         that no reader has to discover that for themselves."
            .into(),
    );

    // A CHANNEL THAT HAS GONE QUIET FOR DAYS, NAMED.
    //
    // `opposition_pressure` and `distress_events` produced no reading for fifteen consecutive runs
    // while every surface of the report described the gap as a benign rate limit. A GAP is honest on
    // the day it happens; a STREAK is a different fact, and it was visible only to someone who read
    // runs.jsonl. Derived from the archive rather than from this run's failures, so it survives the
    // day a source stops even being attempted.
    //
    // TWO CONDITIONS, AND BOTH WERE ADDED AFTER THE CAVEAT WAS CAUGHT LYING. Measured 2026-12-03:
    // on the very run that first SCORED `gpu_rents`, this block reported "gpu_rents (142 runs)"
    // because 142 archived runs predate the channel's existence and therefore contain no key for it.
    // The sentence it printed — "have produced NO reading" — was false in the report that carried
    // the reading, which is the worst place for a wrong statement.
    //
    //   * a channel that produced a reading in THIS run is not dark, whatever the archive says;
    //   * the count runs only over archived runs recorded under the CURRENT methodology. A channel
    //     cannot have been dark under a model that did not contain it.
    //
    // The cost of the second rule is that a version bump resets every streak, so a genuinely dark
    // channel goes unreported for a couple of runs (it needs three to reappear). That is the
    // conservative direction — it under-reports right after a change instead of manufacturing a
    // streak out of history the channel was never part of.
    {
        let scored_today: std::collections::BTreeSet<&str> = readings
            .iter()
            .filter(|r| r.reading.is_available() && r.weight > 0.0)
            .map(|r| r.id.as_str())
            .collect();
        let mut streaks: Vec<(String, usize)> = Vec::new();
        for ic in &cfg.indicator {
            if ic.weight <= 0.0 {
                continue;
            }
            if scored_today.contains(ic.id.as_str()) {
                continue;
            }
            let n = archive
                .iter()
                .rev()
                .take_while(|p| {
                    crate::history::methodology_of(p) == cfg.meta.schema_version.as_str()
                        && !p.stresses.contains_key(&ic.id)
                })
                .count();
            if n >= 3 {
                streaks.push((ic.id.clone(), n));
            }
        }
        streaks.sort_by(|a, b| b.1.cmp(&a.1));
        if !streaks.is_empty() {
            let list = streaks
                .iter()
                .map(|(id, n)| format!("{} ({} runs)", id, n))
                .collect::<Vec<_>>()
                .join(", ");
            caveats.push(format!(
                "CHANNELS DARK FOR DAYS: {}. These carry weight and have produced NO reading for \
                 three or more consecutive recorded runs, so the composite is being computed over a \
                 smaller model than the weight table implies. A single GAP is weather; a streak of \
                 this length is a source that has stopped answering, and the weight is being \
                 renormalised onto whatever is left.",
                list
            ));
        }
    }
    // ⚠ THIS PROSE IS PART OF THE VERSION AND MUST BE REWRITTEN IN THE SAME COMMIT AS A BUMP.
    // Measured 2026-12-03: the 3.6 run shipped a caveat that still described what 3.5 added, because
    // the text lives here rather than in the config. A reader comparing two reports is told what
    // changed between them by this sentence; if it is stale, the disclosure is worse than absent.
    caveats.push(format!(
        "METHODOLOGY VERSION {}. The tool records which version of the model produced each run, \
         and refuses to compute a direction of travel across a version change: redefining an \
         indicator changes what the composite MEANS, so a difference across such a change would \
         report an accounting change as a market move. This version added the PRICE OF THE \
         FINANCED ASSET — the hourly GPU rental index, scored on the WORST 30-day change across \
         B200 and H100 SXM, where a rent FALL is more stress (the asset earns less than the debt \
         raised against it assumes) and a rent RISE is counter-evidence scored near the floor, \
         with only an extreme spike penalised, as scarcity pricing that squeezes buyers. What it \
         does NOT do is decide whether a rise is demand or scarcity: that distinction needs the \
         token-expenditure side, and no free source publishes it, so the reading says so instead \
         of guessing. Runs recorded before it are preserved but cannot serve as baselines.",
        cfg.meta.schema_version
    ));
    caveats.push(
        "A CALM READING IS NOT EVIDENCE OF SAFETY. Bubbles are generally identifiable only in \
         hindsight, and cheap credit or healthy breadth are consistent with both 'no bubble' and \
         'the quiet phase of one'. More generally: this tool reports the STATE of a set of \
         indicators, and state extremity carries no timing information."
            .into(),
    );
    caveats.push(
        "CREDIT IS SCORED AS LEVEL, NOT COMPLACENCY. A wide spread reads as high stress and a \
         tight one as low. Scoring tight spreads as the bubble signal is a defensible \
         alternative (credit tightened into the dot-com peak) but is deliberately not used here: \
         HY OAS has a ~3.0% median over the available record, so a level-based complacency score \
         would read most of the last decade as a bubble — a near-constant with no timing value. \
         The informative credit signal is the DIRECTION OF TRAVEL from a tight base. Measured \
         effect of the alternative reading on this composite: 32.4 -> 44.2, i.e. early -> late."
            .into(),
    );

    // Direction of travel: when no delta could be produced, state the refusal and WHY it
    // was a refusal rather than missing data.
    //
    // NO RATIONALE IS APPENDED HERE. Each rejection in `history::is_eligible` now carries
    // its own explanation, because the causes are genuinely different: a same-day run, an
    // insufficient elapsed gap, a methodology change, and a coverage mismatch are four
    // distinct reasons and only one of them is about coverage. This site previously bolted
    // one fixed coverage rationale onto every refusal, which meant an archive rejected
    // purely for a methodology change at identical coverage was explained with a cause
    // that had not occurred. Explaining the wrong cause is the same class of error as
    // inventing the number.
    if trend.delta.is_none() {
        if let Some(reason) = &trend.reason {
            // `trim_end_matches('.')`: reasons may end in a full stop, and
            // "{}. ..." would otherwise emit a doubled stop.
            caveats.push(format!(
                "DIRECTION OF TRAVEL NOT REPORTED: {}.",
                reason.trim_end_matches('.')
            ));
        }
    }

    let headline = match comp_opt {
        Some(c) => {
            // Append direction of travel only when it is actually available, so
            // the headline never implies a trend that was refused.
            let dir = match &trend.delta {
                Some(d) => format!(
                    " Direction of travel: {} {:+.1} over {:.0} day(s) against the {} baseline \
                     ({}% coverage).",
                    d.direction.as_str(),
                    d.composite_delta,
                    d.elapsed_days,
                    d.baseline_date,
                    d.baseline_coverage * 100.0
                ),
                None => String::new(),
            };
            // Two clauses that stop one blended number from being misread. Both are
            // DERIVED from readings already made; neither is an input to the composite.
            let split = question_split_note(&sub_scores);
            let fresh = freshness_note(freshness.as_ref());
            let vel = velocity_note(velocity.as_ref());
            // THE MACHINE HEADLINE CARRIES THE SAME QUALIFIER AS THE HERO. `headline` is what every
            // dashboard and `series.csv` reader sees, so a phase claim that is qualified only in HTML
            // is a bare claim one layer down. Measured 2026-12-12: band_margin 8.4 against drift 10.9.
            let band = phase_fragility_note(band_margin.as_ref(), coverage);
            format!(
                "Composite bubble-stress {:.1}/100 ({} phase) on {:.0}% weighted coverage, {} \
                 confidence. {} of {} weight available; {}{}{}{}{}{}",
                c,
                phase.id(),
                coverage * 100.0,
                confidence,
                available_weight,
                total_weight,
                gap_summary_text(&gap_facts(
                    total_weight,
                    gap_weight,
                    &gaps,
                    retired.len(),
                )),
                band,
                split,
                fresh,
                vel,
                dir
            )
        }
        None => "NO COMPOSITE PRODUCED: no configured indicator could be measured from the \
                 available sources. This is reported as a total data failure rather than a score \
                 of zero, because zero would imply a measurement that was never taken."
            .to_string(),
    };

    // The plain-English summary is generated from the same numbers as the rest
    // of the report, so it cannot drift out of sync with the data.
    let placeholder = Report {
        tool: "bubble-watch".into(),
        version: VERSION.into(),
        generated_at: generated_at.into(),
        composite,
        coverage,
        confidence: confidence.to_string(),
        attainable: attainable.clone(),
        sub_scores,
        sub_question_labels,
        failures: obs.failures.clone(),
        freshness,
        velocity,
        phase: phase.id().to_string(),
        phase_label: phase.label().to_string(),
        phase_detail: phase.detail().to_string(),
        layman: crate::report::layman::LaymanSummary {
            what_this_is: String::new(),
            the_score: String::new(),
            what_is_stretched: String::new(),
            what_is_calm: String::new(),
            what_we_cannot_measure: String::new(),
            about_timing: String::new(),
            direction_of_travel: String::new(),
            the_questions_disagree: String::new(),
            known_blind_spots: String::new(),
            bottom_line: String::new(),
        },
        analog,
        trend,
        drift,
        band_margin,
        exposure,
        falsifiers,
        judgments,
        explosiveness,
        indicators: readings,
        data_quality: DataQuality {
            total_weight,
            available_weight,
            coverage,
            gaps,
            retired,
            measured_unscored,
            gap_weight,
            gap_weight_pct: if total_weight > 0.0 {
                100.0 * gap_weight / total_weight
            } else {
                0.0
            },
            critical_dark,
            unavailable,
            notes: vec![
                "Unavailable indicators are never imputed, defaulted, or scored.".into(),
                "The composite is renormalized over available weight, so a degraded source \
                 reduces coverage rather than shifting the level."
                    .into(),
            ],
        },
        sources,
        headline,
        caveats,
        disclaimer: DISCLAIMER.into(),
    };

    let layman = crate::report::layman::summarize(&placeholder);

    Report {
        layman,
        ..placeholder
    }
}

/// Name the two endpoints the single composite blends, because they answer opposite
/// questions on opposite clocks.
///
/// WHY THIS CLAUSE EXISTS. Read alone, "40.5/100" invites the reading "the system is 40%
/// stressed". That is not what it says. The number is the weighted average of a quarterly
/// PRECONDITION reading and a daily REALISATION reading, and on 2026-10-15 those were 54.3
/// and 25.2. So a calm market dragged the average ~14 points below the fragility it was
/// averaged against — and the calmer the market, the more the average understates the
/// precondition. Reporting the blend without its endpoints makes the score look reassuring
/// precisely when it is early.
///
/// CONTEXT ONLY — derived from `sub_scores`, which is itself proven never to enter the
/// composite.
fn question_split_note(subs: &[crate::score::SubScore]) -> String {
    let get = |k: &str| subs.iter().find(|s| s.key == k).and_then(|s| s.score);
    let (Some(st), Some(pr)) = (get("strain"), get("pricing")) else {
        return String::new();
    };
    format!(
        " THIS IS AN AVERAGE OF TWO DIFFERENT CLOCKS. The PRECONDITION (spending & \
         balance-sheet strain, quarterly) reads {:.1}; the REALISATION (market pricing, daily) \
         reads {:.1}. Read the strain figure as the WARNING and the pricing figure as the \
         CONFIRMATION: a calm market pulls this average DOWN while the fragility it is averaged \
         against is unchanged, which is what being EARLY looks like rather than evidence of \
         safety.",
        st, pr
    )
}

/// Say how much of the score is live, and how far back its unchanged part reaches.
///
/// WHY THIS CLAUSE EXISTS. "Direction of travel: flat" is only informative if a reader knows
/// whether the inputs COULD have moved. Measured 2026-10-15: 55% of the model's weight is
/// quarterly-cadence data that had not changed in weeks, so the score could move only a
/// fraction as fast as the information reaching it, and a flat reading said nothing about
/// whether the world was quiet. Without this, "flat" reads as "stable" when it may mean
/// "most of this cannot move until November".
///
/// CONTEXT ONLY — never an input to the composite.
fn freshness_note(f: Option<&crate::history::Freshness>) -> String {
    let Some(f) = f else {
        return String::new();
    };
    if f.total_weight <= 0.0 {
        return String::new();
    }
    let live_pct = 100.0 * f.live_weight / f.total_weight;
    let frozen_pct = 100.0 * f.frozen_weight / f.total_weight;
    let oldest = match (&f.oldest_change, f.oldest_change_days) {
        (Some(d), Some(age)) => format!("{} ({} day(s) ago)", d, age),
        (Some(d), None) => d.clone(),
        _ => "an unknown date".to_string(),
    };
    format!(
        " FRESHNESS: only {:.0}% of this weight moved within the last {} day(s); the other \
         {:.0}% has not changed since {}, so that part of the score is pinned to that date \
         rather than measured today, and {} of {} indicators are quarterly-cadence data that \
         cannot move again until the next filings. A flat headline therefore does NOT mean the \
         world was quiet.",
        live_pct,
        f.window_days,
        frozen_pct,
        oldest,
        f.frozen_indicators,
        f.frozen_indicators + f.live_indicators
    )
}

/// What `data_quality` says about missing weight, reduced to the facts both renderers need.
///
/// WHY THIS EXISTS. Measured 2026-12-13: the HTML said "MISSING … nothing" at full coverage while the
/// JSON headline, computing the same fact inline, printed `-0.0 of that weight is missing (-0.00%)`.
/// Two renderers, one struct, two answers — and the signed zero read as a result. The facts are
/// derived once here so a branch cannot exist in one renderer and not the other.
pub(crate) struct GapFacts {
    pub total: f64,
    pub weight: f64,
    pub pct: f64,
    pub retired: usize,
    pub heaviest: Option<(String, f64)>,
    pub critical_dark: usize,
    pub others: usize,
}

/// EMIT A REPORT AS A PAIR, WITH THE PAGE DERIVED FROM THE ARTIFACT IT SHIPS BESIDE.
///
/// The page used to be authored and the JSON written next to it, two siblings with no parent-child
/// relation — the same disease as `failures[]`/`reason`/`sources[]` and `58.9`/`59.0`. Measured
/// 2026-12-13: `out/` held 86 HTML and 85 JSON, because a page had been restored from the only copy the
/// system keeps while its input was gone, and `render(json) == html` was unrunnable for the one page
/// everyone was reading.
///
/// So the order is inverted: write the JSON, **read the file back off disk**, parse what was actually
/// stored, render from that, and refuse if either step fails. The page is then a projection by
/// construction, a missing input cannot leave a page behind it, and the purity test stops being a test
/// of faithfulness and becomes a tautology that cannot break.
pub fn emit_pair(
    dir: &std::path::Path,
    stem: &str,
    r: &crate::model::Report,
    pretty: bool,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    emit_pair_with_build(dir, stem, r, None, pretty)
}

/// Emit a pair, carrying the build block into the JSON.
///
/// The block is written on the same path as everything else — JSON, read back off disk, then the page
/// rendered from the parsed value — so a page still cannot exist without the artefact it ships
/// beside, and the artefact now says which code and which payloads produced it.
pub fn emit_pair_with_build(
    dir: &std::path::Path,
    stem: &str,
    r: &crate::model::Report,
    build: Option<&crate::build_info::BuildInfo>,
    pretty: bool,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let json_path = dir.join(format!("{stem}.json"));
    let html_path = dir.join(format!("{stem}.html"));

    // NO DIRTY CHECK HERE. This is the dev path — `report --out`, and every test fixture — and it may
    // write an artifact stamped `dirty:true` so the numbers stay inspectable. The refusal that matters
    // lives one level up, in `emit_release_pair`, which is what the release path calls.
    let _ = build;
    std::fs::write(&json_path, crate::report::json::to_json_with_build(r, build, pretty))
        .map_err(|e| format!("cannot write {}: {e}", json_path.display()))?;

    // Read it BACK: the artifact that ships is the one on disk, not the string in this process.
    let stored = std::fs::read_to_string(&json_path)
        .map_err(|e| format!("wrote {} but cannot read it back: {e}", json_path.display()))?;
    let back: crate::model::Report = serde_json::from_str(&stored).map_err(|e| {
        format!(
            "REFUSING TO EMIT A PAGE: {} does not parse back into a Report ({e})",
            json_path.display()
        )
    })?;
    std::fs::write(&html_path, html::render(&back))
        .map_err(|e| format!("cannot write {}: {e}", html_path.display()))?;
    Ok((json_path, html_path))
}

/// Emit the pair that BECOMES the release, refusing a build that names no source.
///
/// This is the distinction the cycle needed: a run from a dirty tree is real evidence and may be
/// written down; it may not become the thing published as the reading. `commit` + `dirty:true`
/// resolves to no revision in the repo, so nobody can rebuild the artifact that is on disk — and on
/// 2026-12-14 the 13:30 job published exactly that, stamped `990a771-dirty`.
///
/// The refusal lives in the binary, not in `daily-refresh.sh`, because the timer is not the only
/// caller that writes a release; a manual invocation must meet the same rule.
pub fn emit_release_pair(
    dir: &std::path::Path,
    stem: &str,
    r: &crate::model::Report,
    build: &crate::build_info::BuildInfo,
    pretty: bool,
) -> Result<(std::path::PathBuf, std::path::PathBuf), String> {
    if build.dirty || build.commit == "unknown" {
        return Err(format!(
            "REFUSING TO PUBLISH A DIRTY BUILD: this binary was compiled from {} (dirty={}), so the \
             artifact would name no revision anyone can rebuild. Commit, then rebuild — the stamp is \
             fixed at compile time and cannot be corrected afterwards.",
            build.commit, build.dirty
        ));
    }
    // A DATED ARTIFACT IS IMMUTABLE. Until 2026-12-14 the 13:30 job rewrote `out/<date>.{json,html}`
    // in place every day, so a "dated" file was whatever the last run left there: `ARCHIVE_MANIFEST`
    // pinned hashes that no longer described the disk, a verifier's read attached to a document that
    // had already been replaced, and the pin itself went stale within the same hour it was written.
    // A second emit for a date that already exists now writes a run-id-suffixed pair beside the first
    // and says so; it never touches the bytes that were there before.
    let mut chosen = stem.to_string();
    if dir.join(format!("{stem}.json")).exists() {
        chosen = format!("{stem}.{}", build.commit);
        let mut n = 2;
        while dir.join(format!("{chosen}.json")).exists() {
            chosen = format!("{stem}.{}-{n}", build.commit);
            n += 1;
        }
    }
    let (j, h) = emit_pair_with_build(dir, &chosen, r, Some(build), pretty)?;
    if chosen != stem {
        println!(
            "note: {stem}.json already exists and is immutable; this run was written as {chosen} \
             instead. The earlier pair is unchanged — a rerun must never overwrite a dated artifact."
        );
    }
    Ok((j, h))
}

pub(crate) fn gap_facts(
    total: f64,
    gap_weight: f64,
    gaps: &[crate::model::UnavailableItem],
    retired: usize,
) -> GapFacts {
    // `-0.0` and floating dust are not gaps. Half a thousandth of a weight point is below the
    // resolution of every figure this report prints, so it renders as nothing rather than as a
    // negative quantity.
    let weight = if gap_weight > 5e-4 { gap_weight } else { 0.0 };
    // CRITICALITY FIRST, THEN WEIGHT. A dark event channel is the material fact even when a heavier
    // level channel is also missing: losing `distress_events` means the report cannot see a failure,
    // while losing a pageview feed means it cannot see attention. Those are not the same loss.
    let heaviest = gaps
        .iter()
        .max_by(|a, b| {
            a.critical
                .cmp(&b.critical)
                .then(
                    a.weight
                        .partial_cmp(&b.weight)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
        })
        .map(|g| (g.label.clone(), g.weight, g.critical));
    GapFacts {
        total,
        weight,
        pct: if total > 0.0 { 100.0 * weight / total } else { 0.0 },
        retired,
        heaviest: heaviest.as_ref().map(|(l, w, _)| (l.clone(), *w)),
        critical_dark: gaps.iter().filter(|g| g.critical).count(),
        others: gaps.len().saturating_sub(1),
    }
}

/// The plain-text form of the gap statement, for the machine headline.
pub(crate) fn gap_summary_text(f: &GapFacts) -> String {
    if f.weight > 0.0 {
        let kind = if f.critical_dark > 1 {
            format!("CRITICAL GAPS — {} event channels are dark", f.critical_dark)
        } else if f.critical_dark == 1 {
            "CRITICAL GAP — an event channel is dark".to_string()
        } else {
            "Largest single gap".to_string()
        };
        let named = match &f.heaviest {
            Some((label, w)) => format!(" {}: {} (weight {:.1}).", kind, label, w),
            None => String::new(),
        };
        format!(
            "{:.1} of {:.0} weight is missing ({:.2}%){}, and {} retired or deliberately unscored \
             channel(s) are counted separately, not as gaps.{}",
            f.weight,
            f.total,
            f.pct,
            if f.others > 0 {
                format!(", with {} further gap(s) listed below", f.others)
            } else {
                String::new()
            },
            f.retired,
            named
        )
    } else {
        format!(
            "nothing is missing — all {:.0} weight answered, with {} retired or deliberately \
             unscored channel(s) counted separately.",
            f.total, f.retired
        )
    }
}

/// The machine-readable counterpart of the hero's phase qualifier.
///
/// `headline` is what every dashboard and `series.csv` reader consumes, so a phase claim qualified
/// only in HTML is still a bare claim one layer down. Fragile only: when the margin sits outside
/// demonstrated model drift the plain phase is the honest rendering and this returns nothing.
pub(crate) fn phase_fragility_note(
    band: Option<&crate::phase::BandMargin>,
    coverage: f64,
) -> String {
    match band.filter(|b| b.fragile) {
        Some(b) => format!(
            " PHASE LABEL FRAGILE: {:.1} pts at {:.0}% coverage from the {} boundary against {:.1} \
             pts of demonstrated model drift — the label could change from a model edit alone, so it \
             is a location on a scale, not a classification.",
            b.margin,
            coverage * 100.0,
            b.boundary,
            b.model_drift
        ),
        None => String::new(),
    }
}

/// Say how fast the inputs are moving, and name the largest movers.
///
/// WHY THIS CLAUSE EXISTS. Every indicator here scores a LEVEL, and the config instructs the reader to
/// watch the CHANGE instead. Nothing measured the change, so the model's largest recent deterioration
/// was invisible: on 2026-10-16 `volatility` moved +19.6 stress points in seven days while the composite
/// moved +0.13. A weighted mean absorbs opposing moves, so the level can sit still while the components
/// are in violent disagreement — and "the score is flat" then reads as "nothing is happening" when the
/// truth is "channels are moving hard in opposite directions".
///
/// `net` and `gross` are printed TOGETHER for that reason. Net alone is what hid the signal; gross is
/// what tells the reader the movement was real.
///
/// CONTEXT ONLY — never an input to the composite.
fn velocity_note(v: Option<&crate::history::Velocity>) -> String {
    let Some(v) = v else {
        return String::new();
    };
    let Some(since) = v.since.as_deref() else {
        return " RECENT MOVEMENT: unknown — no earlier reading to measure a change from, so this \
                report cannot say whether anything is currently deteriorating."
            .to_string();
    };
    if v.movers.is_empty() {
        return String::new();
    }
    // Name the largest riser and the largest faller: a reader needs to know WHO moved, and naming only
    // the biggest absolute mover would hide that the movement is two-sided.
    let top = |want_rise: bool| {
        v.movers
            .iter()
            .find(|m| (m.contribution > 0.0) == want_rise)
            .map(|m| {
                format!(
                    "{} {:+.1} stress ({:+.2} on the score)",
                    m.id, m.delta, m.contribution
                )
            })
    };
    let rise = top(true).unwrap_or_else(|| "nothing rose".into());
    let fall = top(false).unwrap_or_else(|| "nothing fell".into());
    // A channel that scores one session cannot be read as "it changed over the week" from two single
    // days, so say which channels were averaged. Without this the reader sees a delta and assumes a
    // trend, which is the exact mistake the averaging exists to stop.
    let averaged: Vec<&str> = v
        .movers
        .iter()
        .filter(|m| m.basis.as_deref() == Some("window_mean"))
        .map(|m| m.id.as_str())
        .collect();
    format!(
        " RECENT MOVEMENT over the last {} days (from {}): the inputs moved {:.2} composite points in \
         total but only {:.2} survived into the net, so {:.0}% of the movement was opposing channels \
         cancelling out — a small change here does NOT mean the components were quiet. Largest riser: \
         {}. Largest faller: {}.{}{}",
        v.window_days,
        since,
        v.gross,
        v.net,
        if v.gross > 0.0 {
            100.0 * (1.0 - (v.net.abs() / v.gross))
        } else {
            0.0
        },
        rise,
        fall,
        if averaged.is_empty() {
            String::new()
        } else {
            format!(
                " {} channel(s) score a SINGLE session ({}); for those, both ends are the mean of a \
                 {}-day window rather than one day's reading, because two session readings \
                 subtracted are two noise draws and not a trend.",
                averaged.len(),
                averaged.join(", "),
                v.window_days
            )
        },
        if v.absent.is_empty() {
            String::new()
        } else {
            format!(
                " {} indicator(s) could not be compared over this window — no reading at the start, \
                 or a single-session channel with no matching prior window — and are excluded from \
                 this movement rather than counted as unchanged.",
                v.absent.len()
            )
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provenance;
    fn cfg() -> Config {
        Config::load(std::path::Path::new("config/indicators.toml"))
            .unwrap_or_else(|_| panic!("shipped config must load"))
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
                detail: "d".into(),
                provenance: Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: "2026-09-16".into(),
                    retrieved_at: "2026-09-16T00:00:00Z".into(),
                },
            },
            contribution: None,
            group: None,
        }
    }

    fn unavailable(id: &str, weight: f64) -> IndicatorReading {
        IndicatorReading {
            id: id.into(),
            label: id.into(),
            weight,
            rationale: String::new(),
            reading: Reading::Unavailable {
                reason: "down".into(),
            },
            contribution: None,
            group: None,
        }
    }

    #[test]
    fn no_score_does_not_become_zero_with_a_headline_claim() {
        let c = cfg();
        let obs = Observations::default();
        let r = build(
            vec![
                unavailable("credit_hy", 12.0),
                unavailable("capex_vs_cashflow", 14.0),
            ],
            &obs,
            &c,
            "2026-09-16T00:00:00Z",
        );
        assert_eq!(r.coverage, 0.0);
        assert!(r.headline.contains("NO COMPOSITE PRODUCED"));
    }

    #[test]
    fn credit_outage_raises_an_equity_bias_caveat() {
        let c = cfg();
        let obs = Observations::default();
        let r = build(
            vec![
                scored("valuation_stretch", 14.0, 50.0),
                unavailable("credit_hy", 12.0),
                unavailable("credit_ig", 6.0),
            ],
            &obs,
            &c,
            "2026-09-16T00:00:00Z",
        );
        assert!(
            r.caveats.iter().any(|x| x.contains("EQUITY-PRICE BIAS")),
            "must disclose that the reading leans on equity data: {:?}",
            r.caveats
        );
    }

    #[test]
    fn imperfect_coverage_raises_comparability_warning() {
        let c = cfg();
        let obs = Observations::default();
        let r = build(
            vec![
                scored("valuation_stretch", 14.0, 50.0),
                unavailable("credit_hy", 12.0),
            ],
            &obs,
            &c,
            "2026-09-16T00:00:00Z",
        );
        assert!(r.caveats.iter().any(|x| x.contains("COMPARABILITY")));
    }

    #[test]
    fn report_is_deterministic_for_identical_inputs() {
        let c = cfg();
        let obs = Observations::default();
        let mk = || {
            vec![
                scored("valuation_stretch", 14.0, 55.0),
                scored("concentration", 12.0, 30.0),
            ]
        };
        let a = build(mk(), &obs, &c, "2026-09-16T00:00:00Z");
        let b = build(mk(), &obs, &c, "2026-09-16T00:00:00Z");
        assert_eq!(
            crate::report::json::to_json(&a, false),
            crate::report::json::to_json(&b, false)
        );
    }

    #[test]
    fn html_renders_without_external_resources() {
        let c = cfg();
        let obs = Observations::default();
        let r = build(
            vec![scored("valuation_stretch", 14.0, 42.0)],
            &obs,
            &c,
            "2026-09-16T00:00:00Z",
        );
        let h = crate::report::html::render(&r);
        assert!(h.starts_with("<!DOCTYPE html>"));
        assert!(!h.contains("<script"), "must not require JavaScript");

        // Absence of external RESOURCE LOADING is the real requirement: the file
        // must render with no network access. Provenance citations are plain
        // text and are explicitly allowed — asserting on "https://" would both
        // forbid the citations and, worse, pass vacuously whenever a fixture
        // happened to carry an empty endpoint.
        assert!(
            !h.contains("src=\"http") && !h.contains("href=\"http"),
            "must not load external resources"
        );
        assert!(
            !h.contains("@import"),
            "must not import external stylesheets"
        );
        assert!(
            !h.contains("rel=\"stylesheet\""),
            "must not link an external stylesheet"
        );
    }

    #[test]
    fn html_states_that_the_analog_window_is_not_a_probability() {
        // Timing is the most misusable output in the tool, so the VISIBLE page
        // must carry the disclaimer in plain words — matching the JSON's
        // is_probability:false rather than relying on a soft caveat.
        let c = cfg();
        let obs = Observations::default();
        let mut reading = scored("valuation_stretch", 14.0, 42.0);
        if let Reading::Scored { provenance, .. } = &mut reading.reading {
            provenance.endpoint = "t".into();
        }
        let r = build(vec![reading], &obs, &c, "2026-09-16T00:00:00Z");
        let h = crate::report::html::render(&r);
        if r.analog.range_months.is_some() {
            assert!(
                h.contains("not a probability"),
                "a rendered time range must be labelled as not a probability"
            );
            assert!(
                h.contains("not a prediction"),
                "a rendered time range must be labelled as not a prediction"
            );
        }
    }

    #[test]
    fn html_allows_provenance_citations_but_never_loads_them() {
        // Regression guard for the above: a report WITH a real http endpoint in
        // its provenance must still render, and must still not load anything.
        let c = cfg();
        let obs = Observations::default();
        let mut reading = scored("valuation_stretch", 14.0, 42.0);
        if let Reading::Scored { provenance, .. } = &mut reading.reading {
            provenance.endpoint =
                "https://query1.finance.yahoo.com/v8/finance/chart/%5EGSPC".into();
        }
        let r = build(vec![reading], &obs, &c, "2026-09-16T00:00:00Z");
        let h = crate::report::html::render(&r);
        assert!(
            h.contains("query1.finance.yahoo.com"),
            "the citation must appear so the number is traceable"
        );
        assert!(
            !h.contains("src=\"http") && !h.contains("href=\"http"),
            "a citation must never become a resource load"
        );
    }

    #[test]
    fn the_rendered_report_actually_ships_working_css() {
        // A DEFECT THIS SUITE COULD NOT SEE. The report stylesheet was extracted into `REPORT_CSS`
        // and the renderer was bound to that CONSTANT rather than to `style_block()`, which
        // resolves the format escapes. The page shipped 103 `{{` sequences inside its <style>
        // block, which makes EVERY rule in it invalid — no background, no card border, no
        // max-width, no fixed table layout. It rendered as unstyled browser default and all 282
        // tests passed, because every CSS test called `style_block()` directly and so exercised the
        // resolver while the RENDERER bound the raw escaped string. The two were never compared.
        //
        // The check is therefore on the RENDERED output, which is the only thing that matters.
        let c = cfg();
        let obs = Observations::default();
        let r = build(
            vec![scored("valuation_stretch", 14.0, 42.0)],
            &obs,
            &c,
            "2026-09-16T00:00:00Z",
        );
        let h = crate::report::html::render(&r);
        let start = h
            .find("<style>")
            .expect("the report must carry a stylesheet");
        let end = h[start..]
            .find("</style>")
            .map(|e| start + e)
            .expect("the stylesheet must be closed");
        let css = &h[start..end];

        assert!(
            !css.contains("{{") && !css.contains("}}"),
            "the rendered stylesheet contains un-resolved format escapes, so the browser discards \
             EVERY rule in it and the page renders unstyled. The renderer must interpolate \
             `style_block()`, not the escaped `REPORT_CSS` constant."
        );
        // And it must carry the rules the report depends on, so an empty-but-unbroken sheet fails too.
        for rule in [".card {", "table.ind { table-layout:fixed; }", ".prov {"] {
            assert!(
                css.contains(rule),
                "the rendered stylesheet is missing {:?} — the page would lose that styling",
                rule
            );
        }
    }

    #[test]
    fn no_visible_colour_is_hardcoded_inline_where_a_media_query_cannot_reach_it() {
        // THE ROOT CAUSE OF THE DARK-MODE FAILURES, made mechanical.
        //
        // The report declares `color-scheme: light dark`, so with a dark OS preference the page
        // background goes dark. An INLINE `style="color:#6b6b6b"` beats any class rule, so a
        // `@media (prefers-color-scheme: dark)` block cannot override it — the text stayed
        // light-mode grey on a dark card. MEASURED on the live DOM with dark mode applied: 23
        // elements below the 4.5:1 floor, two of them at ~1.18:1 (light text on a light callout
        // box) which is simply unreadable.
        //
        // Colours therefore live in the stylesheet as classes (.mut, .mut2, .warnnote, .driftnote)
        // where the dark block can reach them. This asserts that invariant, because the failure is
        // invisible in light mode — which is how it shipped twice.
        let c = cfg();
        let obs = Observations::default();
        let r = build(
            vec![scored("valuation_stretch", 14.0, 42.0)],
            &obs,
            &c,
            "2026-09-16T00:00:00Z",
        );
        let h = crate::report::html::render(&r);

        for (needle, what) in [
            ("color:#", "a text colour"),
            ("background:#", "a background colour"),
            ("color: #", "a text colour"),
            ("background: #", "a background colour"),
        ] {
            for (i, _) in h.match_indices(needle) {
                // Only inline declarations matter: inside a style="..." attribute.
                let before = &h[..i];
                let in_attr = before.rfind("style=\"").map(|a| {
                    // no closing quote between the attribute start and here
                    !before[a + 7..].contains('"')
                });
                let in_attr_s = before
                    .rfind("style='")
                    .map(|a| !before[a + 7..].contains('\''));
                if in_attr != Some(true) && in_attr_s != Some(true) {
                    continue;
                }
                // EXEMPT: a rule that sets BOTH its own text colour and its own background is
                // SELF-CONTAINED, so neither colour is inherited from the scheme and dark mode
                // cannot break it. The phase pill is exactly this case (e.g. #3a2100 on #f9a825 =
                // 7.6:1), and its pair is already asserted by
                // `every_phase_pill_meets_the_contrast_threshold`. Only an inline colour that
                // relies on the ambient background is a defect.
                let attr_end = h[i..]
                    .find('"')
                    .or_else(|| h[i..].find('\''))
                    .map(|e| i + e)
                    .unwrap_or(h.len());
                let attr_start = before
                    .rfind("style=\"")
                    .or_else(|| before.rfind("style='"))
                    .map(|a| a + 7)
                    .unwrap_or(i);
                let attr = &h[attr_start..attr_end];
                let sets_own_bg = attr.contains("background:#") || attr.contains("background: #");
                let sets_own_color = attr.contains("color:#") || attr.contains("color: #");
                if sets_own_bg && sets_own_color {
                    continue;
                }
                assert!(
                    false,
                    "the report hardcodes {} inline ({} ...). An inline style wins over a class \
                     rule, so the dark-mode media query CANNOT override it and the result is \
                     unreadable text in one of the two colour schemes. Put it in the stylesheet \
                     as a class instead (see .mut / .mut2 / .warnnote / .driftnote).",
                    what,
                    &h[i.saturating_sub(40)..(i + 30).min(h.len())]
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // The two headline clauses
    // -----------------------------------------------------------------------

    fn sub(key: &str, score: f64, weight: f64) -> crate::score::SubScore {
        crate::score::SubScore {
            key: key.into(),
            score: Some(score),
            weight,
            available_weight: weight,
            measured: 5,
            total: 5,
            coverage: 1.0,
        }
    }

    #[test]
    fn the_split_note_names_the_warning_and_the_confirmation_separately() {
        // THE MISREADING THIS PREVENTS. "40.5/100" alone reads as "the system is 40% stressed".
        // It is actually the average of a 54.3 precondition and a 25.2 realisation, so the calm
        // leg drags the number ~14 points below the fragility it is averaged against.
        let subs = vec![sub("pricing", 25.2, 70.0), sub("strain", 54.3, 64.0)];
        let n = question_split_note(&subs);

        assert!(n.contains("PRECONDITION"), "{n}");
        assert!(n.contains("REALISATION"), "{n}");
        assert!(
            n.contains("54.3") && n.contains("25.2"),
            "BOTH endpoints must be named, or the reader still cannot see the blend: {n}"
        );
        assert!(
            n.contains("WARNING") && n.contains("CONFIRMATION"),
            "the note must say which to read as the warning: {n}"
        );
    }

    #[test]
    fn the_split_note_is_silent_rather_than_wrong_when_a_group_is_missing() {
        // A group can be absent when its sources are all down. Inventing a figure would be
        // worse than saying nothing, so the clause must vanish.
        assert_eq!(question_split_note(&[]), "");
        assert_eq!(question_split_note(&[sub("strain", 54.3, 64.0)]), "");
    }

    #[test]
    fn the_freshness_note_states_the_live_share_the_oldest_date_and_the_count() {
        let f = crate::history::Freshness {
            live_indicators: 10,
            frozen_indicators: 14,
            live_weight: 83.0,
            frozen_weight: 100.0,
            total_weight: 183.0,
            window_days: 7,
            newest_change: Some("2026-10-15".into()),
            oldest_change: Some("2026-09-17".into()),
            oldest_change_days: Some(29),
            frozen_ids: vec!["backlog_quality".into()],
        };
        let n = freshness_note(Some(&f));

        assert!(n.contains("FRESHNESS"), "{n}");
        assert!(n.contains("45%"), "the live share must be stated: {n}");
        assert!(
            n.contains("2026-09-17"),
            "the date the frozen part last moved must be named: {n}"
        );
        assert!(
            n.contains("14 of 24"),
            "the COUNT of frozen inputs must be named, not only their weight: {n}"
        );
        assert!(
            n.contains("does NOT mean"),
            "the clause must kill the 'flat = stable' inference explicitly: {n}"
        );
    }

    #[test]
    fn the_freshness_note_is_silent_without_history() {
        // No archive means no comparison, so there is no freshness to claim.
        assert_eq!(freshness_note(None), "");
    }
}
