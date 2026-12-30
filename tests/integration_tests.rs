//! Integration tests.
//!
//! Two classes:
//!   * OFFLINE tests that must always pass — they exercise the honesty
//!     contract using fixtures and never touch the network.
//!   * LIVE tests that hit real Yahoo/EDGAR and are skipped with a clear
//!     message when the network is unavailable. They never assert a specific
//!     market value, because that would make the suite fail whenever the market
//!     moves — they assert shape and internal consistency instead.

use bubble_watch::config::Config;
use bubble_watch::http::Fetcher;
use bubble_watch::indicators::{self, Ctx};
use bubble_watch::model::{Observations, Reading};
use std::path::PathBuf;

fn cfg() -> Config {
    Config::load(std::path::Path::new("config/indicators.toml")).expect("shipped config must load")
}

fn fixture_dir() -> PathBuf {
    PathBuf::from("tests/fixtures")
}

/// Build an Observations from committed fixture files. Lets the whole scoring
/// path be tested deterministically with no network at all.
fn fixture_obs() -> Option<Observations> {
    let dir = fixture_dir();
    let path = dir.join("observations.json");
    if !path.exists() {
        return None;
    }
    let text = std::fs::read_to_string(&path).expect("the fixture exists but cannot be read");
    // A FIXTURE THAT EXISTS BUT DOES NOT PARSE MUST FAIL, NOT SKIP.
    //
    // Measured 2026-11-11: an unparseable `observations.json` (it predates a field that lacks
    // `#[serde(default)]`) made this return None, so TEN integration tests printed "SKIP: fixtures
    // absent" and passed for weeks. A guard that cannot fail is worse than no guard: it reports green
    // while the regression it exists for walks past. Absent is a legitimate skip; present-and-broken is
    // a defect and is reported as one.
    match serde_json::from_str::<Observations>(&text) {
        Ok(o) => Some(o),
        Err(e) => panic!(
            "tests/fixtures/observations.json EXISTS but does not parse as Observations: {e}. \
             Ten tests silently skipped on this for weeks. Regenerate the fixture or fix the field; \
             do not restore the silent skip."
        ),
    }
}

#[test]
fn offline_fixture_run_produces_an_auditable_report() {
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: tests/fixtures/observations.json not present");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-16T00:00:00Z");

    // The composite must be reconstructable from the reported contributions.
    let sum: f64 = r.indicators.iter().filter_map(|i| i.contribution).sum();
    assert!(
        (sum - r.composite).abs() < 1e-6,
        "contributions ({}) must sum to the composite ({})",
        sum,
        r.composite
    );

    // Coverage must be internally consistent with the available weights.
    assert!((0.0..=1.0).contains(&r.coverage));
    assert!(r.data_quality.available_weight <= r.data_quality.total_weight);

    // Every scored reading must carry provenance with a non-empty source.
    for i in &r.indicators {
        if let Reading::Scored { provenance, .. } = &i.reading {
            assert!(!provenance.source.is_empty(), "{} lacks a source", i.id);
            assert!(
                !provenance.endpoint.is_empty(),
                "{} lacks an endpoint",
                i.id
            );
        }
    }
}

#[test]
fn report_is_reproducible_from_the_same_fixture() {
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let mk = || {
        let ctx = Ctx { obs: &obs, cfg: &c };
        let readings = indicators::evaluate_all(&ctx);
        bubble_watch::report::build(readings, &obs, &c, "2026-09-16T00:00:00Z")
    };
    let a = bubble_watch::report::json::to_json(&mk(), false);
    let b = bubble_watch::report::json::to_json(&mk(), false);
    assert_eq!(a, b, "identical inputs must produce byte-identical output");
}

#[test]
fn offline_mode_scores_only_fixture_backed_indicators() {
    // With an empty cache and offline set, every source must report a failure
    // and no indicator may produce a score.
    let tmp = std::env::temp_dir().join("bw-offline-test-cache");
    let _ = std::fs::remove_dir_all(&tmp);
    let f = Fetcher::new(true, Some(tmp.clone()));
    let obs = bubble_watch::sources::fetch_all(&f, true);
    assert!(obs.yahoo.is_empty(), "offline must not invent yahoo data");
    assert!(obs.edgar.is_empty(), "offline must not invent edgar data");

    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-16T00:00:00Z");

    // COVERAGE IS NOT ZERO, AND THAT IS CORRECT. Two indicators (`frontier_premium` and
    // `circularity`) read COMMITTED data rather than the network, so they legitimately score
    // with every source offline. Committed data with recorded provenance is source data, not
    // fabricated data — the distinction this test protects is between REAL data and INVENTED
    // data, not between online and offline.
    //
    // THE BOUND IS COMPUTED, NOT HARDCODED. It was a literal 0.10, which went stale the moment
    // circularity's weight was raised from 6 to 12 — the behaviour was correct and the constant
    // was not. Deriving it from the fixture-backed weights means the test keeps asserting the
    // real property ("offline coverage equals exactly the fixture-backed share") instead of
    // breaking whenever a weight changes for unrelated reasons.
    let total_weight = c.total_weight();
    let fixture_weight: f64 = r
        .indicators
        .iter()
        .filter(|i| matches!(i.id.as_str(), "frontier_premium" | "circularity"))
        .map(|i| i.weight)
        .sum();
    let expected_ceiling = fixture_weight / total_weight;
    assert!(
        r.coverage <= expected_ceiling + 1e-9,
        "offline coverage {:.3} exceeded the fixture-backed share {:.3} — something \
         network-backed scored with the network off",
        r.coverage,
        expected_ceiling
    );
    assert!(
        r.coverage > 0.0,
        "fixture-backed indicators should still score offline"
    );
    for i in &r.indicators {
        // FIXTURE-BACKED indicators legitimately score offline, because their input is
        // committed with recorded provenance rather than fetched. The distinction this test
        // protects is REAL versus INVENTED data, not online versus offline.
        //
        //   frontier_premium — reads tests/fixtures/arena_frontier_gap.json (LMArena parquet
        //                      extracted once, because the source is 56MB of parquet);
        //   circularity      — reads src/circular_rubric.rs, whose every entry carries a
        //                      citation to a filing that was actually read. It performs no
        //                      fetch, so there is nothing for offline mode to disable.
        let fixture_backed = matches!(i.id.as_str(), "frontier_premium" | "circularity");
        if !fixture_backed && i.reading.is_available() {
            panic!(
                "indicator '{}' produced a score with all sources offline — that would be \
                 fabricated data",
                i.id
            );
        }
    }
    // And the claim is still reported honestly rather than as a confident number.
    assert!(
        r.confidence == "low",
        "a low-coverage composite must not claim better than low confidence, got {}",
        r.confidence
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn every_unavailable_weight_is_documented_in_caveats_or_quality() {
    let c = cfg();
    let obs = Observations::default();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-16T00:00:00Z");

    for i in &r.indicators {
        if let Reading::Unavailable { .. } = &i.reading {
            assert!(
                r.data_quality.unavailable.iter().any(|u| u.id == i.id),
                "unavailable indicator {} must appear in data_quality.unavailable",
                i.id
            );
        }
    }
}

#[test]
fn the_proxy_disclosure_matches_what_is_actually_a_proxy() {
    // Regression guard: the caveat used to claim issuance "uses reported share
    // counts". When issuance was rebuilt on cash-flow data, that sentence became
    // false — a report that misdescribes its own method is worse than no caveat.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-17T12:00:00Z");
    let proxies = r
        .caveats
        .iter()
        .find(|x| x.contains("PROXIES IN USE"))
        .expect("a proxy disclosure must exist");
    assert!(
        !proxies.contains("issuance uses reported share counts"),
        "issuance is no longer share-count based; the disclosure must say so: {}",
        proxies
    );
    assert!(
        proxies.contains("cash flows"),
        "the disclosure must describe the current method: {}",
        proxies
    );
}

#[test]
fn the_report_states_its_own_methodology_version() {
    // The archive refuses to compare across a methodology change, so the report
    // must say which version produced it — otherwise a reader comparing two
    // saved reports by hand has no way to know they are incomparable.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-17T12:00:00Z");
    let m = r
        .caveats
        .iter()
        .find(|x| x.contains("METHODOLOGY VERSION"))
        .unwrap_or_else(|| panic!("must disclose its methodology: {:?}", r.caveats));
    assert!(
        m.contains(&c.meta.schema_version),
        "must name the actual version {}: {}",
        c.meta.schema_version,
        m
    );
}

#[test]
fn the_report_discloses_the_concentration_breadth_double_counting() {
    // Regression guard. These two indicators are algebraically the same quantity
    // (equal-weight vs cap-weight) at measured r = -0.70 to -0.93. They were once
    // carried at 22 combined weight as though they were two independent
    // confirmations, which overstates how much evidence the composite actually
    // aggregates. If the caveat or the reduced weight is ever removed, this fails.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-17T12:00:00Z");

    assert!(
        r.caveats.iter().any(|x| x.contains("NOT INDEPENDENT")),
        "the correlation between concentration and breadth must be disclosed: {:?}",
        r.caveats
    );

    // The combined weight must stay at roughly one indicator's worth, not two.
    let conc = c
        .indicator("concentration")
        .expect("concentration configured")
        .weight;
    let brd = c.indicator("breadth").expect("breadth configured").weight;
    assert!(
        conc + brd <= 12.0,
        "combined weight {} is too high for a pair with up to 86% shared variance",
        conc + brd
    );
}

#[test]
fn a_missing_explosiveness_test_is_disclosed_not_silent() {
    // Regression guard. GSADF depends on a long price history that Yahoo
    // rate-limits intermittently. If that fetch fails the test simply returns
    // nothing, and without this disclosure a reader would see no result and infer
    // agreement with the composite rather than ABSENCE of a second opinion.
    let c = cfg();
    let obs = Observations::default(); // no price series at all
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-17T12:00:00Z");

    assert!(r.explosiveness.is_none(), "no series means no test");
    assert!(
        r.caveats
            .iter()
            .any(|x| x.contains("EXPLOSIVENESS TEST") && x.contains("DID NOT RUN")),
        "a missing second method must be stated: {:?}",
        r.caveats
    );
}

#[test]
fn every_scored_value_is_commensurate_with_its_own_unit() {
    // A VALUE AND A UNIT THAT DISAGREE ABOUT SCALE IS A SILENT MISREADING WAITING TO HAPPEN.
    //
    // `circularity` shipped with `unit = "pct of the expressible rubric scale"` while `value`
    // carried the raw point total (230) — a number in POINTS labelled as a PERCENTAGE. Nothing
    // failed, because both fields are free-form; the report simply stated two things that
    // cannot both be true, and a consuming script would have taken it at face value.
    //
    // This asserts the property that was violated, for EVERY scored indicator: where a unit
    // claims a percentage, the value must actually lie on a percentage scale.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixture absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-20T00:00:00Z");

    for i in &r.indicators {
        if !i.reading.is_available() {
            continue;
        }
        let (Some(v), Some(u)) = (i.reading.value(), i.reading.unit()) else {
            continue;
        };
        let unit_l = u.to_lowercase();
        let claims_pct = unit_l.contains("pct")
            || unit_l.contains("percent")
            || unit_l.trim_start().starts_with('%');
        if !claims_pct {
            continue;
        }
        // A UNIT CAN DESCRIBE A LEVEL OR A CHANGE, AND ONLY LEVELS ARE BOUNDED 0-100.
        // `breadth` legitimately reports -2.67 "pct" — the percentage CHANGE in the
        // equal-weight/cap-weight ratio, which is signed and can exceed 100 in principle. So
        // the assertion distinguishes the two: a bounded share must lie within 0-100, while a
        // signed change must simply NOT be a raw point total masquerading as a percentage.
        let is_change = unit_l.contains("change")
            || unit_l.contains("spread")
            || unit_l.contains("gap")
            || unit_l.contains("deviation")
            || unit_l.contains("vs ")
            || unit_l.contains("minus");
        if is_change {
            // A change is unbounded in sign but should still be of plausible magnitude: a
            // figure in the thousands would indicate points being passed off as percent.
            assert!(
                v.abs() <= 1000.0,
                "indicator '{}' has unit {:?} (a change) but value {} — that magnitude suggests \
                 the value is not on the scale the unit claims",
                i.id,
                u,
                v
            );
        } else {
            assert!(
                (0.0..=100.0).contains(&v),
                "indicator '{}' has unit {:?} but value {} — a bounded share must lie within \
                 0-100, so either the unit or the value is describing the wrong quantity",
                i.id,
                u,
                v
            );
        }
    }
}

#[test]
fn the_rendered_report_states_no_impossible_figure() {
    // FOUND ON THE LIVE SITE, NOT BY A TEST: the served dashboard said
    //
    //   "Rubric total 504 of a present ceiling of 58 — 869% of the expressible scale"
    //
    // 869% OF A SCALE CANNOT EXIST, and it was on the user-facing artifact. The cause was detail
    // text written for an older model still dividing by a ceiling the code no longer used.
    //
    // Nothing caught it because no test read the RENDERED TEXT — the CLI's short output does not
    // print indicator details, so the defect existed only in the HTML. This closes that gap for
    // the whole report rather than for this one indicator: any percentage in a rendered detail
    // must be between 0 and 100, and any "N/M" share must not have N greater than M.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixture absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-20T00:00:00Z");
    let html = bubble_watch::report::html::render(&r);

    // Strip tags so we read what a person reads.
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for ch in html.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                text.push(' ');
            }
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }

    // 1. Every percentage must be 0-100. The only legitimate >100 sequence would be inside a
    //    larger number written without a space, which the boundary check below excludes.
    let bytes: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == '%' {
            // walk back over the digits
            let mut j = i;
            while j > 0 && (bytes[j - 1].is_ascii_digit() || bytes[j - 1] == '.') {
                j -= 1;
            }
            let num: String = bytes[j..i].iter().collect();
            let starts_number = j == 0 || !bytes[j - 1].is_ascii_alphanumeric();
            if starts_number {
                if let Ok(v) = num.parse::<f64>() {
                    // A PERCENTAGE CAN BE A SHARE OR A RATE, AND ONLY SHARES ARE BOUNDED 0-100.
                    // This assertion failed on its first run against "up 359%" — Oracle's RPO
                    // growth, which legitimately exceeds 100% because it is a MULTIPLE. The test
                    // was wrong; the report was right.
                    // CHAR-INDEXED lookback, not bytes. `j` and `i` index a Vec<char> while the
                    // text contains em-dashes and curly quotes, so slicing the String by those
                    // indices mis-measures the context — which is exactly why the first fix
                    // looked at the wrong window and still failed.
                    let lo = j.saturating_sub(140);
                    let before: String = bytes[lo..j].iter().collect::<String>().to_lowercase();
                    let is_rate = [
                        "up ", "down ", "growth", "increase", "decrease", "change", "yoy",
                        "higher", "lower", "surge", "rise", "fall", "expand",
                    ]
                    .iter()
                    .any(|k| before.contains(k));
                    if !is_rate {
                        assert!(
                        (0.0..=100.0).contains(&v),
                        "the rendered report states {}% with no rate context, and a bare percentage cannot exceed 100 as a share of anything. Context: {:?}",
                        v,
                        &bytes[j.saturating_sub(140)..(i + 1).min(bytes.len())]
                            .iter()
                            .collect::<String>()
                    );
                    }
                }
            }
            i += 1;
        } else {
            i += 1;
        }
    }

    // 2. No "N of M" claim may have N greater than M — the same impossibility in another shape.
    //    This is what would have caught "504 of a present ceiling of 58" directly.
    let words: Vec<&str> = text.split_whitespace().collect();
    for w in words.windows(4) {
        if w[1].parse::<f64>().is_ok() && w[2] == "of" && w[3].parse::<f64>().is_ok() {
            let a: f64 = w[1].parse().unwrap();
            let b: f64 = w[3].parse().unwrap();
            assert!(
                a <= b || b == 0.0,
                "the rendered report claims {} of {} — the first cannot exceed the second. \
                 Context: {:?}",
                a,
                b,
                w.join(" ")
            );
        }
    }
}

#[test]
fn the_rendered_report_carries_its_own_drift_caveats() {
    // THE GAP THAT LET "869%" REACH THE LIVE SITE. Indicator detail text was never asserted by any
    // test, so a nonsense percentage shipped to the dashboard and sat there. The drift caveats are
    // the same shape: correct in the source, verified by hand once, and unguarded afterwards — so a
    // future edit could silently drop the block and the site would show a climbing history with
    // nothing beside it again.
    //
    // This asserts the three admissions reach the RENDERED HTML, not the source. It needs an
    // archive to attribute, so it builds one: a two-epoch archive whose second epoch crosses the
    // phase threshold, which is exactly the case that produces the phase caveat.
    use std::collections::BTreeMap;
    let mk = |date: &str, composite: f64, method: &str| bubble_watch::model::TrendPoint {
        date: date.into(),
        generated_at: format!("{}T12:00:00Z", date),
        composite,
        coverage: 1.0,
        phase: "early".into(),
        methodology_version: method.into(),
        stresses: BTreeMap::new(),
        sub_scores: Default::default(),
    };
    // 31.2 at 1.3 (early) -> 35.3 at 1.4 (mid): a model boundary that crosses a phase band.
    let archive = vec![mk("2026-09-01", 31.2, "1.3"), mk("2026-09-02", 35.3, "1.4")];

    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixture absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-09-03T00:00:00Z",
        &archive,
        false,
        true,
    );
    let html = bubble_watch::report::html::render(&r);

    for needle in [
        "MODEL changing, not the market",
        "DIFFERENT INSTRUMENTS",
        "PHASE LABEL and the TIMING OVERLAY",
        "The window halved without the market moving",
    ] {
        assert!(
            html.contains(needle),
            "the rendered report must carry the caveat {:?}. If this block was reworded, update \
             the assertion — but do NOT drop it: its absence is how a reader gets a climbing \
             history with no attribution.",
            needle
        );
    }
    // And the attribution must be present as data, not only as prose.
    assert!(r.drift.is_some(), "the report must carry an attribution");
}

/// A weight named inside a channel's own prose must BE the weight it carries.
///
/// THE DEFECT THIS GUARDS: `leveraged_builder_stress`'s shipped detail said "SCORED AT WEIGHT 6.0"
/// while its `weight` field read 3.0 — the config moved and the prose did not. It is the 545/547 drift
/// inside a string that ships to the reader in the JSON report, one key away from the number it
/// contradicts. The first version of this test read `IndicatorCfg::rationale` and found ZERO claims,
/// because the binding sentence is generated in code (`src/indicators/fundamentals.rs`) and lands in
/// `reading.detail`, not in the config file: the guard was looking in the field that cannot drift.
///
/// SCOPE, deliberately narrow: only the BINDING form "SCORED AT WEIGHT <n>" is asserted — the sentence
/// that claims THIS channel's own weight. Rationales discuss other channels' weights constantly
/// ("carried at weight 16", "retired to weight 0"), and a guard that read every "weight <num>" would
/// red on true prose and be edited rather than obeyed.
#[test]
fn a_weight_named_in_a_channels_own_prose_is_the_weight_it_carries() {
    let cfg = cfg();
    let cache = std::path::PathBuf::from("data/cache");
    assert!(cache.is_dir(), "the offline cache is required for this test");
    let (r, _) = bubble_watch::pipeline(&cfg, true, Some(cache));

    let mut checked = 0usize;
    let mut drift = Vec::new();
    for ind in &r.indicators {
        let mut texts: Vec<&str> = vec![ind.rationale.as_str()];
        if let bubble_watch::model::Reading::Scored { detail, .. } = &ind.reading {
            texts.push(detail.as_str());
        }
        for text in texts {
            let low = text.to_lowercase();
            let mut from = 0usize;
            while let Some(at) = low[from..].find("scored at weight") {
                let start = from + at + "scored at weight".len();
                let num: String = text[start..]
                    .chars()
                    .skip_while(|ch| ch.is_whitespace())
                    .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
                    .collect();
                if let Ok(stated) = num.trim_end_matches('.').parse::<f64>() {
                    checked += 1;
                    if (stated - ind.weight).abs() > 1e-9 {
                        drift.push(format!(
                            "{}: prose says SCORED AT WEIGHT {stated}, weight field is {}",
                            ind.id, ind.weight
                        ));
                    }
                }
                from = start;
            }
        }
    }
    assert!(
        checked >= 2,
        "the guard found only {checked} binding weight claim(s) across {} readings — the phrasing \
         changed and the guard is now asserting nothing; fix the marker, not the count",
        r.indicators.len()
    );
    assert!(
        drift.is_empty(),
        "weight prose drifted from the weight field:\n  {}",
        drift.join("\n  ")
    );
}

/// A 403 is not a credential fault, and the sentence a person acts on must not say it is.
///
/// THE DEFECT THIS GUARDS: the exit message matched `403` and reported "refused for want of a
/// CREDENTIAL". From 2026-12-18 EIA's edge answered 403 to a PUBLIC .xlsx — no key is sent to that
/// URL — while the shipped `failures[]` quoted the server: "Access Denied". Twelve days of a
/// misdiagnosis that pointed at an API key that does not exist.
#[test]
fn a_403_is_access_blocked_not_a_credential_fault() {
    use bubble_watch::model::failure_kind;
    // The real reasons, verbatim from out/ai-bubble-watch-2026-12-29.json and the live probe.
    assert_eq!(
        failure_kind(
            "no EIA-860M workbook found in the newest 4 months. … request rejected: HTTP 403 — \
             <HTML><HEAD><TITLE>Access Denied</TITLE>"
        ),
        "access-blocked",
        "a 403 on a public file is the server refusing the REQUEST, not the credentials"
    );
    assert_eq!(
        failure_kind("request rejected: HTTP 401 — {\"detail\":\"Authentication credentials were not provided.\"}"),
        "credential"
    );
    assert_eq!(failure_kind("request rejected: HTTP 429 — too many requests"), "rate-limited");
    assert_eq!(failure_kind("no EIA-860M workbook found in the newest 4 months."), "unavailable");
    // And the class that fails the unit is ONLY the credential one: the unit's SuccessExitStatus
    // lists 7 (published degraded), so a 403 or a 429 does not leave a unit in `failed` state beside
    // a good artifact — which is what happened every day from 12-18 and made is-failed meaningless.
    let unit = std::fs::read_to_string("deploy/bubble-watch-refresh.service")
        .expect("the refresh unit must be in the repo");
    assert!(
        unit.lines().any(|l| l.trim() == "SuccessExitStatus=7"),
        "exit 7 (published degraded) must be a SUCCESS for the unit: the pair is on disk and the \
         gap is in failures[]. Without this the unit fails daily beside a good artifact."
    );
    assert!(
        !unit.contains("SuccessExitStatus=6"),
        "exit 6 (credential refusal) must still fail the unit — a missing credential does not clear \
         by itself"
    );
}

#[test]
fn the_docs_do_not_contradict_the_build() {
    // DOCS THAT STATE NUMBERS DRIFT THE MOMENT THOSE NUMBERS CHANGE, AND NOTHING FAILS WHEN THEY DO.
    // This has now happened twice on this project — README claimed 234 tests and weight 146, then
    // 263 and twelve entries, after the build had moved past both. Each time the stale figure was
    // in a PUBLIC document describing the model's own weights, which is the worst place for it.
    //
    // The test reads what the docs CLAIM and compares against what the build IS, for the facts
    // that change most often: the test count is excluded (it changes on every test added, which
    // would make this test self-defeating), but the WEIGHT TOTAL and the VERIFIED EDGE COUNT are
    // both asserted, because those are substantive model facts a reader would rely on.
    use std::fs;
    let readme = fs::read_to_string("README.md").expect("README.md must exist");
    let spec = fs::read_to_string("SPEC.md").expect("SPEC.md must exist");

    // The rubric's entry count must match what SPEC claims.
    let n_entries = bubble_watch::circular_rubric::VERIFIED.len();
    // Extended past fifteen: the list ran out and the test reported "many verified" rather than
    // failing usefully, which is a poor failure mode for a check whose whole purpose is to state
    // a count. Sized generously so adding entries does not immediately exhaust it again.
    let words = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
        "twenty-one",
        "twenty-two",
        "twenty-three",
        "twenty-four",
        "twenty-five",
        "twenty-six",
        "twenty-seven",
        "twenty-eight",
        "twenty-nine",
        "thirty",
    ];
    let word = words.get(n_entries).copied().unwrap_or("many");
    let claimed = format!("{} verified", word);
    // Case-insensitive: the docs write "Thirteen verified" at the start of a sentence and
    // "thirteen" mid-sentence. Demanding one casing would break on a copy-edit that changed
    // nothing substantive, which is the kind of brittle assertion that trains people to edit
    // tests instead of reading failures.
    assert!(
        spec.to_lowercase().contains(&claimed),
        "SPEC must describe the verified edge count correctly: expected the phrase {:?} for {} \
         entries. If the count changed, update SPEC (and README's table).",
        claimed,
        n_entries
    );

    // The weight total must match what README claims.
    let c = cfg();
    let total = c.total_weight();
    assert!(
        readme.contains(&format!("Weight totals {}", total)),
        "README must state the real weight total ({}). Update it if weights changed.",
        total
    );

    // NEITHER DOCUMENT MAY STATE AN AGGREGATE EXPOSURE TOTAL.
    //
    // An earlier revision claimed a combined figure that was written without being derived, and
    // checking it showed no single total is honest: the set mixes dollar figures with percentage
    // shares, restates some commitments, includes third-party capital that sits on OTHER balance
    // sheets, and contains two REFUTATIONS that must contribute nothing. See SPEC 15.8.
    //
    // This asserts the rule survives future edits. It looks for the SHAPE of an aggregate claim —
    // a dollar figure immediately followed by a total-ish phrase — rather than an exact string,
    // so rewording the surrounding prose will not defeat it.
    for (name, doc) in [("README.md", &readme), ("SPEC.md", &spec)] {
        let lower = doc.to_lowercase();
        for phrase in [
            "of disclosed exposure",
            "combined exposure",
            "total exposure",
            "of exposure across",
        ] {
            if let Some(i) = lower.find(phrase) {
                let window = &lower[i.saturating_sub(60)..i];
                assert!(
                    !window.contains('$') || !window.chars().any(|c| c.is_ascii_digit()),
                    "{} appears to state an aggregate exposure total near {:?} — no single total \
                     is honest here (SPEC 15.8). State each figure with its source instead.",
                    name,
                    &doc[i.saturating_sub(60)..(i + phrase.len()).min(doc.len())]
                );
            }
        }
    }

    // THE TEST COUNT MUST MATCH TOO — and it is derivable, so it should be checked rather than
    // asserted by hand. I had been adding the increment mentally across about a dozen commits and
    // drifted SIX tests ahead of reality (claiming 278 when the suite runs 272). The docs test is
    // the right place for this precisely because it is mechanical and I clearly cannot be trusted
    // to do it in my head.
    //
    // THE COUNT IS DERIVED, NOT MAINTAINED BY HAND.
    //
    // This was a hardcoded literal, and the comment beside it claimed "the count is
    // taken from the same run this test belongs to, so it is always current" — which
    // was false. It drifted to 329 while the suite ran 333, so the guard spent that
    // whole time enforcing "docs match 329", passing while the documentation was
    // wrong. A guard whose reference value is itself hand-maintained inherits the
    // exact failure it exists to catch.
    //
    // Counting test attributes across src/ and tests/ reproduces the pass count
    // exactly (313 + 20 = 333, verified), with no ignores and no feature-gated
    // tests to make the two diverge. If either is ever introduced this will need
    // revisiting, which is why the assertion below states the derivation.
    //
    // NOTE: this comment deliberately does NOT spell the attribute out. The first
    // version of it did, twice, and the counter counted ITS OWN PROSE — reporting
    // 335 instead of 333. A self-counting scanner has to avoid containing the
    // token it scans for.
    fn counted_tests() -> usize {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut n = 0usize;
        let mut stack = vec![root.join("src"), root.join("tests")];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in entries.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    if let Ok(body) = std::fs::read_to_string(&p) {
                        // Count only real ATTRIBUTES: the token at the start of a
                        // line (after indentation). A plain substring count is
                        // wrong because this scanner's own source contains the
                        // token inside a string literal, so it counted ITSELF and
                        // reported one more than reality.
                        n += body
                            .lines()
                            .filter(|l| l.trim_start().starts_with("#[test]"))
                            .count();
                    }
                }
            }
        }
        n
    }
    let suite_count = counted_tests();
    assert!(
        suite_count > 0,
        "the derived test count came back zero, so the derivation is broken — this guard \
         would otherwise pass vacuously while checking nothing"
    );
    let claimed = format!("{} tests", suite_count);
    for (name, doc) in [("README.md", &readme), ("SPEC.md", &spec)] {
        let m = format!("{} tests", suite_count);
        assert!(
            doc.contains(&m),
            "{} does not state the current test count ({}). The count is DERIVED from the \
             source, so this is a real drift: update the doc rather than the number here.",
            name,
            claimed
        );
    }

    // And neither document may still call circularity a declared gap.
    for (name, doc) in [("README.md", &readme), ("SPEC.md", &spec)] {
        assert!(
            !doc.contains("`circularity` | 0 |"),
            "{} still lists circularity at weight 0 — it is scored now",
            name
        );
    }

    // THE SAME DRIFT HAPPENS IN THE CONFIG'S OWN PROSE, WHERE NOTHING WAS CHECKING FOR IT.
    //
    // README and SPEC were asserted above. The `rationale` and `anchor_note` strings in
    // config/indicators.toml were NOT — and that prose ships to the reader in the JSON report,
    // describing the model's own weights and counts in the same artifact the numbers appear in.
    // When this assertion was added, the circularity rationale had been stale on TWO counts at
    // once (claiming "roughly 48 real ecosystem edges" against a constant of 47, and "about five
    // have been read" against 23), contradicting the 47/23 printed elsewhere in the SAME file.
    //
    // SCOPE: only the facts that are DERIVABLE from the build are asserted, because that is what
    // can be checked mechanically. Prose about the rubric's judgment stays unwatched by design —
    // a test that pinned every sentence would fail on every copy-edit and train people to edit
    // the test rather than read the failure.
    let c = cfg();
    let circ = c
        .indicator("circularity")
        .expect("circularity must be configured");
    let scanned = bubble_watch::circular_rubric::SCANNED_EDGES;
    let read = bubble_watch::circular_rubric::VERIFIED.len();

    // The scanned-edge count must be the CODE's number, not a remembered one.
    let scanned_word = |n: usize| n.to_string();
    assert!(
        circ.rationale
            .contains(&format!("{} real ecosystem edges", scanned_word(scanned))),
        "the circularity rationale must state the real scanned-edge count ({}). It is derivable \
         from SCANNED_EDGES — state it rather than remembering it.",
        scanned
    );

    // The read count must likewise match VERIFIED.len().
    //
    // EXTRACTION, NOT A SUBSTRING BLACKLIST. A blacklist cannot work here: "five have been read"
    // is a SUBSTRING of "twenty-five have been read", so a naive `!contains("five have been
    // read")` would fail spuriously the moment the set reached 25 entries while the document was
    // perfectly correct. Every "<count> have been read" phrase is therefore located and its
    // preceding token compared against the real count, which also keeps working as the list grows
    // without needing the words to be enumerated here.
    let read_words = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
        "twenty",
        "twenty-one",
        "twenty-two",
        "twenty-three",
        "twenty-four",
        "twenty-five",
        "twenty-six",
        "twenty-seven",
        "twenty-eight",
        "twenty-nine",
        "thirty",
    ];
    let read_word = read_words.get(read).copied().unwrap_or("many");
    let needle = " have been read";
    let mut found = 0usize;
    for (i, _) in circ.rationale.match_indices(needle) {
        // Walk back over the count token: letters and hyphens only, so "twenty-three" is one token
        // and a preceding word like "roughly" is not mistaken for part of it.
        let prefix = &circ.rationale[..i];
        let start = prefix
            .rfind(|ch: char| !(ch.is_ascii_alphabetic() || ch == '-'))
            .map(|j| j + 1)
            .unwrap_or(0);
        let token = prefix[start..].trim();
        // Ignore the words that legitimately precede the phrase without being a count.
        if matches!(
            token,
            "been" | "have" | "was" | "were" | "not" | "never" | "all" | "only"
        ) {
            continue;
        }
        found += 1;
        assert_eq!(
            token, read_word,
            "the circularity rationale states {:?} have been read, but {} entries are read ({}). \
             This string ships to the reader in the JSON report, so it must not drift.",
            token, read, read_word
        );
    }
    assert!(
        found > 0,
        "the circularity rationale no longer states how many edges have been read; that count is a \
         substantive fact a reader relies on, and it must be stated rather than dropped."
    );

    // NO AGGREGATE EXPOSURE TOTAL MAY APPEAR IN THE CONFIG EITHER. SPEC 15.8 forbids one in
    // README and SPEC and explains why (mixed units, restated commitments, refutations that must
    // contribute nothing); an early revision of this very config comment stated one anyway. The
    // rule is asserted across every indicator's prose, not just circularity's.
    for ind in &c.indicator {
        let lower = ind.rationale.to_lowercase();
        for phrase in [
            "of disclosed exposure",
            "combined exposure",
            "total exposure",
            "of exposure across",
        ] {
            if let Some(i) = lower.find(phrase) {
                let window = &lower[i.saturating_sub(60)..i];
                assert!(
                    !window.contains('$') || !window.chars().any(|ch| ch.is_ascii_digit()),
                    "the {} rationale appears to state an aggregate exposure total near {:?} — no \
                     single total is honest here (SPEC 15.8). Quote each figure with its source.",
                    ind.id,
                    &ind.rationale
                        [i.saturating_sub(60)..(i + phrase.len()).min(ind.rationale.len())]
                );
            }
        }
    }
}

#[test]
fn the_pre_v11_trend_defaults_match_the_shipped_config() {
    // `TrendCfg::defaults()` exists so a config written before v1.1 still loads and behaves
    // the same way, and its doc comment claims it matches the shipped `[trend]` block. Once
    // min_gap_days was changed from 1.0 to 0.9 in the shipped config, that claim was false:
    // an old config would have measured the elapsed-time guard differently from a current
    // one, silently. Assert the equality so the two cannot drift apart again.
    let c = cfg();
    let d = bubble_watch::config::TrendCfg::defaults();
    assert!(
        (c.trend.min_gap_days - d.min_gap_days).abs() < 1e-12,
        "shipped min_gap_days {} != defaults {}",
        c.trend.min_gap_days,
        d.min_gap_days
    );
    assert!(
        (c.trend.coverage_tolerance_pp - d.coverage_tolerance_pp).abs() < 1e-12,
        "shipped coverage_tolerance_pp {} != defaults {}",
        c.trend.coverage_tolerance_pp,
        d.coverage_tolerance_pp
    );
    assert!(
        (c.trend.flat_band - d.flat_band).abs() < 1e-12,
        "shipped flat_band {} != defaults {}",
        c.trend.flat_band,
        d.flat_band
    );
    assert_eq!(c.trend.sparkline_points, d.sparkline_points);
}

#[test]
fn a_fixture_backed_indicator_refuses_to_report_a_stale_value() {
    // The frontier premium reads a committed fixture, so it CANNOT update itself. Without
    // the staleness guard it would report the same gap forever while retrieved_at showed
    // today's date. This asserts the guard is wired, and — because the fixture ships with
    // the repo — that it is not already stale, which would silently drop an indicator from
    // every future run.
    let Some(p) = bubble_watch::frontier::load() else {
        eprintln!("SKIP: arena fixture absent");
        return;
    };
    let last = p.last().expect("series non-empty");
    let today = bubble_watch::now_date();
    let age = bubble_watch::sources::edgar::days_between(&last.date, &today);
    assert!(
        age <= 120,
        "the committed LMArena fixture is {} days old (latest {}). Re-extract it, or the \
         frontier premium will be reported as a gap on every run from now on.",
        age,
        last.date
    );
}

#[test]
fn a_genuinely_empty_archive_still_says_so_when_history_was_consulted() {
    // The complement of the test below: when the caller DID open the archive and it is
    // genuinely empty, the first-run explanation is the correct one. The fix must not
    // have replaced an untrue message with a vague one.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixture absent");
        return;
    };
    let c = cfg();
    let ctx = bubble_watch::indicators::Ctx { obs: &obs, cfg: &c };
    let readings = bubble_watch::indicators::evaluate_all(&ctx);

    let r = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-09-19T00:00:00Z",
        &[],
        false,
        true,
    );
    let reason = r.trend.reason.expect("reason present");
    assert!(
        reason.contains("No previous run is recorded yet"),
        "a consulted-but-empty archive should get the first-run wording: {}",
        reason
    );
}

#[test]
fn a_command_that_ignores_history_never_claims_history_is_empty() {
    // `score` and `explain` never read the archive, but they render the same report
    // structure as `report`. With an empty archive slice the report used to say "No
    // previous run is recorded yet ... run the tool again on a later day and a comparison
    // will appear." Both halves were false in that case: previous runs DID exist, and
    // re-running the command could never produce a comparison because it does not open
    // the archive at all.
    //
    // The property: a report built without consulting history must describe the COMMAND,
    // not make a claim about the archive.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixture absent");
        return;
    };
    let c = cfg();
    let ctx = bubble_watch::indicators::Ctx { obs: &obs, cfg: &c };
    let readings = bubble_watch::indicators::evaluate_all(&ctx);

    let ignored = bubble_watch::report::build(readings.clone(), &obs, &c, "2026-09-19T00:00:00Z");
    let reason = ignored
        .trend
        .reason
        .expect("a reason must be present when no delta is computed");

    assert!(
        !reason.contains("No previous run is recorded yet"),
        "must not assert the archive is empty when the archive was never opened: {}",
        reason
    );
    assert!(
        !reason.contains("Run the tool again on a later day"),
        "must not promise a comparison that this command can never produce: {}",
        reason
    );
    assert!(
        reason.contains("does not consult the run archive"),
        "must say why, and it is a property of the command: {}",
        reason
    );
    // And the delta must genuinely be absent, not a zero.
    assert!(ignored.trend.delta.is_none());
}

#[test]
fn history_never_changes_the_composite() {
    // THE load-bearing test for v1.1. The trend is derived FROM the composite,
    // so if it could also feed back into the composite, the score would partly
    // be a function of its own past — and a published, audited number would
    // silently change. The composite must be byte-identical with and without
    // history.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);

    let without = bubble_watch::report::build(readings.clone(), &obs, &c, "2026-09-17T12:00:00Z");

    // Match the baseline's coverage to this run's actual coverage, so the test
    // exercises a COMPARABLE baseline. (On the committed fixtures coverage is
    // not 100%, because FRED is absent — which is itself a useful reminder that
    // a coverage-matched baseline is a real constraint, not a formality.)
    let archive = vec![bubble_watch::model::TrendPoint {
        date: "2026-08-01".into(),
        generated_at: "2026-08-01T12:00:00Z".into(),
        composite: 90.0, // deliberately extreme: it must not drag the score
        coverage: without.coverage,
        phase: "critical".into(),
        methodology_version: c.meta.schema_version.clone(),
        stresses: std::collections::BTreeMap::new(),
        sub_scores: Default::default(),
    }];
    let with = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-09-17T12:00:00Z",
        &archive,
        true,
        true,
    );

    assert_eq!(
        without.composite, with.composite,
        "history must never move the composite"
    );
    assert_eq!(without.coverage, with.coverage);
    assert_eq!(without.phase, with.phase);
    // Per-indicator stresses must be untouched too.
    for (a, b) in without.indicators.iter().zip(with.indicators.iter()) {
        assert_eq!(a.reading, b.reading, "indicator {} was altered", a.id);
    }
    // The extreme baseline must still be reported as a delta, not scored into
    // the level.
    let d = with.trend.delta.expect("an eligible baseline was supplied");
    assert!(
        d.composite_delta < 0.0,
        "delta is a comparison, not a score"
    );
}

#[test]
fn a_delta_is_never_emitted_without_elapsed_days_or_matching_coverage() {
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);

    // Baseline with materially different coverage: must be refused.
    let bad = vec![bubble_watch::model::TrendPoint {
        date: "2026-08-01".into(),
        generated_at: "2026-08-01T12:00:00Z".into(),
        composite: 40.0,
        coverage: 0.50,
        phase: "mid".into(),
        methodology_version: c.meta.schema_version.clone(),
        stresses: std::collections::BTreeMap::new(),
        sub_scores: Default::default(),
    }];
    let r = bubble_watch::report::build_with_history(
        readings.clone(),
        &obs,
        &c,
        "2026-09-17T12:00:00Z",
        &bad,
        true,
        true,
    );
    assert!(
        r.trend.delta.is_none(),
        "a coverage-mismatched baseline must never produce a delta"
    );
    assert!(
        r.caveats
            .iter()
            .any(|x| x.contains("DIRECTION OF TRAVEL NOT REPORTED")),
        "the refusal must be disclosed in the caveats"
    );

    // Every emitted delta must carry a positive elapsed time.
    let good = vec![bubble_watch::model::TrendPoint {
        date: "2026-08-01".into(),
        generated_at: "2026-08-01T12:00:00Z".into(),
        composite: 40.0,
        coverage: r.coverage,
        phase: "mid".into(),
        methodology_version: c.meta.schema_version.clone(),
        stresses: std::collections::BTreeMap::new(),
        sub_scores: Default::default(),
    }];
    let r2 = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-09-17T12:00:00Z",
        &good,
        true,
        true,
    );
    if let Some(d) = &r2.trend.delta {
        assert!(
            d.elapsed_days > 0.0,
            "a delta needs elapsed time to mean anything"
        );
    }
}

#[test]
fn the_html_trend_card_needs_no_javascript_and_loads_nothing() {
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let archive = vec![bubble_watch::model::TrendPoint {
        date: "2026-08-01".into(),
        generated_at: "2026-08-01T12:00:00Z".into(),
        composite: 28.0,
        coverage: indicators::evaluate_all(&ctx)
            .iter()
            .filter(|r| r.reading.is_available() && r.weight > 0.0)
            .map(|r| r.weight)
            .sum::<f64>()
            / c.total_weight(),
        phase: "early".into(),
        methodology_version: c.meta.schema_version.clone(),
        stresses: std::collections::BTreeMap::new(),
        sub_scores: Default::default(),
    }];
    let r = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-09-17T12:00:00Z",
        &archive,
        true,
        true,
    );
    let h = bubble_watch::report::html::render(&r);
    assert!(h.contains("Direction of travel"));
    assert!(!h.contains("<script"), "must still need no JavaScript");
    assert!(
        !h.contains("src=\"http") && !h.contains("href=\"http"),
        "must still load nothing external"
    );
}

#[test]
fn live_sources_are_reachable_or_the_test_says_why() {
    // Networked test: opt in explicitly so `cargo test` stays fast and offline.
    //   BUBBLE_WATCH_LIVE=1 cargo test -- --nocapture
    // It asserts SHAPE, never a specific market value, so a moving market can
    // never make the suite fail.
    if std::env::var("BUBBLE_WATCH_LIVE").is_err() {
        eprintln!("SKIP live test: set BUBBLE_WATCH_LIVE=1 to run networked assertions");
        return;
    }
    let tmp = std::env::temp_dir().join(format!("bw-live-{}", std::process::id()));
    let f = Fetcher::new(false, Some(tmp.clone()));
    let obs = bubble_watch::sources::fetch_all(&f, false);

    if obs.yahoo.is_empty() {
        eprintln!(
            "SKIP live test: no yahoo series retrieved. Failures: {:?}",
            obs.failures
                .iter()
                .filter(|x| x.source == "yahoo")
                .map(|x| &x.reason)
                .collect::<Vec<_>>()
        );
        let _ = std::fs::remove_dir_all(&tmp);
        return;
    }

    // Assert shape, never a specific price.
    let spx = obs.yahoo.get("SPX_5y_mo").expect("SPX 5y series present");
    assert!(spx.points.len() > 24, "need enough history for a trend fit");
    assert!(spx.latest_value().unwrap() > 0.0);
    assert!(!spx.provenance.endpoint.is_empty());

    // EDGAR: at least one filer should yield capex facts when the network is up.
    let with_capex = obs.edgar.values().filter(|c| !c.capex.is_empty()).count();
    if with_capex == 0 {
        eprintln!("NOTE: EDGAR returned no capex facts this run (may be rate-limited)");
    } else {
        for (t, c) in &obs.edgar {
            for f in &c.capex {
                assert!(f.days > 0, "{} capex fact {} has no duration", t, f.tag);
                assert!(!f.end.is_empty());
            }
        }
    }

    // Internal consistency of the full pipeline on live data.
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-09-16T00:00:00Z");
    assert!((0.0..=100.0).contains(&r.composite));
    let sum: f64 = r.indicators.iter().filter_map(|i| i.contribution).sum();
    assert!((sum - r.composite).abs() < 1e-6);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn no_scored_channel_still_claims_it_cannot_move_the_composite() {
    // THE 2.8 POLICY CHANGE SCORED CHANNELS THAT HAD BEEN WEIGHT 0, AND LEFT THEIR PROSE BEHIND.
    // Measured on 2026-11-10: `leveraged_builder_stress` carried weight 6 and contributed 2.34 to the
    // headline while its own rationale and its rendered detail both said "WEIGHT 0 BY DESIGN — cannot
    // move the composite"; `public_attention` was the week's largest single mover (-0.36) while its
    // text said it "CANNOT move the composite or the coverage fraction"; `buildout_opposition_news`
    // said the same at weight 4. A reader comparing the number to the prose beside it is told the
    // opposite of what the arithmetic does, which is the defect class this project exists to prevent.
    //
    // The guard is on the EXACT retraction-free form. Corrective prose legitimately quotes the old
    // claim ("the 'WEIGHT 0 BY DESIGN' claim is false of this build"), so a substring test on the
    // phrase alone would fire on the fix itself.
    let c = cfg();
    let mut offenders = Vec::new();
    for ic in &c.indicator {
        if ic.weight <= 0.0 {
            continue;
        }
        for (needle, why) in [
            (
                "WEIGHT 0 BY DESIGN.",
                "a scored channel's rationale still asserts weight 0 by design",
            ),
            (
                "arithmetically incapable of moving the composite",
                "a scored channel's rationale still says it cannot move the composite",
            ),
        ] {
            // A retraction names the claim and marks it superseded; that is the only legitimate use.
            if let Some(i) = ic.rationale.find(needle) {
                let window = &ic.rationale[i.saturating_sub(240)..i];
                let retracted = window.contains("SUPERSEDED")
                    || window.contains("FALSE of this build")
                    || window.contains("ORIGINALLY");
                if !retracted {
                    offenders.push(format!("{} (weight {}): {}", ic.id, ic.weight, why));
                }
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "a scored channel may not claim it cannot move the composite — promote the prose with the \
         weight:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn a_channel_whose_gate_failed_says_so_in_its_own_rationale() {
    // The house rule: a direction that has not passed its lead/lag gate is an ASSERTED ASSUMPTION and
    // must say so in its own rationale. Three channels were promoted after a FAILED gate at 2.8 and
    // none of them carried the label; a reader could not tell a demonstrated finding from an assumed
    // one. This asserts that every rationale admitting a failed or unrun gate also carries the label.
    let c = cfg();
    let mut missing = Vec::new();
    for ic in &c.indicator {
        if ic.weight <= 0.0 {
            continue;
        }
        let admits_gate_problem = ic.rationale.contains("GATE FAILED")
            || ic.rationale.contains("gate FAILED")
            || ic.rationale.contains("THE GATE WAS NEVER PASSED")
            || ic.rationale.contains("no lead/lag gate has been run");
        if admits_gate_problem && !ic.rationale.contains("ASSERTED ASSUMPTION") {
            missing.push(format!("{} (weight {})", ic.id, ic.weight));
        }
    }
    assert!(
        missing.is_empty(),
        "these channels admit a failed or unrun gate but never call their direction an ASSERTED \
         ASSUMPTION, so a reader cannot tell assumption from finding: {:?}",
        missing
    );
}

#[test]
fn the_report_publishes_the_span_the_composite_can_occupy() {
    // THE SCALE LIE THIS PREVENTS. Every anchor ladder stops short of 0 and 100, so the weighted mean
    // cannot reach either end: measured 2026-11-10 the composite could only occupy 30.0-73.3 while the
    // phase bands sat at 35/55/75 and the report said "out of 100". `late` and `critical` were
    // unreachable and the label was `mid` on 54 of 54 recorded days. The span and the unreachable
    // labels must now be published, and a threshold outside the band must be NAMED rather than
    // silently implied to be reachable.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-11-05T12:00:00Z");

    let a = r
        .attainable
        .as_ref()
        .expect("an anchored config must publish its attainable band");
    assert!(
        a.low > 0.0 && a.high < 100.0,
        "the band must be the real one, not the nominal 0-100: {a:?}"
    );
    assert!(a.low < a.high, "the band must be an interval, got {a:?}");
    assert!(
        (0.0..=100.0).contains(&a.position_pct),
        "position must be a percentage of the band, got {}",
        a.position_pct
    );
    assert!(
        r.caveats.iter().any(|c| c.contains("SCALE SPAN")),
        "the caveats must state the real span beside the score"
    );
    // A threshold at or beyond the ceiling means the label can never be produced; it must be named.
    if c.phase.late_max > a.high {
        assert!(
            a.unreachable_phases.iter().any(|p| p == "critical"),
            "critical is unreachable when late_max {} exceeds the ceiling {} — it must be said: {:?}",
            c.phase.late_max,
            a.high,
            a.unreachable_phases
        );
    }
}

/// The methodology version this model is FROZEN at.
///
/// WHY A CONSTANT AND A TEST RATHER THAN A NOTE IN THE README. Measured 2026-11-11: eleven methodology
/// versions in 54 days, with five of the seven largest daily composite moves coinciding with a version
/// change. The archive cannot answer "is the score telling me something about the world" while the
/// instrument is redefined every few days, and a resolution to freeze it is worth exactly as much as the
/// thing that makes breaking it visible. Bumping this constant is the deliberate act: it shows up in the
/// diff of a test file, which is the one place a methodology change cannot be quietly folded into a
/// feature commit.
const FROZEN_METHODOLOGY: &str = "3.6";

#[test]
fn the_methodology_is_frozen_at_the_declared_version() {
    let c = cfg();
    assert_eq!(
        c.meta.schema_version, FROZEN_METHODOLOGY,
        "the methodology version changed without this freeze being lifted. That is allowed, but it \
         must be a deliberate act: if the change is intended, update FROZEN_METHODOLOGY and say in the \
         commit what the change does to the meaning of the composite — and then leave it alone for \
         twelve months, because the archive cannot be tested across a stream of redefinitions."
    );
}

#[test]
fn the_report_says_out_loud_that_no_predictive_power_has_been_shown() {
    // `src/backtest.rs` measured its own negative result and nothing in the report ever said so. A
    // reader about to act on a stress score is entitled to know the score has never been shown to time
    // anything. This is a drift guard: the sentence must survive edits, because the temptation to drop
    // an unflattering paragraph is exactly what the honesty contract exists to resist.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let r = bubble_watch::report::build(readings, &obs, &c, "2026-11-11T12:00:00Z");
    assert!(
        r.caveats
            .iter()
            .any(|c| c.contains("REJECT a predictor but cannot VALIDATE one")),
        "the measured negative result must ship beside the score: {:?}",
        r.caveats
    );
    assert!(
        r.caveats
            .iter()
            .any(|c| c.contains("NO DEMONSTRATED PREDICTIVE POWER")),
        "and it must be labelled, not buried in prose"
    );
}

#[test]
fn a_channel_dark_for_days_is_named_in_the_caveats() {
    // A GAP on the day is honest. A GAP for fifteen consecutive runs is a dead source, and it was
    // invisible to every surface of the report: opposition_pressure and distress_events carried 14
    // weight and produced nothing for two weeks while the published reason blamed a rate limit.
    // The streak is derived from the ARCHIVE, so it survives the day a source stops being attempted.
    //
    // REWRITTEN 2026-12-03 onto the two conditions the fix added (see report/mod.rs): a channel that
    // read TODAY is not dark, and a streak cannot be counted across a methodology change. The old
    // fixture stamped its runs "3.5" while the config moved on, which is exactly the drift the
    // version rule now refuses — the baseline must carry the CURRENT version to mean anything.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    // Which channels actually produced a reading from the fixtures: those must NOT be called dark.
    let scored: Vec<String> = readings
        .iter()
        .filter(|r| r.reading.is_available() && r.weight > 0.0)
        .map(|r| r.id.clone())
        .collect();
    assert!(!scored.is_empty(), "the fixtures must score something");
    // Three recorded runs, under the CURRENT version, in which no channel produced anything.
    let archive: Vec<_> = (0..3)
        .map(|i| bubble_watch::model::TrendPoint {
            date: format!("2026-11-0{}", i + 5),
            generated_at: format!("2026-11-0{}T21:35:00Z", i + 5),
            composite: 45.0,
            coverage: 0.9,
            phase: "mid".into(),
            methodology_version: c.meta.schema_version.clone(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        })
        .collect();
    let r = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-11-11T12:00:00Z",
        &archive,
        false,
        true,
    );
    let dark = r
        .caveats
        .iter()
        .find(|c| c.contains("CHANNELS DARK FOR DAYS"))
        .unwrap_or_else(|| panic!("a three-run dark streak must be named: {:?}", r.caveats));
    assert!(
        dark.contains("3 runs") || dark.contains("(3 runs)"),
        "the streak length must be stated: {dark}"
    );
    for id in &scored {
        // Match the LIST ENTRY, not a substring of the sentence: `leveraged_builder_stress` contains
        // the substring "leverage", so a plain `contains` reported a scored channel as dark.
        let entry = format!("{id} (");
        assert!(
            !dark.contains(&entry),
            "a channel that READ today ({id}) must not be reported dark: {dark}"
        );
    }
}

#[test]
fn a_streak_is_not_counted_across_a_methodology_change() {
    // THE FALSE 142-RUN STREAK, ASSERTED SO IT CANNOT COME BACK. Measured 2026-12-03: on the run that
    // first SCORED the brand-new `gpu_rents`, the caveat named it as dark for 142 runs, because every
    // archived run predates the channel and therefore has no key for it. A channel cannot have been
    // dark under a model that did not contain it, so runs recorded under an older version must not
    // extend a streak.
    let Some(obs) = fixture_obs() else {
        eprintln!("SKIP: fixtures absent");
        return;
    };
    let c = cfg();
    let ctx = Ctx { obs: &obs, cfg: &c };
    let readings = indicators::evaluate_all(&ctx);
    let archive: Vec<_> = (0..5)
        .map(|i| bubble_watch::model::TrendPoint {
            date: format!("2026-10-0{}", i + 1),
            generated_at: format!("2026-10-0{}T21:35:00Z", i + 1),
            composite: 45.0,
            coverage: 0.9,
            phase: "mid".into(),
            // An OLDER version than the shipped config.
            methodology_version: "1.0".into(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        })
        .collect();
    let r = bubble_watch::report::build_with_history(
        readings,
        &obs,
        &c,
        "2026-11-11T12:00:00Z",
        &archive,
        false,
        true,
    );
    assert!(
        !r.caveats
            .iter()
            .any(|c| c.contains("CHANNELS DARK FOR DAYS")),
        "runs from a different methodology must not manufacture a dark streak: {:?}",
        r.caveats
            .iter()
            .filter(|c| c.contains("DARK"))
            .collect::<Vec<_>>()
    );
}
