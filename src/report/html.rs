//! Self-contained HTML dashboard.
//!
//! No CDN, no external fonts, no JavaScript dependencies, no network calls. The
//! file opens standalone in any browser and renders entirely from inline CSS and
//! a small amount of inline SVG. That constraint matters: a report that needs
//! the network to display is a report that breaks exactly when a market event
//! makes it most interesting.

use crate::model::{IndicatorReading, Reading, Report};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Phase pill background. Amber and orange are LIGHT colours, so they get dark
/// text (see `phase_text_color`) rather than white - white on amber measures
/// 1.97:1, far below the 4.5:1 legibility threshold, and reads as a smear.
fn phase_color(phase: &str) -> &'static str {
    match phase {
        "early" => "#1b5e20",
        "mid" => "#f9a825",
        "late" => "#ef6c00",
        "critical" => "#b3261e",
        _ => "#5f5f5f",
    }
}

/// Pill text colour, chosen per background so every combination clears 4.5:1.
fn phase_text_color(phase: &str) -> &'static str {
    match phase {
        // Dark backgrounds take white text.
        "early" | "critical" => "#ffffff",
        // Light backgrounds take near-black text.
        "mid" | "late" => "#3a2100",
        _ => "#ffffff",
    }
}

/// Horizontal gauge with the phase boundaries marked, so a reader can see where
/// the score sits relative to the documented bands rather than only the number.
/// Two runs one ulp apart are the SAME reading, and must print as the same number.
///
/// Measured 2026-12-13: `grid_cancellations` carried 58.95 as the baseline and 58.949999999999996 as
/// tonight's value — a delta of 7e-15, i.e. the channel did not move — and `{:.1}` rendered them as
/// `59.0` against `58.9`. The page reported a change that did not happen, in a table whose whole job is
/// to report changes. The pair is therefore quantised to the precision it prints before either cell is
/// written, so the two columns cannot disagree about a number the reader is meant to compare.
fn stress_pair(then: f64, now: f64) -> (String, String) {
    if (then - now).abs() < 1e-9 {
        let s = format!("{now:.1}");
        (s.clone(), s)
    } else {
        (format!("{then:.1}"), format!("{now:.1}"))
    }
}


/// The dials across the recorded archive: how many DISTINCT days carry dial readings, and the
/// min/max each dial took on them.
///
/// WHY THIS IS NO LONGER A STUB. Until 2026-12-17 this returned 0 unconditionally ("Zero today, by
/// design"), so the page printed *"no dial history before this run — ranges appear from tomorrow"* on
/// 2026-12-14, 12-15 AND 12-16 while `data/history/runs.jsonl` held three days of dial readings —
/// pricing 35.77 → 39.26, i.e. 3.5 points of movement the pair exists to show. @jester read the live
/// page and found a caveat making a promise nothing was wired to: a sentence that would still say
/// "tomorrow" on the day the ranges arrived. A caveat that states a promise must read the condition
/// that ends it.
///
/// It reads `TrendPoint::sub_scores`, the field added on 2026-12-13 for exactly this and never read
/// back. Points without dial readings (runs before that date) are absent, never zero-filled.
fn dial_history(r: &Report) -> (usize, Vec<(&'static str, f64, f64)>) {
    let mut dates: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    let mut per: Vec<(&'static str, f64, f64)> = Vec::new();
    for key in ["strain", "pricing"] {
        let (mut lo, mut hi, mut n) = (f64::INFINITY, f64::NEG_INFINITY, 0usize);
        for p in &r.trend.points {
            if let Some(v) = p.sub_scores.get(key) {
                dates.insert(p.date.as_str());
                lo = lo.min(*v);
                hi = hi.max(*v);
                n += 1;
            }
        }
        if n > 0 {
            per.push((key, lo, hi));
        }
    }
    (dates.len(), per)
}

/// The provenance line for the dials: ranges when the archive can carry them, the honest
/// no-history note when it cannot.
///
/// A FLAT RANGE IS NOT A QUIET DIAL, and the line says so rather than letting `59.5–59.5` read as
/// calm: buildout is 59.545 on every recorded day because its three inputs are monthly/annual series
/// between releases, while pricing moved 3.5 points over the same days. Printing both as bare
/// ranges would collapse three different flatnesses — cadence, frozen, quiet — into one string.
fn dial_history_note(r: &Report) -> String {
    let (days, per) = dial_history(r);
    if days < 2 || per.is_empty() {
        return "<span class='nogap'>no dial history before this run — ranges appear from tomorrow</span>"
            .to_string();
    }
    let parts: Vec<String> = per
        .iter()
        .map(|(key, lo, hi)| {
            // FLATNESS IS DECIDED AT DISPLAY PRECISION. 52.75 and 52.81 print as the same 52.8, so
            // calling that a range would show `52.8–52.8` next to a dial that genuinely moved — the
            // same "no value finer than it is displayed" rule the JSON already follows.
            let (a, b) = (format!("{lo:.1}"), format!("{hi:.1}"));
            if a == b {
                format!("{key} {a} on all {days} days")
            } else {
                format!("{key} {a}–{b}")
            }
        })
        .collect();
    format!(
        "<span class='nogap'>dial ranges over {days} recorded days: {}. An unchanged dial is not a \
         calm one — monthly and annual inputs cannot move between releases.</span>",
        parts.join(", ")
    )
}

fn gauge(score: f64) -> String {
    let w = 900.0;
    let x = (score.clamp(0.0, 100.0) / 100.0) * w;
    let mut marks = String::new();
    for (v, label) in [
        (35.0, "early|mid"),
        (55.0, "mid|late"),
        (75.0, "late|critical"),
    ] {
        let mx = v / 100.0 * w;
        marks.push_str(&format!(
            "<line x1='{mx:.1}' y1='0' x2='{mx:.1}' y2='46' stroke='#ffffff' stroke-width='2' stroke-dasharray='4 3'/>\
             <text class='ax' x='{mx:.1}' y='60' font-size='10' text-anchor='middle'>{lbl}</text>",
            mx = mx,
            lbl = label
        ));
    }
    format!(
        r##"<svg viewBox="-2 -2 904 74" width="100%" height="78" role="img" aria-label="composite score gauge">
  <defs>
    <linearGradient id="g" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0%" stop-color="#2e7d32"/><stop offset="35%" stop-color="#f9a825"/>
      <stop offset="55%" stop-color="#ef6c00"/><stop offset="75%" stop-color="#c62828"/>
      <stop offset="100%" stop-color="#4a0000"/>
    </linearGradient>
  </defs>
  <rect x="0" y="10" width="900" height="26" fill="url(#g)" rx="3"/>
  {marks}
  <polygon points="{px:.1},44 {lx:.1},4 {rx:.1},4" fill="#111111" stroke="#ffffff" stroke-width="1.5"/>
</svg>"##,
        marks = marks,
        px = x,
        lx = (x - 7.0).max(0.0),
        rx = (x + 7.0).min(900.0)
    )
}

/// How many characters of an indicator's reading are shown before the rest is collapsed.
///
/// NAMED SO THE TEST CANNOT DRIFT FROM THE RENDERER. The first version of the test hardcoded its
/// own window (200) while the renderer used 240, so a 236-character fixture was asserted as
/// "withheld" when the renderer correctly showed it in full — the test was checking its own number.
pub const LEAD_CHARS: usize = 240;

/// A one-sentence lead from a long detail string, plus whether anything was withheld.
///
/// WHY THIS EXISTS. The indicator table used to dump the ENTIRE detail inline. `circularity` alone
/// contributed **1,565 words to a single table cell** and the table totalled **4,560 words of prose**
/// — the single largest block on the page. The full text is still rendered (inside a collapsed
/// block) because it is the audit trail and tests read the stripped text; this only decides what is
/// visible before the reader asks for more.
///
/// CHARACTER-SAFE: the slice is taken over collected `char`s, so the returned string is always on a
/// char boundary. The detail text contains em dashes, curly quotes and `·`, and a naive
/// `&detail[..n]` byte slice would panic mid-character.
fn lead_of(detail: &str, max_chars: usize) -> (String, bool) {
    let chars: Vec<char> = detail.chars().collect();
    if chars.len() <= max_chars {
        return (detail.to_string(), false);
    }
    let window: String = chars[..max_chars].iter().collect();
    // Prefer a sentence end, so the lead reads as a sentence rather than a cut-off phrase.
    let cut = match window.rfind(". ") {
        Some(i) if i >= 40 => i + 1,
        _ => match window.rfind(' ') {
            Some(i) if i > 10 => i,
            _ => window.len(),
        },
    };
    (window[..cut].trim_end().to_string(), true)
}

fn reading_row(r: &IndicatorReading, total_weight: f64) -> String {
    let (status_cls, value_txt, stress_txt, detail, as_of_txt) = match &r.reading {
        Reading::Scored {
            stress,
            value,
            unit,
            detail,
            provenance,
        } => (
            "ok",
            format!(
                "<b>{:.4}</b> <span class='unit'>{}</span>",
                value,
                esc(unit)
            ),
            format!("{:.1}", stress),
            detail.clone(),
            format!(
                "as of {} &middot; {} <span class='prov'>[{}]</span>",
                esc(&provenance.as_of),
                esc(&provenance.source),
                esc(&provenance.endpoint)
            ),
        ),
        Reading::Unavailable { reason } => (
            "gap",
            "&mdash;".to_string(),
            "&mdash;".to_string(),
            reason.clone(),
            String::new(),
        ),
    };

    let contrib = match r.contribution {
        Some(c) => format!("{:.2}", c),
        None => "&mdash;".to_string(),
    };
    let pct = if total_weight > 0.0 {
        r.weight / total_weight * 100.0
    } else {
        0.0
    };

    // The lead is what the reader sees; the rest is one click away rather than in their face.
    let (lead, withheld) = lead_of(&detail, LEAD_CHARS);
    let rest = if withheld {
        // Full text, unabridged, inside the disclosure. Never a lossy copy: the point of collapsing
        // is to DEFER the detail, not to destroy it — the audit trail must survive intact.
        let remainder = detail
            .chars()
            .skip(lead.chars().count())
            .collect::<String>()
            .trim_start()
            .to_string();
        format!(
            "<details class='tech'><summary>Full reading ({} words)</summary>\
             <div class='f-d'>{}</div></details>",
            detail.split_whitespace().count(),
            esc(&remainder)
        )
    } else {
        String::new()
    };

    format!(
        r##"<tr class="{cls}">
  <td class="id">{id}<div class="lbl">{label}</div></td>
  <td class="num">{wt:.0}%</td>
  <td class="num stress">{stress}</td>
  <td class="num">{contrib}</td>
  <td class="val">{value}</td>
  <td class="rd">{lead}{also}<div class="prov">{asof}</div>{rest}</td>
</tr>"##,
        cls = status_cls,
        id = esc(&r.id),
        label = esc(&r.label),
        wt = pct,
        stress = stress_txt,
        contrib = contrib,
        value = value_txt,
        lead = esc(&lead),
        also = if withheld {
            " <span class='more'>…</span>"
        } else {
            ""
        },
        asof = as_of_txt,
        rest = rest
    )
}

/// The declared-judgment panel.
///
/// Placed AFTER the falsifiers and before the indicator tables. Deliberately grouped
/// with the other out-of-composite material so the report has a clear shape: score,
/// then what would disprove it, then what is belief rather than measurement.
fn judgments_card(r: &Report) -> String {
    if r.judgments.is_empty() {
        return String::new();
    }
    let against = crate::subjective::against_count(&r.judgments);
    let jonly = crate::subjective::judgment_only_count(&r.judgments);
    let mut rows = String::new();
    for j in &r.judgments {
        let cls = match j.bears {
            crate::subjective::Bears::Supports => "j-sup",
            crate::subjective::Bears::Against => "j-aga",
            crate::subjective::Bears::Ambiguous => "j-amb",
        };
        rows.push_str(&format!(
            "<tr class='{cls}'><td><div class='j-claim'>{claim}</div>\
             <div class='j-meta'>{bears} &middot; {basis} &middot; {conf} confidence</div>\
             <div class='j-ev'><b>Evidence:</b> {ev}</div>\
             <div class='j-fal'><b>How this could be wrong:</b> {fal}</div></td></tr>",
            cls = cls,
            claim = esc(&j.claim),
            bears = esc(j.bears.as_str()),
            basis = esc(j.basis.as_str()),
            conf = esc(j.confidence.as_str()),
            ev = esc(&j.evidence),
            fal = esc(&j.must_not)
        ));
    }
    format!(
        "<div class='card judg'><h3 style='margin-top:0;font-size:15px'>Declared judgment and \
         unscored evidence</h3>\
         <p style='margin:0 0 10px;font-size:13.5px'>{n} entries: <b>{against}</b> bear against the \
         bubble thesis, <b>{jonly}</b> are interpretation with no measured number behind them. \
         Every entry states how it could be shown wrong &mdash; an entry that could not be \
         falsified would make any outcome confirm it, which is the reasoning this report exists \
         to refuse.</p>\
         <table class='jtab'><tbody>{rows}</tbody></table>\
         <p class='mut' style='margin:12px 0 0;font-size:12px'>This section is <b>not</b> part of \
         the score. Judgment is declared here rather than hidden inside the indicator anchors, \
         where it would be indistinguishable from arithmetic.</p></div>",
        n = r.judgments.len(),
        against = against,
        jonly = jonly,
        rows = rows
    )
}

/// The falsification panel: what would show the thesis is WRONG.
///
/// Placed directly after the score, deliberately high on the page. A reader who
/// sees only "35/100, mid" and scrolls away has been given the alarm without the
/// counter-evidence, which is the most misleading way to present this material.
fn falsifiers_card(r: &Report) -> String {
    if r.falsifiers.is_empty() {
        return String::new();
    }
    let against = crate::falsifiers::counter_evidence_count(&r.falsifiers);
    let total = r.falsifiers.len();

    let mut rows = String::new();
    for f in &r.falsifiers {
        let (cls, label) = match f.verdict {
            crate::falsifiers::Verdict::CounterEvidence => ("counter", "AGAINST"),
            crate::falsifiers::Verdict::ConsistentWithBubble => ("forb", "for"),
            crate::falsifiers::Verdict::Uninformative => ("uninf", "n/a"),
        };
        rows.push_str(&format!(
            "<tr class='f-{cls}'><td class='f-mark'>{label}</td><td><div class='f-q'>{q}</div>\
             <div class='f-r'>{reading}</div><div class='f-d'>{detail}</div></td></tr>",
            cls = cls,
            label = label,
            q = esc(&f.question),
            reading = esc(&f.reading),
            detail = esc(&f.detail)
        ));
    }

    format!(
        "<div class='card fals'><h3 style='margin-top:0;font-size:15px'>What would show this is wrong</h3>\
         <p style='margin:0 0 10px;font-size:13.5px'><b>{against} of {total}</b> of the tool's own \
         falsification tests currently read as <b>counter-evidence</b> to the bubble thesis. These are \
         measurements chosen to DISPROVE it, and the answers are reported whichever way they fall.</p>\
         <table class='ftab'><tbody>{rows}</tbody></table>\
         <p class='mut' style='margin:12px 0 0;font-size:12px'>These are <b>not</b> part of the score. \
         Averaging evidence for and against into one number would merge opposite meanings, so they are \
         reported beside it. &ldquo;n/a&rdquo; means the data cannot support a direction &mdash; stated rather than forced.</p></div>",
        against = against,
        total = total,
        rows = rows
    )
}

/// The GSADF explosiveness panel.
///
/// Printed next to the composite and never reconciled with it: when the two
/// disagree, that disagreement is the finding.
fn explosiveness_card(r: &Report) -> String {
    let Some(e) = &r.explosiveness else {
        return String::new();
    };
    let colour = if e.is_significant() {
        "#c62828"
    } else {
        "#2e7d32"
    };
    format!(
        "<div class='card expl'><h3 style='margin-top:0;font-size:15px'>Explosiveness test (GSADF)</h3>\
         <div class='expl-stat' style='color:{col}'>{stat:.2}</div>\
         <div style='font-size:13.5px;margin-bottom:6px'><b>{sig}</b> &mdash; simulated 5% critical value {p95:.2}</div>\
         <div class='mut2' style='font-size:12.5px'>Window tested: <b>{ws}</b> to <b>{we}</b> over {n} observations. NOT AI-SPECIFIC: this is long-history index data, and the window end is not today's date.</div>\
         <p class='mut' style='margin:12px 0 0;font-size:12.5px'>A formal hypothesis test on the price \
         series &mdash; a different KIND of evidence from every indicator in the score above, which is a \
         hand-anchored judgement. <b>It is deliberately not part of the composite.</b> If it disagrees with \
         the score, that disagreement is the point: the two measure different things and neither is a \
         forecast. Critical values are simulated here rather than taken from the published table, so treat \
         them as indicative.</p></div>",
        col = colour,
        stat = e.statistic,
        sig = esc(&e.significance),
        p95 = e.critical.p95,
        ws = esc(&e.window_start_date),
        we = esc(&e.window_end_date),
        n = e.observations
    )
}

/// The sub-questions, as their own card.
///
/// WHY THIS CARD EXISTS. The composite is a weighted mean over indicators that answer
/// five DIFFERENT questions, and those questions can disagree by tens of points —
/// measured 2026-09-26: strain 54.3 against pricing 25.2, blended into 40.2. Averaging
/// a precondition (strain) with its own downstream realisation (pricing) means a
/// clearly-present precondition reads as "middle range" for as long as the realisation
/// has not happened. This card shows the disagreement instead of hiding it inside one
/// number.
///
/// Each group is renormalized over its OWN available weight, so `coverage` here is
/// per-question: a group with a dead source shows reduced coverage rather than a
/// confident score. `buildout` currently demonstrates this (grid_cancellations is the
/// missing source).
///
/// Returns an empty string when there are no sub-scores, so the page does not gain an
/// empty card on a config that predates the feature.
fn sub_questions_card(r: &Report) -> String {
    if r.sub_scores.is_empty() {
        return String::new();
    }

    let label_for = |key: &str| -> String {
        r.sub_question_labels
            .iter()
            .find(|(k, _, _, _)| k == key)
            .map(|(_, _, label, _)| label.clone())
            .unwrap_or_else(|| key.to_string())
    };
    let role_for = |key: &str| -> String {
        r.sub_question_labels
            .iter()
            .find(|(k, _, _, _)| k == key)
            .map(|(_, _, _, role)| role.clone())
            .unwrap_or_default()
    };

    let mut rows = String::new();
    for s in &r.sub_scores {
        // A dead group must READ as unmeasured, never as 0 — the same rule the
        // composite follows.
        let (cell, cls) = match s.score {
            Some(v) => (format!("{:.1}", v), ""),
            None => (
                "<span class='nd'>not measured</span>".to_string(),
                " class='nd-group'",
            ),
        };
        // Coverage only warrants comment when it is degraded, so the common case stays
        // uncluttered.
        let cov = if s.coverage >= 0.999 {
            format!("{}/{}", s.measured, s.total)
        } else {
            format!(
                "{}/{} <span class='nd'>cov {:.0}%</span>",
                s.measured,
                s.total,
                s.coverage * 100.0
            )
        };
        rows.push_str(&format!(
            "<tr{cls}><td class='id'>{label}</td><td class='num'>{cell}</td>\
             <td class='num'>{w:.0}</td><td class='num'>{cov}</td><td>{role}</td></tr>",
            cls = cls,
            label = esc(&label_for(&s.key)),
            cell = cell,
            w = s.weight,
            cov = cov,
            role = esc(&role_for(&s.key)),
        ));
    }

    format!(
        r##"<div class="card">
  <h3 style="margin-top:0;font-size:15px">By question — the composite, taken apart</h3>
  <p style="margin:0 0 8px;font-size:13px;line-height:1.6">
    The score above is one number averaged across <b>five different questions</b>. They can
    disagree, and when they do the average hides it. Each row below re-scores the same readings
    over just that question, and each is renormalized over its <b>own</b> available weight — so a
    question with a missing source shows reduced coverage rather than a confident score.
  </p>
  <table class="subq">
    <thead><tr><th>Question</th><th>Score</th><th>Weight</th><th>Measured</th><th>What it asks</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
  <p class="mut" style="margin:10px 0 0;font-size:12px">
    These rows do <b>not</b> feed back into the composite ({composite:.1}) — it is byte-identical
    with and without them. They are a second view of the same readings, not a second input to the
    same number. Where they disagree, the gap is the finding: this report cannot tell you which
    question will turn out to have been the right one to ask.
  </p>
</div>

"##,
        rows = rows,
        composite = r.composite,
    )
}

/// The per-company exposure table.
///
/// Three distinct absent-value states are rendered differently, because
/// conflating them would be false: "not disclosed at all" (MSFT has no purchase
/// obligation concept), "disclosed but stale" (AMZN's latest figure is 810 days
/// old), and "not applicable". None is ever shown as 0.00.
fn exposure_card(r: &Report) -> String {
    if r.exposure.is_empty() {
        return String::new();
    }
    let mut rows = String::new();
    for (i, e) in r.exposure.iter().enumerate() {
        let cell = |v: Option<f64>| match v {
            Some(x) => format!("{:.2}", x),
            None => "<span class='nd'>not disclosed</span>".to_string(),
        };
        rows.push_str(&format!(
            "<tr><td class='num'>{rank}</td><td class='id'>{t}</td>\
             <td class='num'>{debt}</td><td class='num'>{near}</td><td class='num'>{lease}</td>\
             <td class='num'>{comm}</td><td class='num'>{rpo}</td></tr>",
            rank = i + 1,
            t = esc(&e.ticker),
            debt = cell(e.debt_to_cfo),
            near = cell(e.near_term_to_cfo),
            lease = cell(e.lease_to_cfo),
            comm = cell(e.commitments_to_cfo),
            rpo = cell(e.rpo_to_revenue),
        ));
        // Notes go in their OWN row directly beneath the company, so each caveat
        // stays attached to the figures it qualifies. Emitting them as a div
        // inside tbody is invalid nesting and browsers hoisted them above the
        // whole table, separating every caveat from its row.
        if !e.notes.is_empty() {
            let items: String = e
                .notes
                .iter()
                .map(|n| format!("<li>{}</li>", esc(n)))
                .collect();
            rows.push_str(&format!(
                "<tr class='exp-nr'><td></td><td colspan='6'><div class='exp-note'>\
                 <span class='exp-nh'>{} caveats:</span><ul>{}</ul></div></td></tr>",
                esc(&e.ticker),
                items
            ));
        }
    }
    format!(
        "<div class='card exp'><h3 style='margin-top:0;font-size:15px'>Who is most exposed</h3>\
         <p style='margin:0 0 10px;font-size:13px'>Ratios to operating cash flow, most exposed first. \
         This answers a different question from the score above &mdash; who carries the risk, rather than how \
         bubble-like the configuration is &mdash; so it is <b>never folded into the composite</b>.</p>\
         <div class='scrollx'><table class='exp'><thead><tr><th>#</th><th>Company</th><th>LT&nbsp;notes/CFO</th>\
         <th>due&nbsp;&lt;1y/CFO</th><th>leases/CFO</th><th>commitments/CFO</th>\
         <th>RPO/revenue</th></tr></thead><tbody>{rows}</tbody></table></div>\
         <p class='mut' style='margin:12px 0 0;font-size:12px'>A missing figure is <b>named</b>, never shown as \
         0.00: an absent disclosure is not a small number. Near-term debt is the &ldquo;who is tested first&rdquo; \
         column, and for this cohort it is small for every company, so a maturity wall is not the \
         mechanism in this cycle &mdash; the unconditional commitments are.</p>\
         <p class='mut' style='margin:8px 0 0;font-size:12px'><b>The first column is NOT total debt.</b> \
         It is long-term notes payable (Oracle files this as <code>LongTermNotesPayable</code>; other filers \
         as <code>LongTermDebtNoncurrent</code>) over trailing-twelve-month cash flow, so it EXCLUDES the \
         current portion &mdash; about 6% of Oracle&rsquo;s borrowing, whose total combined debt is nearer \
         $129.5bn than $122.3bn. Two definitions must not share one name: quote the tag with the number, \
         and do not compare this column against a total-debt figure for the same company.</p></div>",
        rows = rows
    )
}

/// One block of the plain-English summary.
fn layman_block(title: &str, body: &str) -> String {
    format!(
        "<div class='lm-block'><div class='lm-h'>{}</div><div class='lm-b'>{}</div></div>",
        esc(title),
        esc(body)
    )
}

fn dir_color(d: &str) -> &'static str {
    match d {
        "rising" => "#ef6c00",
        "falling" => "#2e7d32",
        _ => "#616161",
    }
}

/// The composite trend chart. Delegates to `report::charts`, which draws it on a
/// FIXED 0-100 scale with the phase bands shaded — auto-scaling to the data range
/// would make a two-point move look dramatic, which is the classic way a chart
/// misleads.
fn sparkline(points: &[crate::model::TrendPoint], _limit: usize) -> String {
    crate::report::charts::composite_chart(points)
}

#[allow(dead_code)]
fn sparkline_legacy(points: &[crate::model::TrendPoint], limit: usize) -> String {
    if points.len() < 2 {
        return "<div class='spark-empty'>Not enough recorded runs yet to draw a trend. A line \
                needs at least two dated runs; re-running the tool on a later day adds one.</div>"
            .to_string();
    }
    let pts: Vec<&crate::model::TrendPoint> = points.iter().rev().take(limit).rev().collect();
    let w = 900.0f64;
    let h = 120.0f64;
    // Scale the y-axis to the data with padding, but never to a zero-height
    // range: if every run has the same score the line is drawn mid-height.
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for p in &pts {
        lo = lo.min(p.composite);
        hi = hi.max(p.composite);
    }
    let (lo, hi) = if (hi - lo).abs() < 0.5 {
        ((hi - 5.0).max(0.0), (hi + 5.0).min(100.0))
    } else {
        ((lo - 2.0).max(0.0), (hi + 2.0).min(100.0))
    };
    let span = (hi - lo).max(1e-6);
    let n = pts.len();
    let x_at = |i: usize| -> f64 {
        if n == 1 {
            w / 2.0
        } else {
            i as f64 / (n - 1) as f64 * w
        }
    };
    let y_at = |v: f64| -> f64 { h - ((v - lo) / span) * h };

    let mut poly = String::new();
    for (i, p) in pts.iter().enumerate() {
        poly.push_str(&format!("{:.1},{:.1} ", x_at(i), y_at(p.composite)));
    }

    // Phase guide lines, so the shape can be read against the documented bands.
    let mut guides = String::new();
    for v in [35.0f64, 55.0, 75.0] {
        if v > lo && v < hi {
            let y = y_at(v);
            guides.push_str(&format!(
                "<line x1='0' y1='{y:.1}' x2='{w:.1}' y2='{y:.1}' stroke='#ccc' stroke-width='1' \
                 stroke-dasharray='3 4'/><text class='ax' x='2' y='{ty:.1}' font-size='9'>{v:.0}</text>",
                y = y,
                w = w,
                ty = y - 2.0,
                v = v
            ));
        }
    }

    // Mark the newest point.
    let last = pts.last().unwrap();
    let lx = x_at(n - 1);
    let ly = y_at(last.composite);

    format!(
        r##"<svg viewBox="-2 -2 904 {vh}" width="100%" height="{vh}" role="img" aria-label="composite score over recorded runs">
  {guides}
  <polyline fill="none" stroke="#1a73e8" stroke-width="2.5" points="{poly}"/>
  <circle cx="{lx:.1}" cy="{ly:.1}" r="4.5" fill="#1a73e8"/>
  <text x="{lx:.1}" y="{ty:.1}" font-size="11" fill="#1a73e8" text-anchor="end">{val:.1}</text>
</svg>"##,
        vh = h + 4.0,
        guides = guides,
        poly = poly.trim(),
        lx = lx,
        ly = ly,
        ty = (ly - 8.0).max(10.0),
        val = last.composite
    )
}

/// A multi-run dashboard: the series over time plus every recorded run.
///
/// This is the landing page of the served site. It is deliberately separate from
/// the per-run report: the report is a snapshot of one day, the dashboard is the
/// history of snapshots.
///
/// `latest` is the newest full report, used only for its plain-English framing.
/// `None` is legitimate (no report generated yet) and the page says so rather
/// than rendering a hollow shell.
///
/// `have_page` reports whether a full report page exists for a given date. A
/// date without one is rendered as plain text, never as a link — a link to a
/// file that does not exist is exactly the kind of false claim this project
/// exists to avoid.
pub fn render_dashboard(
    points: &[crate::model::TrendPoint],
    latest: Option<&Report>,
    sparkline_points: usize,
    have_page: &dyn Fn(&str) -> bool,
) -> String {
    // THE LINE SPANS THE MODEL, NOT JUST THE MARKET, AND IT MUST SAY SO.
    //
    // Measured 2026-11-11: this chart is one continuous line labelled "score over recorded runs" and the
    // page mentioned methodology nowhere, while the archive behind it holds eleven versions. The report
    // itself refuses that comparison in prose ("a composite from one methodology version and a composite
    // from another are two DIFFERENT INSTRUMENTS"); the dashboard drew it anyway and let a reader add
    // two points together as though they were the same instrument.
    let mut versions: Vec<&str> = points
        .iter()
        .map(|p| {
            if p.methodology_version.is_empty() {
                "1.0"
            } else {
                p.methodology_version.as_str()
            }
        })
        .collect();
    versions.sort_unstable();
    versions.dedup();
    let methodnote = if versions.len() > 1 {
        format!(
            "THIS LINE CROSSES {} METHODOLOGY VERSIONS ({}), so a step in it may be the MODEL \
             changing rather than the market. Read the shape, not the difference between two points.",
            versions.len(),
            versions.join(" → ")
        )
    } else {
        String::new()
    };

    let series = sparkline(points, sparkline_points);

    let mut rows = String::new();
    for p in points.iter().rev() {
        // Per-indicator movement against the immediately preceding run, shown so
        // the table answers "what changed" without opening each report.
        let prev = points
            .iter()
            .filter(|q| q.date < p.date)
            .max_by(|a, b| a.date.cmp(&b.date));
        let mut chips = String::new();
        if let Some(q) = prev {
            let mut moved: Vec<(&String, f64)> = p
                .stresses
                .iter()
                .filter_map(|(k, v)| q.stresses.get(k).map(|old| (k, v - old)))
                .collect();
            moved.sort_by(|a, b| {
                b.1.abs()
                    .partial_cmp(&a.1.abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            for (k, d) in moved.into_iter().take(3) {
                if d.abs() < 0.5 {
                    continue;
                }
                // A CLASS, not an inline colour: an inline style beats any rule, so the
                // dark-mode media query could not reach these and they rendered at 3.08:1
                // (light) and 3.39:1 (dark). See .chip-up / .chip-down.
                let cls = if d > 0.0 { "chip-up" } else { "chip-down" };
                chips.push_str(&format!(
                    "<span class='chip {cls}'>{id} {d:+.1}</span>",
                    cls = cls,
                    id = esc(k),
                    d = d
                ));
            }
        }
        rows.push_str(&format!(
            "<tr><td>{datelink}</td><td class='num'>{comp:.1}</td>\
             <td class='num'>{cov:.0}%</td><td><span class='phase' style='background:{col};color:{tcol}'>{ph}</span></td>\
             <td class='chips'>{chips}</td></tr>",
            datelink = if have_page(&p.date) {
                format!(
                    "<a href='{}.html'>{}</a>",
                    esc(&p.date),
                    esc(&p.date)
                )
            } else {
                // No page for this date: show the date as plain text and say
                // why, rather than emitting a link that would 404.
                format!(
                    "{} <span class='dt' title='no archived report page for this date'>(summary only)</span>",
                    esc(&p.date)
                )
            },
            comp = p.composite,
            cov = p.coverage * 100.0,
            col = phase_color(&p.phase),
            tcol = phase_text_color(&p.phase),
            ph = esc(&p.phase),
            chips = chips
        ));
    }

    let body_rows = if rows.is_empty() {
        "<tr><td colspan='5' class='dt'>No runs recorded yet. Run the tool once and this page will \
         fill in.</td></tr>"
            .to_string()
    } else {
        rows
    };

    // Per-indicator charts: one per measurement that appears anywhere in the
    // archive, using the newest run's label for the title.
    let mut ids: Vec<String> = Vec::new();
    for p in points.iter().rev() {
        for k in p.stresses.keys() {
            if !ids.contains(k) {
                ids.push(k.clone());
            }
        }
    }
    ids.sort();
    let label_for = |id: &str| -> String {
        latest
            .and_then(|r| r.indicators.iter().find(|i| i.id == id))
            .map(|i| i.label.clone())
            .unwrap_or_else(|| id.to_string())
    };
    let mut ind_charts = String::new();
    for id in &ids {
        ind_charts.push_str(&format!(
            "<div class='ind-chart'><div class='ind-h'>{label}</div><div class='ind-id'>{id}</div>             {chart}</div>",
            label = esc(&label_for(id)),
            id = esc(id),
            chart = crate::report::charts::indicator_chart(points, id, &label_for(id))
        ));
    }
    if ind_charts.is_empty() {
        ind_charts =
            "<p class='chart-empty'>No measurements have been recorded yet.</p>".to_string();
    }

    let headline = latest
        .map(|r| {
            format!(
                "<div class='card'><h3 style='margin-top:0;font-size:15px'>Latest reading ({date})</h3>\
                 <div class='score'>{score:.1}<small>/100 stress</small></div>\
                 <div style='margin:8px 0'><span class='phase' style='background:{col};color:{tcol}'>{ph}</span></div>\
                 <p class='lm-b' style='margin:10px 0 0'>{plain}</p></div>",
                date = esc(&r.generated_at),
                score = r.composite,
                col = phase_color(&r.phase),
                tcol = phase_text_color(&r.phase),
                ph = esc(&r.phase),
                plain = esc(&r.layman.direction_of_travel)
            )
        })
        .unwrap_or_else(|| {
            "<div class='card'><h3 style='margin-top:0;font-size:15px'>Latest reading</h3>\
             <p class='dt'>No report has been generated yet. Run <code>bubble-watch report</code> \
             and this page will show the current reading.</p></div>"
                .to_string()
        });

    // REPORTED BUT NOT COUNTED.
    //
    // The dashboard is a SCORED-indicator summary: the archive stores only scored stresses, so a
    // weight-0 channel has never had anywhere to appear. Measured 2026-10-17: `public_attention` had
    // been invisible on this page since the day it was added, and the two channels added that morning
    // (the debt-funded builders' drawdown and data-centre withdrawal coverage) were likewise absent --
    // even though the borrowers series read -56.7% below its own 52-week highs while the scored
    // `credit_hy` read a calm 3.23%. A reader of the dashboard could see the calm number and not the
    // contradiction.
    //
    // These are rendered in their OWN card, explicitly labelled, because the failure mode to avoid is
    // not "showing an unscored number" -- it is showing an unscored number in a way that lets someone
    // read it as an input. The heading, the badge and the footnote all say the same thing three times.
    let mut unscored_rows = String::new();
    if let Some(r) = latest {
        for i in &r.indicators {
            if i.weight != 0.0 || i.reading.stress().is_none() {
                continue;
            }
            let value = i
                .reading
                .value()
                .map(|v| format!("{:+.1}", v))
                .unwrap_or_else(|| "—".into());
            unscored_rows.push_str(&format!(
                "<tr><td>{label}</td><td class='num'>{value}</td><td class='dt'>{unit}</td></tr>",
                label = esc(&i.label),
                value = value,
                unit = esc(i.reading.unit().unwrap_or("")),
            ));
        }
    }
    let unscored = if unscored_rows.is_empty() {
        String::new()
    } else {
        format!(
            "<div class='card'><h3 style='margin-top:0;font-size:15px'>Reported but NOT counted              <span class='phase' style='background:#6b6b6b;color:#fff'>weight 0</span></h3>\
             <p class='dt' style='margin:0 0 10px'>These channels are MEASURED AND DISPLAYED but carry \
             zero weight: they are excluded from the score above and from its coverage, and they cannot \
             move either. They are here because a channel that is only visible in a file nobody opens \
             is not really reported. They acquire weight only if a pre-registered lead/lag test passes \
             — the sibling sentiment channel was tested that way and FAILED (peak at lag +7, p = 0.36), \
             so the honest status for every series below is UNPROVEN, not 'not yet counted'.</p>\
             <table><thead><tr><th>Channel</th><th>Reading</th><th>Unit</th></tr></thead>\
             <tbody>{rows}</tbody></table></div>",
            rows = unscored_rows
        )
    };

    format!(
        r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>bubble-watch — history</title>
<style>
:root {{ color-scheme: light dark; }}
* {{ box-sizing: border-box; }}
body {{ margin:0; padding:28px; font:14px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;
  background:#fafafa; color:#1a1a1a; max-width:1100px; }}
@media (prefers-color-scheme: dark) {{ body {{ background:#121212; color:#e8e8e8; }}
  table {{ border-color:#333 !important; }} th {{ background:#1e1e1e !important; }}
  td, th {{ border-color:#2a2a2a !important; }} .card {{ background:#1a1a1a !important; border-color:#2e2e2e !important; }}
  .spark-empty {{ background:#1e1e1e !important; color:#aaa !important; }}
  /* Chart text and band fills. Scoped to the band class: an unscoped
     `svg rect` rule here also dimmed the movement-chart bars to near-invisible. */
  svg .band {{ opacity:.22; }}
  svg .ax {{ fill:#bbbbbb; }}
  svg .barlab {{ fill:#dddddd; }}
  svg .gapnote {{ fill:#d7a98c; }}
  svg .latest {{ fill:#c9a7e0; }} }}
h1 {{ font-size:20px; margin:0 0 2px; }}
.sub {{ color:#6b6b6b; font-size:12px; margin-bottom:20px; }}
.card {{ background:#fff; border:1px solid #e2e2e2; border-radius:8px; padding:18px; margin-bottom:18px; }}
.score {{ font-size:44px; font-weight:700; line-height:1; letter-spacing:-1px; }}
.score small {{ font-size:15px; font-weight:400; color:#6b6b6b; }}
.phase {{ display:inline-block; padding:2px 9px; border-radius:999px; color:#fff; font-weight:600; font-size:11px; text-transform:uppercase; letter-spacing:.5px; }}
table {{ border-collapse:collapse; width:100%; font-size:13px; }}
th {{ text-align:left; background:#f2f2f2; padding:8px; border-bottom:1px solid #ddd; font-size:11px; text-transform:uppercase; letter-spacing:.4px; color:#666; }}
td {{ padding:8px; border-bottom:1px solid #eee; vertical-align:middle; }}
td.num {{ text-align:right; font-variant-numeric:tabular-nums; white-space:nowrap; }}
td.dt {{ color:#555; font-size:12px; overflow-wrap:anywhere; }}
/* Provenance endpoints are long unbroken URLs; without this the table is forced
   wider than the page and clips instead of wrapping. */
.prov {{ overflow-wrap:anywhere; }}
td.chips {{ font-size:11.5px; }}
.chip {{ display:inline-block; margin-right:7px; white-space:nowrap; font-variant-numeric:tabular-nums; }}
.chip-up {{ color:#a84800; }}    /* was #ef6c00 = 3.08:1 on white */
.chip-down {{ color:#2e7d32; }}
a {{ color:#1a73e8; text-decoration:none; font-weight:600; }}
a:hover {{ text-decoration:underline; }}
.lm-b {{ font-size:13.5px; line-height:1.55; }}
.spark-empty {{ font-size:12.5px; color:#777; background:#f7f7f7; border-radius:4px; padding:9px 11px; margin:0; }}
code {{ background:#f1f1f1; padding:1px 5px; border-radius:3px; font-size:12.5px; }}
.disc {{ color:#6b6b6b; font-size:12px; border-top:1px solid #e2e2e2; padding-top:12px; }}
/* Falsification panel. Colour-coded by verdict so the AGAINST rows are
   impossible to miss, since they are the ones a reader most needs to see. */
.card.fals {{ border-left:4px solid #2e7d32; }}
table.ftab {{ margin:0; }}
table.ftab td {{ border-bottom:1px solid #eee; padding:9px 8px; vertical-align:top; }}
td.f-mark {{ font-weight:700; font-size:10.5px; letter-spacing:.5px; white-space:nowrap; width:74px; }}
tr.f-counter td.f-mark {{ color:#2e7d32; }}
tr.f-forb td.f-mark {{ color:#a84800; }}
tr.f-uninf td.f-mark {{ color:#888888; }}
tr.f-counter {{ background:rgba(46,125,50,.05); }}
.f-q {{ font-weight:600; font-size:13px; }}
.f-r {{ font-size:12.5px; color:#333; margin-top:2px; }}
.f-d {{ font-size:11.5px; color:#777; margin-top:4px; line-height:1.5; }}
.card.expl {{ border-left:4px solid #1a73e8; }}
details.tech {{ margin-top:10px; font-size:12px; }}
details.tech summary {{ cursor:pointer; color:#777; }}
details.tech .f-d {{ margin-top:6px; padding:8px 10px; background:#f7f7f7; border-radius:4px; }}
@media (prefers-color-scheme: dark) {{ details.tech .f-d {{ background:#1e1e1e; }} }}
.expl-stat {{ font-size:36px; font-weight:700; line-height:1; letter-spacing:-1px; margin-bottom:4px; }}
.card.exp {{ border-left:4px solid #6a1b9a; }}
.card.judg {{ border-left:4px solid #5f6368; }}
table.jtab td {{ border-bottom:1px solid #eee; padding:10px 8px; vertical-align:top; }}
.j-claim {{ font-weight:600; font-size:13px; }}
.j-meta {{ font-size:10.5px; text-transform:uppercase; letter-spacing:.4px; color:#888; margin:2px 0 5px; }}
.j-ev, .j-fal {{ font-size:12px; color:#444; margin-top:4px; line-height:1.5; }}
.j-fal {{ color:#7a3e12; }}
tr.j-sup {{ background:rgba(239,108,0,.05); }}
tr.j-aga {{ background:rgba(46,125,50,.06); }}
@media (prefers-color-scheme: dark) {{
  table.jtab td {{ border-color:#2a2a2a; }}
  .j-ev {{ color:#ccc; }} .j-fal {{ color:#e0a878; }}
}}
.nd {{ color:#b3261e; font-size:11px; font-style:italic; }}
@media (prefers-color-scheme: dark) {{
  table.ftab td {{ border-color:#2a2a2a; }}
  .f-r {{ color:#ddd; }}
  tr.f-counter {{ background:rgba(46,125,50,.12); }}
}}
svg .ax {{ fill:#5f5f5f; }}
svg .band {{ opacity:1; }}
svg .barlab {{ fill:#3c3c3c; }}
svg .gapnote {{ fill:#7a5c4a; }}
svg .latest {{ fill:#6a1b9a; }}
.chart-empty {{ font-size:12.5px; color:#6b6b6b; background:#f7f7f7; border-radius:4px; padding:9px 11px; margin:0; }}

/* DASHBOARD DARK MODE — measured, same treatment as the report's.
   This page has its OWN stylesheet, so fixing the report did not fix it: a scan of
   the served dashboard found 4 failing elements in light and 6 in dark. */
@media (prefers-color-scheme: dark) {{
  .sub, .chart-empty, .ind-id, td.dt, .exp-note, .f-d, details.tech summary,
  .prov, .lbl, li, p {{ color:#b0b0b0; }}
  .disc {{ color:#b0b0b0; }}
  th {{ background:#1e1e1e; color:#d0d0d0; border-color:#333; }}
  a {{ color:#8ab4f8; }}
  .chip-up {{ color:#ffb74d; }}
  .chip-down {{ color:#81c784; }}
  .score small {{ color:#b0b0b0; }}
  .chart-empty {{ background:#1e1e1e; }}
}}
.ind-chart {{ border-top:1px solid #eee; padding-top:10px; margin-top:12px; }}
.ind-chart:first-child {{ border-top:0; margin-top:0; padding-top:0; }}
.ind-h {{ font-size:12.5px; font-weight:600; color:#333; }}
.ind-id {{ font-size:10.5px; color:#6b6b6b; font-family:ui-monospace,SFMono-Regular,Menlo,monospace; margin-bottom:2px; }}
@media (prefers-color-scheme: dark) {{
  .ind-chart {{ border-color:#2a2a2a; }}
  .ind-h {{ color:#ddd; }}
  /* .ind-id is declared ABOVE this block, so a rule here would be overridden by the
     later plain declaration — it must come after, or use !important. This was the last
     measured failure (3.27:1): my first dashboard dark block sits before .ind-id. */
  .ind-id {{ color:#b0b0b0; }}
  .chart-empty {{ background:#1e1e1e !important; color:#a8a8a8 !important; }}
}}
</style></head><body>

<h1>AI Bubble Watch — history</h1>
<div class="sub">{n} recorded run(s) · newest {newest} · bubble-watch {ver}</div>

{headline}
{unscored}

<div class="card">
  <h3 style="margin-top:0;font-size:15px">Score over recorded runs</h3>
  {series}
  <p class="mut" style="margin:10px 0 0;font-size:12px">The shaded bands are the documented phases
  (early below 35, mid 35–55, late 55–75, critical above 75). A small move looks small rather than
  being stretched to fill the chart, and these are comparisons of measured state, not a forecast.
  <b>{methodnote}</b></p>
</div>

<div class="card">
  <h3 style="margin-top:0;font-size:15px">Each measurement over time</h3>
  <p class="dt" style="margin:0 0 6px">Every scored measurement, on its own fixed 0-100 anchor scale. A line
  breaks wherever a measurement is missing — it is never drawn across a gap or plotted as zero.
  A gap in the credit lines means FRED did not answer, not that credit was calm.</p>
  {ind_charts}
</div>

<div class="card">
  <h3 style="margin-top:0;font-size:15px">All recorded runs</h3>
  <p class="dt" style="margin:0 0 10px">One row per day. The right-hand column shows the largest
  changes in the individual measurements since the previous run.</p>
  <table>
    <thead><tr><th>Date</th><th>Score</th><th>Coverage</th><th>Phase</th><th>Biggest changes</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
</div>

<p class="disc"><b>This is a state descriptor, not a forecast and not investment advice.</b>
It reports where a set of published measurements sit relative to documented historical reference
points, and it says so plainly when it cannot measure something. Unavailable measurements are
never imputed or defaulted to zero — they are reported as gaps. State extremity carries no
timing information.</p>
</body></html>"##,
        n = points.len(),
        newest = esc(points.last().map(|p| p.date.as_str()).unwrap_or("—")),
        ver = esc(super::VERSION),
        headline = headline,
        unscored = unscored,
        series = series,
        ind_charts = ind_charts,
        rows = body_rows
    )
}

/// A minimal index of the served site, written alongside the dashboard so the
/// directory can also be browsed directly as static files.
pub fn render_index() -> String {
    "<!DOCTYPE html><html lang='en'><head><meta charset='utf-8'>\
     <meta name='viewport' content='width=device-width,initial-scale=1'>\
     <title>bubble-watch</title><style>body{font:14px/1.6 -apple-system,BlinkMacSystemFont,\"Segoe UI\",Roboto,sans-serif;\
     max-width:640px;margin:60px auto;padding:0 24px;color:#1a1a1a}a{color:#1a73e8}</style></head><body>\
     <h1>AI Bubble Watch</h1>\
     <ul><li><a href='dashboard.html'>History and trends</a> — the score over time, one row per day</li>\
     <li><a href='latest.html'>Latest full report</a> — the complete current reading with provenance</li></ul>\
     <p class='mut' style='font-size:12.5px'>A state descriptor, not a forecast and not investment advice.</p>\
     </body></html>"
        .to_string()
}

/// The direction-of-travel card. Three honest states: a delta, a refusal with a
/// reason, or no history yet — never a blank panel.
fn trend_card(r: &Report) -> String {
    let series = sparkline(&r.trend.points, 30);

    let mut rows = String::new();
    for p in r.trend.points.iter().rev().take(14).rev() {
        rows.push_str(&format!(
            "<tr><td class='num'>{date}</td><td class='num'>{comp:.1}</td><td class='num'>{cov:.0}%</td><td>{ph}</td></tr>",
            date = esc(&p.date),
            comp = p.composite,
            cov = p.coverage * 100.0,
            ph = esc(&p.phase)
        ));
    }
    let table = if rows.is_empty() {
        "<p class='spark-empty'>No runs recorded yet.</p>".to_string()
    } else {
        format!(
            "<table style='margin-top:12px'><thead><tr><th>Date</th><th>Score</th><th>Coverage</th><th>Phase</th></tr></thead><tbody>{}</tbody></table>",
            rows
        )
    };

    let body = match &r.trend.delta {
        Some(d) => {
            let mut ind_rows = String::new();
            for i in &d.indicators {
                let (then, now) = stress_pair(i.baseline_stress, i.current_stress);
                ind_rows.push_str(&format!(
                    "<tr><td class='id'>{id}</td><td class='num'>{then}</td><td class='num'>{now}</td>\
                     <td class='num stress' style='color:{col}'>{delta}</td><td style='color:{col}'>{dir}</td></tr>",
                    id = esc(&i.id),
                    then = then,
                    now = now,
                    delta = if i.delta.abs() < 1e-9 {
                        "+0.0".to_string()
                    } else {
                        format!("{:+.1}", i.delta)
                    },
                    col = dir_color(i.direction.as_str()),
                    dir = esc(i.direction.as_str())
                ));
            }
            let ind_table = if ind_rows.is_empty() {
                "<p class='spark-empty'>No indicator was scored on both runs, so no per-measurement \
                 change can be shown. A missing measurement is never treated as a change of zero.</p>"
                    .to_string()
            } else {
                format!(
                    "<table style='margin-top:12px'><thead><tr><th>Indicator</th><th>Then</th><th>Now</th><th>Change</th><th>Direction</th></tr></thead><tbody>{}</tbody></table>",
                    ind_rows
                )
            };
            let phase_note = if d.phase_changed {
                format!(
                    "<div class='note' style='margin-top:10px'>The phase label changed: <b>{}</b> → <b>{}</b>.</div>",
                    esc(&d.phase_then),
                    esc(&d.phase_now)
                )
            } else {
                String::new()
            };
            // Movement chart: bars from the previous reading to the current one.
            let chart_deltas: Vec<(String, String, f64, f64)> = d
                .indicators
                .iter()
                .map(|i| (i.id.clone(), i.label.clone(), i.delta, i.current_stress))
                .collect();
            let movement = crate::report::charts::movement_chart(&chart_deltas, d.elapsed_days);
            format!(
                "<p style='margin:0 0 4px'>Against the baseline of <b>{date}</b>, <b>{days:.0} day(s)</b> ago: \
                 the score moved <b style='color:{col}'>{delta:+.1}</b> and is now \
                 <b>{dir}</b>. Baseline weighted coverage was {bcov:.0}% against {ccov:.0}% today, within the \
                 comparability tolerance — without that guarantee no comparison would be shown at all.</p>\
                 {phase_note}<div style='margin-top:12px'>{movement}</div>{ind_table}",
                date = esc(&d.baseline_date),
                days = d.elapsed_days,
                col = dir_color(d.direction.as_str()),
                delta = d.composite_delta,
                dir = esc(d.direction.as_str()),
                bcov = d.baseline_coverage * 100.0,
                ccov = r.coverage * 100.0,
                phase_note = phase_note,
                movement = movement,
                ind_table = ind_table
            )
        }
        None => {
            // The plain-English narrative above already explains the refusal in
            // full. Repeating the raw technical reason here produced a wall of
            // near-identical text, so the technical detail is collapsed into a
            // footnote instead of a second paragraph.
            let raw = r.trend.reason.as_deref().unwrap_or("No reason recorded.");
            format!(
                "<details class='tech'><summary>Technical reason ({} ineligible baseline(s) rejected)</summary>\
                 <div class='f-d'>{}</div></details>",
                raw.matches("; ").count() + 1,
                esc(raw)
            )
        }
    };

    let warn = if r.trend.warnings.is_empty() {
        String::new()
    } else {
        let items: String = r
            .trend
            .warnings
            .iter()
            .map(|w| format!("<li>{}</li>", esc(w)))
            .collect();
        format!("<ul style='margin-top:10px'>{}</ul>", items)
    };

    // THE ATTRIBUTION GOES IMMEDIATELY BELOW THE HISTORY TABLE, because that table is the thing
    // a reader will misread. A climbing composite with nothing beside it reads as deteriorating
    // conditions; measured, roughly 99% of that climb in this archive is the MODEL being edited.
    // Placing the caveat anywhere else would let the table be read alone.
    let attribution = match &r.drift {
        Some(d) if !d.epochs.is_empty() => {
            let share = match d.model_share() {
                Some(s) => format!("{:.0}%", s * 100.0),
                None => "n/a".into(),
            };
            let market = if d.market_measurable {
                format!(
                    "Market movement within a single methodology averages <b>{:.2}</b> points.",
                    d.mean_market_range
                )
            } else {
                "No market movement is measurable yet — every methodology so far spans only one \
                 date, so ALL recorded change is model change."
                    .to_string()
            };
            // THE PHASE AND TIMING CROSSING GOES IN THE SAME BLOCK, because it is the consequence
            // a reader acts on. The phase label and the quoted time range are keyed to absolute
            // composite thresholds, so a model edit can move BOTH without the market moving — the
            // archive shows 'early' -> 'mid' at a methodology boundary, which halves the quoted
            // window. Saying only "the composite is model-driven" understates what that did.
            let phase_block = if d.phase_changes_at_model_boundary > 0 {
                format!(
                    "<br><b class='warnnote'>The PHASE LABEL and the TIMING OVERLAY moved with \
                     it.</b> The phase crossed {} time(s) at a methodology boundary ('{}' to '{}'), \
                     so the same market was reported as '{}' with one time range and '{}' with \
                     another — 'early' quotes 30-72 months, 'mid' quotes 15-42. <b>The window \
                     halved without the market moving.</b> The timing output is already stated to \
                     be not-a-probability and fitted on n=2; this is a different caveat: a model \
                     edit can move it, so two ranges from different methodology versions are not \
                     comparable either.",
                    d.phase_changes_at_model_boundary, d.phase_first, d.phase_last,
                    d.phase_first, d.phase_last
                )
            } else {
                String::new()
            };
            // THE BAND MARGIN goes in the same block. It answers "is the label stable?" directly,
            // against this project's OWN measured drift rather than a guess, which is the honest
            // alternative to retuning thresholds.
            let margin_block = match &r.band_margin {
                Some(m) => format!("<br><span class='mut2'>{}</span>", esc(&m.statement())),
                None => String::new(),
            };
            format!(
                "<div class='driftnote'>\
                 <b>Most of this history is the MODEL changing, not the market.</b><br>\
                 Across {} methodology version(s), model changes account for <b>{:+.1}</b> points \
                 of movement. {} Model-caused movement is roughly <b>{}</b> of the total.<br>\
                 <span class='mut2'>A composite from one methodology version and a composite \
                 from another are two DIFFERENT INSTRUMENTS, not one instrument at two times. The \
                 tool refuses that comparison everywhere else; this table is the one place it was \
                 still implied.</span>{}{}</div>",
                d.epochs.len(),
                d.model_change,
                market,
                share,
                phase_block,
                margin_block
            )
            // (band margin is rendered below, outside this match, because it also applies when the
            //  attribution is unavailable — a margin can be measured from the live composite alone)
        }
        _ => String::new(),
    };

    format!(
        "<div class='card'><h3 style='margin-top:0;font-size:15px'>Direction of travel</h3>\
         <p class='lm-b' style='margin:0 0 10px'>{plain}</p>{body}<div style='margin-top:14px'>{spark}</div>{table}{attr}{warn}\
         <p class='mut' style='margin:10px 0 0;font-size:12px'>The trend is context only. It never enters the score \
         above, because the score is what the trend is measured from.</p></div>",
        plain = esc(&r.layman.direction_of_travel),
        body = body,
        spark = series,
        table = table,
        attr = attribution,
        warn = warn
    )
}

/// The report stylesheet, as a single source of truth.
///
/// EXTRACTED SO A TEST CAN ASSERT ON IT. Both defects fixed here — a table that overflowed the
/// page by 333px and a set of muted greys below the 4.5:1 contrast floor — were invisible to the
/// suite because the CSS lived only inside one large `format!` literal. Double braces are
/// format-escapes: this string is interpolated, not emitted raw.
pub const REPORT_CSS: &str = r#"
:root {{ color-scheme: light dark; }}
* {{ box-sizing: border-box; }}
body {{ margin:0; padding:28px; font:14px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,Helvetica,Arial,sans-serif;
  background:#fafafa; color:#1a1a1a; max-width:1240px; }}
@media (prefers-color-scheme: dark) {{ body {{ background:#121212; color:#e8e8e8; }}
  table {{ border-color:#333 !important; }} th {{ background:#1e1e1e !important; }}
  td, th {{ border-color:#2a2a2a !important; }} .card {{ background:#1a1a1a !important; border-color:#2e2e2e !important; }} }}
h1 {{ font-size:20px; margin:0 0 2px; }}
.sub {{ color:#6b6b6b; font-size:12px; margin-bottom:20px; }}
.card {{ background:#fff; border:1px solid #e2e2e2; border-radius:8px; padding:18px; margin-bottom:18px; }}
.score {{ font-size:54px; font-weight:700; line-height:1; letter-spacing:-1px; }}
.score small {{ font-size:16px; font-weight:400; color:#6b6b6b; }}
.phase {{ display:inline-block; padding:3px 10px; border-radius:999px; color:#fff; font-weight:600; font-size:12px; text-transform:uppercase; letter-spacing:.5px; }}
table {{ border-collapse:collapse; width:100%; font-size:13px; }}
/* FIXED LAYOUT, SCOPED TO THE INDICATOR TABLE ONLY. Applied globally it would squash the
   sources and run-history tables, which have their own column counts. This table has six
   columns and a prose column that was pushing the page to 1,718px. */
table.ind {{ table-layout:fixed; }}
table.ind th:nth-child(1) {{ width:17%; }} table.ind th:nth-child(2) {{ width:7%; }}
table.ind th:nth-child(3) {{ width:7%; }}  table.ind th:nth-child(4) {{ width:10%; }}
table.ind th:nth-child(5) {{ width:19%; }} table.ind th:nth-child(6) {{ width:40%; }}
/* The sub-question table has FIVE columns, not six. Reusing table.ind's widths would give
   it the indicator layout and leave the last column starved, so its own widths are declared
   here. Same reason the exposure table has its own: a shared class with per-table column
   counts is the bug this pattern exists to avoid. */
table.subq {{ table-layout:fixed; }}
table.subq th:nth-child(1) {{ width:24%; }} table.subq th:nth-child(2) {{ width:9%; }}
table.subq th:nth-child(3) {{ width:9%; }}  table.subq th:nth-child(4) {{ width:14%; }}
table.subq th:nth-child(5) {{ width:44%; }}
th {{ text-align:left; background:#f2f2f2; padding:8px; border-bottom:1px solid #ddd; font-size:11px; text-transform:uppercase; letter-spacing:.4px; color:#555; }}
td {{ padding:8px; border-bottom:1px solid #eee; vertical-align:top; }}
td.num {{ text-align:right; font-variant-numeric:tabular-nums; white-space:nowrap; }}
td.id {{ font-weight:600; }}          /* was nowrap: a long indicator id forced the table past the page width */
td .lbl {{ font-weight:400; color:#6b6b6b; font-size:11px; white-space:normal; }}
td.stress {{ font-weight:700; }}
/* The VALUE column was `nowrap` and its unit text ran to 859px, which pushed the whole table to
   1,718px inside a 1,385px viewport and made the page scroll sideways on every screen. It wraps
   now; the number itself stays unbroken via the <b>. */
td.val {{ font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12px; overflow-wrap:anywhere; }}
td.val .unit {{ font-family:inherit; font-size:11px; color:#6b6b6b; }}
td.rd {{ font-size:12.5px; color:#333; overflow-wrap:anywhere; }}
td.rd .more {{ color:#6b6b6b; font-weight:600; }}
td.dt {{ color:#555; font-size:12px; overflow-wrap:anywhere; }}
.prov {{ color:#6b6b6b; font-size:11px; overflow-wrap:anywhere; }}
tr.gap {{ background:rgba(198,40,40,.06); }}
tr.gap td.stress {{ color:#b3261e; }}
tr.warn td:nth-child(2) {{ color:#a84800; font-weight:600; }}
tr.ok td:nth-child(2) {{ color:#2e7d32; }}
ul {{ margin:6px 0 0; padding-left:20px; }}
li {{ margin-bottom:4px; font-size:13px; }}
.note {{ background:#fff8e1; border-left:3px solid #f9a825; padding:10px 14px; border-radius:4px; font-size:13px; }}
.card.lm {{ border-left:4px solid #1a73e8; }}
/* The blind-spot card is deliberately visually distinct: it is not data quality,
   it is a permanent limit on what the score can mean. */
.card.blind {{ border-left:4px solid #b3261e; background:#fdf5f4; }}
@media (prefers-color-scheme: dark) {{ .card.blind {{ background:#241a1a !important; border-color:#7f3b36 !important; }} }}
.lm-intro {{ font-size:14px; margin:0 0 14px; color:#333; }}
.lm-grid {{ display:grid; gap:12px; grid-template-columns:repeat(auto-fit,minmax(300px,1fr)); }}
.lm-block {{ background:#f5f8fd; border-radius:6px; padding:11px 13px; }}
.lm-h {{ font-weight:700; font-size:12px; text-transform:uppercase; letter-spacing:.5px; color:#1557b0; margin-bottom:4px; }}
.lm-b {{ font-size:13.5px; line-height:1.55; color:#222; }}
.lm-bottom {{ margin-top:14px; padding:11px 13px; background:#eef3fb; border-radius:6px; font-size:13.5px; line-height:1.55; }}
@media (prefers-color-scheme: dark) {{
  .lm-intro {{ color:#ddd; }}
  .lm-block {{ background:#1e2733; }}
  .lm-b {{ color:#e8e8e8; }}
  .lm-bottom {{ background:#1e2733; }}
}}
.disc {{ color:#6b6b6b; font-size:12px; border-top:1px solid #e2e2e2; padding-top:12px; }}
/* Falsification panel. Colour-coded by verdict so the AGAINST rows are
   impossible to miss, since they are the ones a reader most needs to see. */
.card.fals {{ border-left:4px solid #2e7d32; }}
table.ftab {{ margin:0; }}
table.ftab td {{ border-bottom:1px solid #eee; padding:9px 8px; vertical-align:top; }}
td.f-mark {{ font-weight:700; font-size:10.5px; letter-spacing:.5px; white-space:nowrap; width:74px; }}
tr.f-counter td.f-mark {{ color:#2e7d32; }}
tr.f-forb td.f-mark {{ color:#a84800; }}
tr.f-uninf td.f-mark {{ color:#888888; }}
tr.f-counter {{ background:rgba(46,125,50,.05); }}
.f-q {{ font-weight:600; font-size:13px; }}
.f-r {{ font-size:12.5px; color:#333; margin-top:2px; }}
.f-d {{ font-size:11.5px; color:#6b6b6b; margin-top:4px; line-height:1.5; }}
.card.expl {{ border-left:4px solid #1a73e8; }}
details.tech {{ margin-top:10px; font-size:12px; }}
details.tech summary {{ cursor:pointer; color:#5f5f5f; }}
details.tech .f-d {{ margin-top:6px; padding:8px 10px; background:#f7f7f7; border-radius:4px; }}
@media (prefers-color-scheme: dark) {{ details.tech .f-d {{ background:#1e1e1e; }} }}
.expl-stat {{ font-size:36px; font-weight:700; line-height:1; letter-spacing:-1px; margin-bottom:4px; }}
.card.exp {{ border-left:4px solid #6a1b9a; }}
.card.judg {{ border-left:4px solid #5f6368; }}
table.jtab td {{ border-bottom:1px solid #eee; padding:10px 8px; vertical-align:top; }}
.j-claim {{ font-weight:600; font-size:13px; }}
.j-meta {{ font-size:10.5px; text-transform:uppercase; letter-spacing:.4px; color:#5f5f5f; margin:2px 0 5px; }}
.j-ev, .j-fal {{ font-size:12px; color:#444; margin-top:4px; line-height:1.5; }}
.j-fal {{ color:#7a3e12; }}
tr.j-sup {{ background:rgba(239,108,0,.05); }}
tr.j-aga {{ background:rgba(46,125,50,.06); }}
@media (prefers-color-scheme: dark) {{
  table.jtab td {{ border-color:#2a2a2a; }}
  .j-ev {{ color:#ccc; }} .j-fal {{ color:#e0a878; }}
}}
.nd {{ color:#b3261e; font-size:11px; font-style:italic; }}
/* FONT-SCALE INVERSION, MEASURED. The caveat container was 11.5px (inheriting the
   report's smallest muted size) while its own <li> bullets inherited 13px from the
   global `li` rule — so a sub-heading rendered SMALLER than the list it headed, and
   the label read as the least important text in the block. Both are 12.5px now;
   hierarchy comes from weight and colour, not from an inverted size. */
.exp-note {{ font-size:12.5px; color:#555; }}
.exp-nr td {{ padding-top:0; border-bottom:1px solid #eee; }}
.exp-nh {{ font-weight:600; font-size:12.5px; color:#333; }}
tr.exp-nr {{ background:rgba(179,38,30,.03); }}
.exp-note ul {{ margin:3px 0 8px; padding-left:18px; }}
.exp-note li {{ margin-bottom:3px; line-height:1.45; }}

/* THE EXPOSURE TABLE OVERFLOWED EVERY NARROW VIEWPORT. It has seven columns and no
   constraint, so below a 600px viewport it stopped shrinking at 588px and ran past
   its card, giving the whole page a horizontal scrollbar (measured: doc scrollWidth
   638 inside a 485px client width). It gets the same treatment as the indicator
   table — explicit column widths — and a scroll container so that a genuinely
   un-shrinkable row scrolls INSIDE the card instead of moving the page. */
.scrollx {{ overflow-x:auto; -webkit-overflow-scrolling:touch; }}
/* NO min-width. A floor here looked correct at full width but at a 429px card it forced the
   table to 520px, and because the caveat rows span the table they were clipped by the
   scroll container -- the notes became the one part you had to scroll sideways to read,
   which is backwards. Letting the columns shrink and the values wrap keeps the caveats
   fully readable; table-layout:fixed stops a long value from re-widening the sheet. */
table.exp {{ table-layout:fixed; }}
table.exp th:nth-child(1) {{ width:6%; }}
table.exp th:nth-child(2) {{ width:13%; }}
table.exp th:nth-child(3) {{ width:13%; }}
table.exp th:nth-child(4) {{ width:15%; }}
table.exp th:nth-child(5) {{ width:13%; }}
table.exp th:nth-child(6) {{ width:22%; }}
table.exp th:nth-child(7) {{ width:18%; }}
/* Header labels were wrapping to TWO lines each at 11px, which is what made the header
   block look oddly sized. One line each, with letter-spacing trimmed a little at narrow
   widths so adjacent labels do not run together (measured: "DEBT/CFODUE <1Y/CFO"). */
table.exp th {{ white-space:nowrap; letter-spacing:.3px; padding-left:6px; padding-right:6px; }}
@media (prefers-color-scheme: dark) {{
  table.ftab td {{ border-color:#2a2a2a; }}
  .f-r {{ color:#ddd; }}
  tr.f-counter {{ background:rgba(46,125,50,.12); }}
}}
.spark-empty {{ font-size:12.5px; color:#6b6b6b; background:#f7f7f7; border-radius:4px; padding:9px 11px; margin:0; }}
/* INLINE `style='color:…'` CANNOT BE OVERRIDDEN BY A MEDIA QUERY, so these were
   moved out of the markup into classes. An inline declaration wins on specificity,
   which meant the dark-mode block could not reach them at all. */
.mut {{ color:#6b6b6b; }}
.mut2 {{ color:#555; }}
.warnnote {{ color:#8a5a00; }}
/* The drift-attribution callout. Its colours were INLINE, which a media query
   cannot override — that is why its dark-mode text sat at 1.18:1 on a light box. */
.driftnote {{ margin-top:14px; padding:10px 12px; border-left:3px solid #b8860b;
  background:#fffbf0; font-size:12.5px; line-height:1.5; }}

/* ===========================================================================
   DARK MODE — CONSOLIDATED AND MEASURED.

   The report sets `color-scheme: light dark`, so with a dark OS preference the
   page background went dark while most components kept their light-mode values.
   MEASURED on the live DOM with a dark preference: 23 elements below the 4.5:1
   floor, including two at ~1.15:1 (light text on a cream box) and one at 1.38:1
   (dark text on a dark card) — effectively unreadable.

   The previous overrides were scattered per-component and covered only four of
   the affected rules. These are consolidated into one block, and every value
   below was contrast-checked against the darkest background it can land on.
   =========================================================================== */
@media (prefers-color-scheme: dark) {{
  /* Muted greys. In light mode #6b6b6b/#5f5f5f sit on white; on #121212 or the
     #1a1a1a card they are near-invisible, which was most of the 23 failures. */
  .sub, .disc, .f-d, .exp-note, td.dt, td.rd, .prov, .dt,
  .lbl, td .lbl, .j-meta, .j-fal, .exp-nh, .spark-empty, .chart-empty,
  details.tech summary, .exp-nr td, .nd, li {{
    color:#b0b0b0;
  }}
  .prov {{ color:#a8a8a8; }}
  .f-d {{ color:#b8b8b8; }}

  /* Table headers and the header strip. */
  th {{ background:#1e1e1e; color:#d0d0d0; border-color:#333; }}
  td {{ border-color:#2a2a2a; }}

  /* The cream "note" box (phase detail). Its BACKGROUND is light in light mode,
     so with dark text inherited it rendered light-on-light at 1.15:1. */
  .note {{ background:#2a2418; border-left-color:#8a6d1f; color:#f0e6d2; }}

  /* Plain-English blocks: heading blue #1557b0 on #1e2733 was 2.17:1
     (I darkened it for light mode and never re-checked it for dark). */
  .lm-h {{ color:#8ab4f8; }}
  .lm-block, .lm-bottom {{ background:#1e2733; }}
  .lm-intro, .lm-b {{ color:#e8e8e8; }}

  /* Verdict / status colours: the light-mode green, orange and red are too dark
     against a dark background. */
  tr.f-counter td.f-mark, tr.ok td:nth-child(2) {{ color:#81c784; }}
  tr.f-forb td.f-mark, tr.warn td:nth-child(2) {{ color:#ffb74d; }}
  tr.f-uninf td.f-mark {{ color:#b0b0b0; }}
  tr.gap td.stress, .nd {{ color:#ef9a9a; }}
  a {{ color:#8ab4f8; }}

  /* Tints keep a hint of hue but darker, so the f-mark colours above land on a
     background they were measured against. */
  tr.j-sup {{ background:rgba(239,108,0,.10); }}
  tr.j-aga {{ background:rgba(46,125,50,.12); }}
  tr.gap {{ background:rgba(198,40,40,.14); }}
  tr.exp-nr {{ background:rgba(179,38,30,.14); }}

  /* Inline greys written into the markup rather than the class rules. */
  h3, h1, h2 {{ color:#e8e8e8; }}
  .mut, .mut2 {{ color:#b0b0b0; }}
  .warnnote {{ color:#ffb74d; }}
  /* Measured leftovers on the dark cards: the score's "/100 stress" suffix and
     the value column's unit text kept their light-mode grey (3.27:1). */
  .score small {{ color:#b0b0b0; }}
  td.val .unit {{ color:#b0b0b0; }}
  /* The drift callout, now class-based so it can be reached. */
  .driftnote {{ background:#2a2418; border-left-color:#8a6d1f; color:#f0e6d2; }}
}}

/* THE ANSWER BAND — the number and its qualifiers, first thing on the page. */
.answer { display:flex; align-items:center; gap:14px; margin:14px 0 18px; padding:12px 16px;
  border:1px solid #d8d8d8; border-radius:10px; background:#fafafa; }
.answer-n { font-size:19px; font-weight:600; line-height:1; color:#555; flex:0 0 auto;
  max-width:112px; }
/* THE LABEL GOES UNDER THE NUMBER, NOT BESIDE IT. Measured 2026-12-14 by jester on the released
   page: `published index (trend only)` wrapped to FOUR lines in a 47px gutter — the separator was
   real and the layout was a ransom note. A guard that asserts text adjacency cannot see that, so the
   layout is fixed here and the guard's name no longer implies otherwise. */
.answer-n small { font-size:11px; font-weight:400; color:#888; margin-left:0; margin-top:3px;
  display:block; line-height:1.3; }
.answer-t { font-size:13px; line-height:1.5; }
/* THE PAIR OWNS ITS ROW AND ITS SIZE. Measured 2026-12-13: the index was 34px and the pair 14px,
   so the eye ranked the demoted scalar above the answer before reading a word, and a sentence had
   to argue against the typography. The hierarchy is now in the pixels: pair 22px, index 19px. */
/* THE HERO IS THE PAIR, SO IT MUST RENDER LARGER THAN THE INDEX. */
.answer-pair { font-size:22px; line-height:1.35; margin-top:2px; }
.answer-phase { font-size:13px; line-height:1.5; margin-top:8px; color:#333; }
.answer-phase .phase { font-size:11px; padding:2px 8px; border-radius:999px; color:#fff;
  font-weight:600; text-transform:uppercase; letter-spacing:.5px; background:#8a6d1f; }
.answer-phase .phase.early, .answer-phase .phase.critical { background:#b3261e; }
.answer-phase .phase.late { background:#a84800; }
.answer-blind { font-size:13px; line-height:1.5; margin-top:8px; color:#444; }
.answer-s { font-size:12px; color:#666; margin-top:6px; }
/* A CAVEAT IS FOOTNOTE-WEIGHT BY DEFINITION. Measured 2026-12-13: this line inherited the pair's
   22px and rendered larger than the phase pill, so the page shouted its provenance debt and murmured
   its reading. Measured AGAIN 2026-12-14 by jester after the first fix: at 13px in the card's own
   colour it became the darkest small text on the page, outranking "MISSING FROM THIS READING:
   nothing" — quieter in size, louder in tone. Footnote weight is 12px, grey, italic: below the blind
   mass, which is a reading, not a caveat about one. */
.nogap { font-size:12px; color:#666; font-style:italic; display:block; margin-top:6px;
  line-height:1.4; }
/* The "trend reference, not the answer" sentence is REFERENCE, not headline. It sat inside the 22px
   pair paragraph, so promoting the answer promoted the disclaimer with it. Same words, own weight. */
.answer-ref { font-size:14px; color:#555; display:block; margin-top:4px; line-height:1.45; }
@media (prefers-color-scheme: dark) {
  .answer { background:#1b1b1b; border-color:#3a3a3a; }
  .answer-n small, .answer-s { color:#aaa; }
  .answer-blind { color:#ccc; }
}
"#;

/// The stylesheet as rendered (format escapes resolved), for tests to assert against.
pub fn style_block() -> String {
    REPORT_CSS.replace("{{", "{").replace("}}", "}")
}

pub fn render(r: &Report) -> String {
    let mut rows = String::new();
    for i in &r.indicators {
        rows.push_str(&reading_row(i, r.data_quality.total_weight));
    }

    let mut gaps = String::new();
    for g in &r.data_quality.unavailable {
        gaps.push_str(&format!(
            "<li><b>{}</b> ({}% of intended weight) — {}</li>",
            esc(&g.label),
            format!("{:.0}", g.weight),
            esc(&g.reason)
        ));
    }
    // SOURCE FAILURES BELONG IN THE DOCUMENT, not only on the console — the console is not where anyone
    // reads this, and on 2026-10-16 the reason `distress_events` had been GAPping for days existed only in
    // a log line from a command the daily job does not run. Rendered into the existing list so no new
    // template placeholder is needed.
    for f in &r.failures {
        gaps.push_str(&format!(
            "<li><b>SOURCE FAILURE</b> — <code>{}</code> did not deliver: {} <i>({})</i>. A missing input, \
             not a zero: this is why an indicator above may be absent.</li>",
            esc(&f.source),
            esc(&f.reason),
            esc(&f.endpoint)
        ));
    }
    if gaps.is_empty() {
        gaps.push_str("<li>None — all configured indicators produced a reading.</li>");
    }

    let mut src_rows = String::new();
    for s in &r.sources {
        let cls = match s.status.as_str() {
            "ok" => "ok",
            "degraded" => "warn",
            _ => "gap",
        };
        src_rows.push_str(&format!(
            "<tr class='{cls}'><td>{}</td><td>{}</td><td>{}</td><td class='dt'>{}</td></tr>",
            esc(&s.name),
            esc(&s.status),
            format!("{} ok / {} failed", s.ok_count, s.failed_count),
            esc(&s.detail)
        ));
    }

    let mut caveats = String::new();
    for c in &r.caveats {
        caveats.push_str(&format!("<li>{}</li>", esc(c)));
    }

    // Plain-English summary blocks, in reading order.
    let lm_blocks = [
        layman_block("What is stretched", &r.layman.what_is_stretched),
        layman_block("What is calm", &r.layman.what_is_calm),
        // The disagreement between sub-questions, when there is one worth showing.
        // Omitted entirely when the spread is small or the label list is empty, so the
        // grid does not gain an empty cell.
        if r.layman.the_questions_disagree.is_empty() {
            String::new()
        } else {
            layman_block(
                "Where the questions disagree",
                &r.layman.the_questions_disagree,
            )
        },
        layman_block("Getting better or worse", &r.layman.direction_of_travel),
        layman_block(
            "What this could not check today",
            &r.layman.what_we_cannot_measure,
        ),
        layman_block("About timing", &r.layman.about_timing),
    ]
    .join("");

    let analog = match (r.analog.range_months, &r.analog.band) {
        (Some(rg), Some(b)) => format!(
            "Band <b>{}</b> — historically <b>{:.0}–{:.0} months</b> to a peak in the reference analogs. \
             <b>This is not a probability and not a prediction:</b> it is a comparison against {} prior \
             episodes, and state extremity is not timing.",
            esc(b),
            rg[0],
            rg[1],
            r.analog.analogs.len()
        ),
        _ => format!(
            "Not shown. {}",
            esc(r.analog.band_note.as_deref().unwrap_or("insufficient data"))
        ),
    };

    // THE ANSWER BAND. Measured 2026-11-11: the first viewport carried no figure at all — the
    // composite first appeared around word 1,164, behind an intro and a caveat wall — so a reader
    // had to work to learn the one thing the page exists to say. Everything here is a fact already in
    // the report, restated once at the top in the order a reader needs it.
    let position = match &r.attainable {
        Some(a) => format!("{:.0}% up its {:.0}-{:.0} span", a.position_pct, a.low, a.high),
        None => String::new(),
    };
    let mover = r
        .velocity
        .as_ref()
        .and_then(|v| v.movers.first())
        .map(|m| {
            // TWO QUANTITIES, ONE BARE NUMBER. Measured 2026-12-13: the hero printed
            // `gpu_rents -0.3` while the console printed `-11.0 stress (-0.31 on the score)` — the
            // same channel, a 37x difference, and the hero gave the reader no unit to tell them apart.
            format!(
                " · biggest mover: {} {:+.1} stress ({:+.2} on the index)",
                esc(&m.id),
                m.delta,
                m.contribution
            )
        })
        .unwrap_or_default();
    // THE PAIR IS THE ANSWER; THE SCALAR IS AN INDEX. Measured 2026-12-12: the headline read
    // "43.4 (mid phase), high confidence" while the two clocks underneath it read 52.8 strain and
    // 36.1 pricing — and `band_margin` said the phase label sat 8.4 points from a boundary against
    // 10.9 points of demonstrated model drift. The model already refused to call that a stable
    // classification; the largest type on the page asserted it anyway.
    let dial = |k: &str| {
        r.sub_scores
            .iter()
            .find(|s| s.key == k)
            .and_then(|s| s.score)
    };
    // READING ORDER: the no-history note is the provenance of the DIALS, so it belongs after the
    // status, not wedged between the pair and the badge — a scanning reader should meet number, then
    // status, then caveat. Defined outside the match because the answer template needs it as well.
    let provenance = dial_history_note(&r);
    let pair = match (dial("strain"), dial("pricing")) {
        (Some(st), Some(pr)) => {
            // THE GAP IS THE THESIS, SO THE PAGE MUST SAY IT. Measured 2026-12-13 after jester read
            // the page: two bold numbers and no interpretation, so the reader had to compute the whole
            // point of the app themselves — "the funding side is 16.9 points more stressed than the
            // market has priced".
            let gap = pr - st;
            let gap_sentence = if gap.abs() < 0.05 {
                "the two clocks read the same, which is itself worth noticing".to_string()
            } else if gap < 0.0 {
                format!(
                    "the funding side reads {:.1} points MORE stressed than the market has priced",
                    gap.abs()
                )
            } else {
                format!(
                    "the funding side reads {:.1} points LESS stressed than the market has priced",
                    gap.abs()
                )
            };
            // NO DIAL HISTORY YET, SAID OUT LOUD. The index carries its own range and history because
            // it has been archived for 87 days; the dials have been stored since 2026-12-13 only, so a
            // promoted quantity states that it has no provenance rather than staying silent.
            // (the no-history note is defined above and rendered after the status badge)
            format!(
                "<div class='answer-pair'>PRECONDITION <b>{st:.1}</b> — spending and balance-sheet \
                 strain, quarterly · REALISATION <b>{pr:.1}</b> — market pricing, daily · {gap_sentence}.\
                 <span class='answer-ref'>The smaller grey index beside the pair is their weighted \
                 mean and is a TREND REFERENCE, not the answer.</span></div>"
            )
        }
        _ => String::new(),
    };
    let blind = {
        let dq = &r.data_quality;
        // MASS WITHOUT IDENTITY IS NOT AN ANSWER, and two renderers of one fact is two answers:
        // measured 2026-12-13, this branch said "nothing" while the JSON headline printed -0.00%.
        // Both now read the same `GapFacts`.
        let f = crate::report::gap_facts(
            dq.total_weight,
            dq.gap_weight,
            &dq.gaps,
            dq.retired.len(),
        );
        let kind = if f.critical_dark > 1 {
            format!("CRITICAL GAPS — {} event channels are dark", f.critical_dark)
        } else if f.critical_dark == 1 {
            "CRITICAL GAP — an event channel is dark".to_string()
        } else {
            "Largest single gap".to_string()
        };
        let named = match &f.heaviest {
            Some((label, w)) => format!(
                " {}: <b>{}</b> (weight {:.1}) — {}.",
                kind,
                esc(label),
                w,
                if f.others > 0 {
                    format!("{} other gap(s) listed below", f.others)
                } else {
                    "the only gap in this reading".to_string()
                }
            ),
            None => String::new(),
        };
        if f.weight > 0.0 {
            format!(
                "<div class='answer-blind'>MISSING FROM THIS READING: <b>{:.1} of {:.0} weight \
                 ({:.2}%)</b>, plus {} retired channel(s) at weight zero by decision.{named} \
                 Coverage is not knowledge.</div>",
                f.weight, f.total, f.pct, f.retired
            )
        } else {
            format!(
                "<div class='answer-blind'>MISSING FROM THIS READING: <b>nothing</b> — all {:.0} \
                 weight answered, with {} retired channel(s) at weight zero by decision.</div>",
                f.total, f.retired
            )
        }
    };
    // A phase label is a claim with a margin. When the margin sits inside the movement the model's own
    // edits have already produced, the label is a position on a scale rather than a classification,
    // and it may not render as one.
    let (phase_hero, phase_card) = match &r.band_margin {
        Some(b) if b.fragile => (
            // THE MARGIN IS MEASURED AT A COVERAGE. Measured 2026-12-13: three runs of the same
            // archive, same day, gave 8.4 / 8.9 / 9.7 pts depending only on which sources answered.
            // Printing the distance without its condition is the same defect as the scalar it
            // replaces, one layer down.
            //
            // READING ORDER, fixed 2026-12-13 after jester read the page: the qualifier is a sentence,
            // not a headline. It follows the pair and renders as a badge plus one line, so a scanning
            // reader meets a number and a status before meeting a caveat.
            format!(
                "<div class='answer-phase'><span class='phase {cls}'>{phase}</span> \
                 <b>UNSTABLE</b> — {:.1} pts at {:.0}% coverage from the {} boundary against {:.1} \
                 pts of demonstrated model drift, so a model edit alone could move this label. The \
                 margin moves with coverage and is computed from the averaged index, not from the \
                 pair.</div>",
                b.margin,
                r.coverage * 100.0,
                esc(&b.boundary),
                b.model_drift,
                cls = esc(&r.phase),
                phase = esc(&r.phase)
            ),
            format!(
                "{} — unstable ({:.1} &lt; {:.1} drift, at {:.0}% coverage)",
                esc(&r.phase),
                b.margin,
                b.model_drift,
                r.coverage * 100.0
            ),
        ),
        _ => (format!("<b>{}</b>", esc(&r.phase)), esc(&r.phase)),
    };
    let answer = format!(
        "<div class='answer'><div class='answer-n'>{score:.1}<small>· published index (trend only)</small></div>\
         <div class='answer-t'>{pair}{phase}{blind}\
         <div class='answer-s'>coverage {cov:.0}% · confidence {conf}{mover}{position}</div>{provenance}</div></div>",
        score = r.composite,
        phase = phase_hero,
        pair = pair,
        blind = blind,
        provenance = provenance,
        cov = r.coverage * 100.0,
        conf = esc(&r.confidence),
        mover = mover,
        position = if position.is_empty() {
            String::new()
        } else {
            format!(" · {}", esc(&position))
        },
    );

    format!(
        r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>bubble-watch — {date}</title>
<style>
{css}
</style></head><body>

<h1>AI Bubble Watch</h1>
<div class="sub">generated {gen} · bubble-watch {ver}</div>
{answer}

<div class="card lm">
  <h3 style="margin-top:0;font-size:15px">Plain-English summary</h3>
  <p class="lm-intro">{lm_what}</p>
  <div class="lm-grid">
    {lm_blocks}
  </div>
  <div class="lm-bottom"><b>Bottom line.</b> {lm_bottom}</div>
</div>

<div class="card blind">
  <h3 style="margin-top:0;font-size:15px">What this report cannot see</h3>
  <p style="margin:0;font-size:13.5px;line-height:1.6">{blind}</p>
</div>

<div class="card">
  <h3 style="margin-top:0;font-size:15px">The score</h3>
  <div class="score">{score:.1}<small>/100 stress</small></div>
  <div style="margin:10px 0 4px"><span class="phase" style="background:{pcol};color:{ptxt}">{phase}</span></div>
  <p class="lm-b" style="margin:12px 0 0">{thescore}</p>
  <div class="note">{pdetail}</div>
  <div style="margin-top:16px">{gauge}</div>
  <div style="margin-top:6px;font-size:13px">{analog}</div>
  <div class="mut" style="margin-top:10px;font-size:12px">{analogcaveat}</div>
</div>

{judgcard}

{falscard}

{explcard}

{trendcard}

<div class="card">
  <h3 style="margin-top:0;font-size:15px">Headline</h3>
  <p style="margin:0">{headline}</p>
</div>

{expcard}

{subqcard}
<div class="card">
  <h3 style="margin-top:0;font-size:15px">Indicators</h3>
  <table class="ind">
    <thead><tr><th>Indicator</th><th>Weight</th><th>Stress</th><th>Contribution</th><th>Value</th><th>Reading &amp; provenance</th></tr></thead>
    <tbody>{rows}</tbody>
  </table>
</div>

<div class="card">
  <h3 style="margin-top:0;font-size:15px">Data quality — coverage {cov:.0}%</h3>
  <p style="margin:0 0 6px;font-size:13px">Unavailable indicators contribute <b>nothing</b>: they are never imputed or defaulted. The composite is renormalized over the {avail:.0} of {total:.0} weight that is actually available.</p>
  <ul>{gaps}</ul>
</div>

<div class="card">
  <h3 style="margin-top:0;font-size:15px">Sources</h3>
  <table><thead><tr><th>Source</th><th>Status</th><th>Counts</th><th>Detail</th></tr></thead><tbody>{srcrows}</tbody></table>
</div>

<div class="card">
  <h3 style="margin-top:0;font-size:15px">Caveats</h3>
  <ul>{caveats}</ul>
</div>

<p class="disc">{disc}</p>
</body></html>"##,
        css = style_block(),
        date = esc(&r.generated_at),
        gen = esc(&r.generated_at),
        ver = esc(&r.version),
        cov = r.coverage * 100.0,
        answer = answer,
        lm_what = esc(&r.layman.what_this_is),
        lm_blocks = lm_blocks,
        lm_bottom = esc(&r.layman.bottom_line),
        score = r.composite,
        thescore = esc(&r.layman.the_score),
        phase = phase_card,
        pcol = phase_color(&r.phase),
        ptxt = phase_text_color(&r.phase),
        pdetail = esc(&r.phase_detail),
        gauge = gauge(r.composite),
        analog = analog,
        analogcaveat = esc(&r.analog.caveat),
        headline = esc(&r.headline),
        trendcard = trend_card(r),
        falscard = falsifiers_card(r),
        judgcard = judgments_card(r),
        explcard = explosiveness_card(r),
        expcard = exposure_card(r),
        subqcard = sub_questions_card(r),
        blind = esc(&r.layman.known_blind_spots),
        rows = rows,
        avail = r.data_quality.available_weight,
        total = r.data_quality.total_weight,
        gaps = gaps,
        srcrows = src_rows,
        caveats = caveats,
        disc = esc(&r.disclaimer)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html_in_untrusted_text() {
        assert_eq!(esc("<script>x</script>"), "&lt;script&gt;x&lt;/script&gt;");
        assert_eq!(esc("a & b"), "a &amp; b");
    }

    #[test]
    fn phase_colors_cover_every_phase() {
        for p in ["early", "mid", "late", "critical", "unknown"] {
            assert!(!phase_color(p).is_empty());
        }
    }

    #[test]
    fn gauge_clamps_out_of_range_scores() {
        // Must not panic or emit NaN coordinates for impossible inputs.
        let g = gauge(-50.0);
        assert!(g.contains("polygon"));
        let g2 = gauge(500.0);
        assert!(g2.contains("polygon"));
        assert!(!g2.contains("NaN"));
    }

    #[test]
    fn sparkline_refuses_to_draw_a_line_from_one_point() {
        // One point cannot make a line; drawing a flat one would imply a
        // measurement of stability that was never taken.
        let one = vec![crate::model::TrendPoint {
            date: "2026-09-17".into(),
            generated_at: "2026-09-17T00:00:00Z".into(),
            composite: 32.0,
            coverage: 1.0,
            phase: "early".into(),
            methodology_version: "1.1".into(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        }];
        let s = sparkline(&one, 30);
        assert!(
            !s.contains("polyline"),
            "must not draw a line from one point"
        );
        assert!(s.contains("Not enough recorded runs"));
    }

    #[test]
    fn sparkline_handles_a_flat_series_without_dividing_by_zero() {
        let mk = |c: f64| crate::model::TrendPoint {
            date: "2026-09-17".into(),
            generated_at: "2026-09-17T00:00:00Z".into(),
            composite: c,
            coverage: 1.0,
            phase: "early".into(),
            methodology_version: "1.1".into(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        };
        let s = sparkline(&[mk(30.0), mk(30.0), mk(30.0)], 30);
        assert!(s.contains("polyline"));
        assert!(!s.contains("NaN"), "a constant series must not emit NaN");
        assert!(!s.contains("inf"));
    }

    /// WCAG relative luminance and contrast ratio, so the colour rules are
    /// enforced by a test rather than by eye.
    fn luminance(hex: &str) -> f64 {
        let h = hex.trim_start_matches('#');
        let chan = |i: usize| -> f64 {
            let c = u8::from_str_radix(&h[i..i + 2], 16).unwrap() as f64 / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * chan(0) + 0.7152 * chan(2) + 0.0722 * chan(4)
    }

    fn contrast(a: &str, b: &str) -> f64 {
        let (l1, l2) = (luminance(a), luminance(b));
        let (hi, lo) = if l1 > l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn every_phase_pill_meets_the_contrast_threshold() {
        // Regression guard. The original palette put WHITE text on the amber
        // "mid" pill: 1.97:1, which is unreadable, and on orange "late": 3.08:1.
        // Amber and orange are light colours and need dark text.
        for phase in ["early", "mid", "late", "critical", "unknown"] {
            let bg = phase_color(phase);
            let fg = phase_text_color(phase);
            let ratio = contrast(fg, bg);
            assert!(
                ratio >= 4.5,
                "phase '{}': {} on {} is only {:.2}:1, below the 4.5:1 threshold",
                phase,
                fg,
                bg,
                ratio
            );
        }
    }

    #[test]
    fn phase_colours_are_distinguishable_from_each_other() {
        // A palette is useless if two phases render identically.
        let mut seen: Vec<&str> = Vec::new();
        for p in ["early", "mid", "late", "critical"] {
            let c = phase_color(p);
            assert!(!seen.contains(&c), "phase colour {} is reused", c);
            seen.push(c);
        }
    }

    #[test]
    fn muted_text_meets_the_contrast_threshold_on_every_background_it_lands_on() {
        // THE FAILURE THIS CATCHES. The phase pills were already guarded, but the MUTED GREY
        // LABELS were not — and they are what the reader actually squints at. Measured on the
        // shipped report: provenance `#999` on white was 2.85:1, the judgment meta strip `#888`
        // was 3.27:1 on its orange tint, and the blue block headings `#1a73e8` were 4.23:1 on
        // `#f5f8fd`. All below the 4.5:1 AA threshold, none caught by any test.
        //
        // READ OUT OF THE REAL STYLESHEET, NOT HARDCODED. My first version listed the expected hex
        // values as literals, which made it a test of my own assumptions: restoring the old `#999`
        // in the CSS still passed. It extracts the declared colour from `REPORT_CSS` instead, so a
        // regression in the sheet fails the test.
        let css = style_block();
        let colour_of = |selector: &str| -> String {
            // Find `selector {` then the first `color:#xxxxxx` inside that rule.
            let at = css.find(&format!("{} {{", selector)).unwrap_or_else(|| {
                panic!(
                    "the stylesheet must still declare {} (it is asserted on)",
                    selector
                )
            });
            let rule = &css[at..css[at..].find('}').map(|e| at + e).unwrap_or(css.len())];
            let i = rule
                .find("color:#")
                .unwrap_or_else(|| panic!("{} must still declare a color", selector));
            let tail = &rule[i + "color:".len()..];
            tail[..7].to_string()
        };

        // (selector, background it sits on, what it is)
        let pairs: [(&str, &str, &str); 7] = [
            (".prov", "#ffffff", "provenance on a white card"),
            (
                ".sub",
                "#fafafa",
                "the generated-at subheading on the page background",
            ),
            (".f-d", "#ffffff", "collapsed detail text on a white card"),
            (".j-meta", "#fef8f2", "judgment meta on the SUPPORTS tint"),
            (".j-meta", "#f2f7f3", "judgment meta on the AGAINST tint"),
            (
                ".lm-h",
                "#f5f8fd",
                "block heading on its pale blue background",
            ),
            (
                ".disc",
                "#fafafa",
                "the footer disclaimer on the page background",
            ),
        ];
        for (sel, bg, what) in pairs {
            let fg = colour_of(sel);
            let ratio = contrast(&fg, bg);
            assert!(
                ratio >= 4.5,
                "{}: {} declares {} on {}, only {:.2}:1 — below the 4.5:1 threshold",
                what,
                sel,
                fg,
                bg,
                ratio
            );
        }
    }

    #[test]
    fn a_long_indicator_detail_is_led_with_a_sentence_not_a_truncated_word() {
        // The indicator table used to dump the whole detail inline — `circularity` contributed
        // 1,565 words to ONE table cell. It is now led by a short extract with the full text
        // collapsed. Two properties matter: the lead must end cleanly, and nothing may be LOST
        // (collapsing defers the detail, it does not delete it).
        // A window long enough to contain the first sentence end must cut there. The fixture has to
        // exceed the window, or nothing is withheld and the assertion is vacuous — my first version
        // used a 139-char string against a 200-char window and the test correctly refused it.
        let long =
            "First sentence here. Second sentence that is quite a bit longer and keeps going \
                    for a while so the lead must cut somewhere sensible. Third sentence follows to \
                    push this well past any reasonable window so the extract really is withheld, \
                    and a fourth sentence exists purely to make the fixture unambiguous in length, \
                    and it continues for a while longer still so there is no doubt at all.";
        assert!(
            long.chars().count() > LEAD_CHARS,
            "the fixture must exceed the renderer's own window ({}); it is {} chars",
            LEAD_CHARS,
            long.chars().count()
        );
        let (lead, withheld) = lead_of(long, LEAD_CHARS);
        assert!(withheld, "a long detail must be reported as withheld");
        assert!(
            lead.ends_with('.'),
            "when a sentence end is inside the window, the lead must cut there, got {:?}",
            lead
        );

        // When the window contains NO sentence end, it must fall back to a WORD boundary rather
        // than chopping mid-word.
        let (short_win, w2) = lead_of(long, 40);
        assert!(w2, "a 40-char window must withhold the rest");
        assert!(
            long.starts_with(&short_win),
            "the fallback must be a clean PREFIX of the detail, got {:?}",
            short_win
        );
        let next = long.chars().nth(short_win.chars().count());
        assert!(
            next == Some(' '),
            "the fallback must not stop mid-word (next char: {:?}) in {:?}",
            next,
            short_win
        );
        assert!(
            lead.split_whitespace().count() < long.split_whitespace().count(),
            "the lead must actually be shorter than the detail"
        );

        // Short details are passed through untouched and not marked as withheld.
        let short = "A short reading.";
        let (l2, w2) = lead_of(short, 240);
        assert_eq!(l2, short);
        assert!(!w2);

        // MULTI-BYTE SAFETY: the real details contain em dashes, curly quotes and middots, and a
        // byte-offset slice would panic or split a character.
        let unicode = "É".repeat(300);
        let (l3, _) = lead_of(&unicode, 100);
        assert_eq!(l3.chars().count(), 100, "must cut on a character boundary");

        // AND THE CALL SITE, not just the helper. A unit test of `lead_of` alone passed while
        // `reading_row` was hacked to emit a 3-character lead — the row was never exercised. These
        // assert the RENDERED row, which is what the reader actually sees.
        let mk = |detail: &str| crate::model::IndicatorReading {
            id: "circularity".into(),
            label: "Test".into(),
            weight: 12.0,
            rationale: String::new(),
            reading: crate::model::Reading::Scored {
                stress: 46.5,
                value: 46.5,
                unit: "pct".into(),
                detail: detail.into(),
                provenance: crate::model::Provenance {
                    source: "sec-edgar".into(),
                    endpoint: "sec.gov/Archives".into(),
                    as_of: "2026-09-20".into(),
                    retrieved_at: "2026-09-20T00:00:00Z".into(),
                },
            },
            contribution: Some(3.53),
            group: None,
        };

        let row = reading_row(&mk(long), 158.0);
        // The full audit text must survive somewhere in the row (collapsing DEFERS, never deletes).
        for needle in ["First sentence here.", "no doubt at all."] {
            assert!(
                row.contains(needle),
                "the rendered row must still carry the audit text {:?}",
                needle
            );
        }
        assert!(
            row.contains("<details class='tech'>"),
            "a long reading must be collapsed, not printed inline. ROW=\n{}",
            row
        );
        // The visible lead is what precedes the disclosure — it must not be the whole detail.
        let visible = row.split("<details").next().unwrap();
        assert!(
            visible.split_whitespace().count() < long.split_whitespace().count(),
            "the visible part of the row must be shorter than the full detail"
        );
        assert!(
            !visible.contains("no doubt at all."),
            "the tail of the detail must NOT be visible before the reader expands it"
        );
    }

    #[test]
    fn every_wide_table_has_a_declared_column_layout() {
        // A TABLE WITH MANY COLUMNS AND NO WIDTH CONSTRAINT OVERFLOWS EVERY NARROW VIEWPORT.
        // Measured on the shipped report at a 560px viewport: the exposure table has SEVEN
        // columns, stopped shrinking at 588px, ran past its card, and gave the whole page a
        // horizontal scrollbar (doc scrollWidth 638 inside a 485px client width). The
        // indicator table had already been fixed; the exposure table had not, because the
        // first fix was scoped to one table rather than to the class of problem.
        //
        // This asserts the RULE, not one table: any table the report renders with more than
        // four columns must carry a class whose layout is declared.
        let style = style_block();
        for t in ["table.ind", "table.exp", "table.subq"] {
            assert!(
                style.contains(&format!("{} {{ table-layout:fixed;", t)),
                "{} must declare a fixed layout, or a long value widens the page",
                t
            );
        }
        // Every column of the exposure table must have a declared width, so the seven
        // columns share the space instead of demanding a minimum.
        for col in 1..=7 {
            assert!(
                style.contains(&format!("table.exp th:nth-child({}) {{", col)),
                "exposure column {} needs a declared width, or the table demands more room \
                 than a narrow card has",
                col
            );
        }
        // The sub-question table is five columns; every one needs its width declared.
        for col in 1..=5 {
            assert!(
                style.contains(&format!("table.subq th:nth-child({}) {{", col)),
                "sub-question column {} needs a declared width",
                col
            );
        }
    }

    #[test]
    fn a_caveat_is_never_smaller_than_the_list_it_heads() {
        // FONT-SCALE INVERSION. `.exp-note` was 11.5px while its own `<li>` bullets
        // inherited 13px from the global `li` rule, so a sub-heading rendered SMALLER than
        // the items under it and read as the least important text in the block. Hierarchy
        // must come from weight and colour, not from an inverted size.
        let style = style_block();
        let size_of = |sel: &str| -> f64 {
            let at = style
                .find(&format!("{} {{", sel))
                .unwrap_or_else(|| panic!("{} must be declared", sel));
            let rule = &style[at..style[at..].find('}').map(|e| at + e).unwrap_or(style.len())];
            let i = rule
                .find("font-size:")
                .unwrap_or_else(|| panic!("{} needs a font-size", sel));
            let tail = &rule[i + "font-size:".len()..];
            tail.chars()
                .take_while(|c| c.is_ascii_digit() || *c == '.')
                .collect::<String>()
                .parse()
                .unwrap()
        };
        let container = size_of(".exp-note");
        let label = size_of(".exp-nh");
        assert!(
            label >= container,
            "the caveat label ({:.1}px) must not be smaller than its container ({:.1}px)",
            label,
            container
        );
        assert!(
            container >= 12.0,
            "the caveat text ({:.1}px) is below the 12px floor this report uses for body text",
            container
        );
    }

    #[test]
    fn the_indicator_table_cannot_overflow_the_page() {
        // MEASURED DEFECT: the VALUE column was `white-space:nowrap` and the indicator table
        // rendered 1,718px wide inside a 1,385px viewport — 82 elements past the page edge, so
        // the report scrolled sideways on every screen. A fixed layout with declared column
        // widths is what prevents that; assert the rule survives rather than trusting it.
        //
        // Asserted against the generated STYLE tag rather than a fabricated Report, so this stays
        // a check on the real stylesheet even as the report's data model changes.
        // `style_block()` RESOLVES the format escapes, so these are single-braced: asserting the
        // double-braced source form here was my own bug and the test caught it.
        let style = style_block();
        assert!(
            style.contains("table.ind { table-layout:fixed; }"),
            "the indicator table must keep a fixed layout, or a long value widens the page"
        );
        for col in 1..=6 {
            assert!(
                style.contains(&format!("table.ind th:nth-child({}) {{", col)),
                "column {} must keep a declared width, or the prose column re-widens the table",
                col
            );
        }
        assert!(
            !style.contains("td.val { font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-size:12px; white-space:nowrap; }"),
            "the VALUE column must not be nowrap again; that is what forced the page to 1,718px"
        );
    }

    #[test]
    fn dashboard_never_links_to_a_report_page_that_does_not_exist() {
        // Regression guard: the first version linked every archived date to a
        // per-day page, but pages only existed for dates written by that run —
        // producing 404 links. A dead link is a false claim that a report
        // exists.
        let mk = |d: &str| crate::model::TrendPoint {
            date: d.into(),
            generated_at: format!("{}T00:00:00Z", d),
            composite: 30.0,
            coverage: 1.0,
            phase: "early".into(),
            methodology_version: "1.1".into(),
            stresses: Default::default(),
            sub_scores: Default::default(),
        };
        let pts = vec![mk("2026-09-10"), mk("2026-09-11"), mk("2026-09-12")];
        // Only 2026-09-11 has a page.
        let have = |d: &str| d == "2026-09-11";
        let h = render_dashboard(&pts, None, 30, &have);

        assert!(
            h.contains("href='2026-09-11.html'"),
            "the existing page must be linked"
        );
        assert!(
            !h.contains("href='2026-09-10.html'"),
            "must not link a missing page"
        );
        assert!(
            !h.contains("href='2026-09-12.html'"),
            "must not link a missing page"
        );
        assert!(
            h.contains("(summary only)"),
            "should say why there is no link"
        );
    }

    #[test]
    fn dashboard_is_self_contained_and_says_so_when_empty() {
        let d = render_dashboard(&[], None, 30, &|_| false);
        assert!(d.starts_with("<!DOCTYPE html>"));
        assert!(!d.contains("<script"), "must not require JavaScript");
        assert!(!d.contains("src=\"http") && !d.contains("href=\"http"));
        assert!(
            d.contains("No runs recorded yet"),
            "an empty dashboard must explain itself rather than render blank"
        );
    }

    // ------------------------------------------------------- sub-question card

    /// Build a Report through the REAL build path, so the card is tested against the
    /// same struct the page renders rather than a hand-made literal that could drift.
    fn report_with_sub_scores(readings: Vec<crate::model::IndicatorReading>) -> Report {
        let cfg = crate::config::Config::load(std::path::Path::new("config/indicators.toml"))
            .expect("shipped config must load");
        crate::report::build(
            readings,
            &crate::model::Observations::default(),
            &cfg,
            "2026-09-26T00:00:00Z",
        )
    }

    #[test]
    fn a_weight_zero_channel_is_shown_in_its_own_card_and_never_among_the_score() {
        // THE GAP THIS CLOSES. The dashboard is a SCORED-indicator summary and the archive stores only
        // scored stresses, so a weight-0 channel had nowhere to appear: measured 2026-10-17,
        // `public_attention` had been invisible on this page since the day it was added, and the two
        // channels added that morning were absent too. That mattered, because the borrowers series read
        // -56.7% below its own 52-week highs while the SCORED `credit_hy` read a calm 3.23% — a reader
        // could see the calm number and never the contradiction.
        let readings = vec![
            reading("credit_hy", 12.0, 25.4, "pricing"),
            reading("leveraged_builder_stress", 0.0, 0.0, "pricing"),
        ];
        let r = report_with_sub_scores(readings);
        let h = render_dashboard(&[], Some(&r), 30, &|_| false);
        assert!(
            h.contains("Reported but NOT counted"),
            "a weight-0 channel must get its own explicitly-labelled card"
        );
        assert!(
            h.contains("leveraged_builder_stress"),
            "and the channel must be NAMED in it, not merely counted"
        );
        assert!(
            h.contains("weight 0"),
            "the badge must say the weight, so nobody reads it as an input"
        );
        assert!(
            h.contains("excluded from the score"),
            "and the card must say what weight 0 MEANS"
        );
    }

    #[test]
    fn the_not_counted_card_is_absent_when_every_indicator_carries_weight() {
        // The complement, so the card cannot be satisfied by appearing unconditionally — which would
        // make it furniture that readers learn to skip.
        let readings = vec![reading("credit_hy", 12.0, 25.4, "pricing")];
        let r = report_with_sub_scores(readings);
        let h = render_dashboard(&[], Some(&r), 30, &|_| false);
        assert!(
            !h.contains("Reported but NOT counted"),
            "with no weight-0 channel present, the card must not appear"
        );
    }

    fn reading(id: &str, weight: f64, stress: f64, group: &str) -> crate::model::IndicatorReading {
        crate::model::IndicatorReading {
            id: id.into(),
            label: id.into(),
            weight,
            rationale: String::new(),
            reading: crate::model::Reading::Scored {
                stress,
                value: 1.0,
                unit: "u".into(),
                detail: "d".into(),
                provenance: crate::model::Provenance {
                    source: "t".into(),
                    endpoint: "t".into(),
                    as_of: "2026-09-26".into(),
                    retrieved_at: "2026-09-26T00:00:00Z".into(),
                },
            },
            contribution: None,
            group: Some(group.into()),
        }
    }

    // ------------------------------------------------------------------ 1a properties
    //
    // These assert on RENDERED HTML, not on structs, because the finding that forced 1a was a
    // disagreement between layers: the data layer carried `band_margin.fragile: true` while the
    // largest type on the page read "43.4 (mid phase)". A struct assertion would have passed the
    // whole time.

    /// The hero region, defined by DOCUMENT ORDER: the answer card up to the next card.
    ///
    /// Not by line numbers (they rot on the first copy edit) and not by class name alone
    /// (`answer-n` appears more than once once a second renderer exists).
    fn hero(html: &str) -> &str {
        let start = html
            .find("<div class='answer'>")
            .expect("the answer card must exist");
        let end = html[start..]
            .find("<div class=\"card lm\">")
            .expect("the plain-English card marks the end of the hero")
            + start;
        &html[start..end]
    }

    fn band(fragile: bool, margin: f64) -> crate::phase::BandMargin {
        crate::phase::BandMargin {
            margin,
            boundary: "early/mid (35.0)".into(),
            model_drift: 10.9,
            fragile,
        }
    }

    fn fragile_report() -> Report {
        let mut r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 52.8, "strain"),
            reading("credit_hy", 12.0, 36.1, "pricing"),
        ]);
        r.phase = "mid".into();
        r.band_margin = Some(band(true, 8.4));
        r
    }

    fn unavailable(id: &str, weight: f64, group: &str) -> crate::model::IndicatorReading {
        crate::model::IndicatorReading {
            id: id.into(),
            label: id.into(),
            weight,
            rationale: String::new(),
            reading: crate::model::Reading::Unavailable {
                reason: "source down".into(),
            },
            contribution: None,
            group: Some(group.into()),
        }
    }

    fn mover(id: &str, delta: f64, contribution: f64) -> crate::history::Mover {
        crate::history::Mover {
            id: id.into(),
            weight: 6.0,
            from: 40.0,
            to: 40.0 + delta,
            delta,
            contribution,
            basis: None,
        }
    }

    #[test]
    fn a_fragile_phase_is_rendered_as_unstable_where_the_reader_reads_it() {
        // The whole of 1a in one assertion: when the margin sits inside demonstrated model drift, the
        // label may not appear as a bare classification in the hero.
        let r = fragile_report();
        let h = hero(&render(&r)).to_string();
        assert!(h.contains("UNSTABLE"), "the hero must qualify the label: {h}");
        assert!(
            !h.contains("<b>mid</b>"),
            "a bare, unqualified phase label may not appear above the fold: {h}"
        );
        assert!(h.contains("8.4"), "the margin must be printed, not implied: {h}");
        assert!(
            h.contains("10.9"),
            "the drift the margin is measured against must be printed: {h}"
        );
        // THE MARGIN IS MEASURED AT A COVERAGE. Three runs of the same archive and day gave
        // 8.4 / 8.9 / 9.7 depending only on which sources answered, so an unconditional distance is
        // the same defect as the unconditional scalar it replaces.
        let cond = format!("{:.0}% coverage", r.coverage * 100.0);
        assert!(
            h.contains(&cond),
            "the margin must carry the coverage it was computed at ({cond}): {h}"
        );
    }

    #[test]
    fn the_machine_headline_carries_the_same_qualifier_as_the_hero() {
        // `headline` is what every dashboard and series.csv reader consumes. Qualifying only the
        // HTML leaves the bare claim one layer down, which is where this thread found it last.
        let fragile = crate::phase::BandMargin {
            margin: 8.4,
            boundary: "early/mid (35.0)".into(),
            model_drift: 10.9,
            fragile: true,
        };
        let note = crate::report::phase_fragility_note(Some(&fragile), 0.987);
        assert!(note.contains("FRAGILE"), "{note}");
        assert!(note.contains("8.4"), "{note}");
        assert!(note.contains("99% coverage"), "the condition must travel: {note}");

        let stable = crate::phase::BandMargin {
            fragile: false,
            ..fragile
        };
        assert_eq!(
            crate::report::phase_fragility_note(Some(&stable), 0.987),
            "",
            "a stable label must not be qualified in the machine headline either"
        );
        assert_eq!(crate::report::phase_fragility_note(None, 0.987), "");
    }

    #[test]
    fn a_phase_clear_of_its_drift_is_not_dressed_up_as_unstable() {
        // The complement, so the qualifier cannot become a permanent badge readers learn to ignore.
        let mut r = fragile_report();
        r.band_margin = Some(band(false, 20.0));
        let h = hero(&render(&r)).to_string();
        assert!(!h.contains("UNSTABLE"), "a stable label must not be qualified: {h}");
        assert!(h.contains("<b>mid</b>"), "the plain label belongs here: {h}");
    }

    #[test]
    fn the_hero_names_the_mover_the_list_ranks_first() {
        // Measured 2026-12-12: the hero said `cohort_velocity -1.4` because a single-session channel
        // was diffed endpoint to endpoint. The hero must name movers.first(), and only that one.
        let mut r = fragile_report();
        r.velocity = Some(crate::history::Velocity {
            window_days: 7,
            net: -0.23,
            gross: 3.1,
            since: Some("2026-12-04".into()),
            movers: vec![
                mover("funding_stress", -6.4, -0.23),
                mover("credit_hy", 3.8, 0.21),
            ],
            absent: Vec::new(),
            reason: None,
        });
        let h = hero(&render(&r)).to_string();
        assert!(
            h.contains("biggest mover: funding_stress"),
            "the hero must name the first-ranked mover: {h}"
        );
        assert!(
            h.contains("stress (") && h.contains("on the index)"),
            "the mover must carry BOTH units — the stress delta and the index points: {h}"
        );
        assert!(
            !h.contains("biggest mover: credit_hy"),
            "and must not name another one beside it: {h}"
        );
    }

    #[test]
    fn the_hero_states_missing_mass_in_weight_not_in_rows() {
        // "4 indicator(s) unavailable" described 1.33% of the model. The hero must carry the mass.
        let r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 50.0, "strain"),
            unavailable("distress_events", 6.0, "strain"),
            unavailable("regulatory_risk", 0.0, "opposition"),
        ]);
        let dq = &r.data_quality;
        assert_eq!(dq.gaps.len(), 1, "only the weighted channel is a gap");
        assert_eq!(dq.retired.len(), 1, "the weight-0 channel is retired, not missing");
        assert!((dq.gap_weight - 6.0).abs() < 1e-9, "gap weight: {}", dq.gap_weight);
        let h = hero(&render(&r)).to_string();
        assert!(h.contains("MISSING FROM THIS READING"), "{h}");
        assert!(
            h.contains("6.0 of"),
            "missing mass must be in weight units: {h}"
        );
        assert!(
            h.contains("1 retired channel"),
            "retirements are counted separately from gaps: {h}"
        );
        // MASS WITHOUT IDENTITY. `data_quality.gaps` holds the ids; a reader who is told 6.0 weight
        // is missing but not WHICH channel cannot tell a dead pageview feed from an insolvency
        // channel that has been dark for 28 consecutive runs.
        assert!(
            h.contains("CRITICAL GAP") && h.contains("<b>distress_events</b>"),
            "the heaviest gap must be named, and an event channel must be marked as one: {h}"
        );
    }

    #[test]
    fn a_critical_gap_outranks_a_heavier_ordinary_one() {
        // WEIGHT IS THE WRONG RANK. `opposition_pressure` (w 8) outweighs `distress_events` (w 6), but
        // losing the insolvency channel is the material fact. Measured 2026-12-13: the hero named
        // Opposition pressure while the channel that can see a failure was the one that was dark.
        let item = |id: &str, w: f64, critical: bool| crate::model::UnavailableItem {
            id: id.into(),
            label: id.into(),
            weight: w,
            reason: "down".into(),
            critical,
        };
        let gaps = vec![item("opposition_pressure", 8.0, true), item("heavier_level", 20.0, false)];
        let f = crate::report::gap_facts(225.0, 28.0, &gaps, 0);
        let (label, weight) = f.heaviest.clone().expect("a gap");
        assert_eq!(f.critical_dark, 1, "the critical channel is the dark one");
        assert_eq!(label, "opposition_pressure");
        assert!(
            weight < 20.0,
            "and it must be selected DESPITE weighing less than the level channel"
        );
        assert_eq!(f.critical_dark, 1);
    }

    /// Walk the emitted document from the hero's opening tag, tracking `div` depth.
    ///
    /// Returns (depth after the hero block, whether any `.card` opened while depth > 0, bytes spanned).
    fn hero_span(doc: &str) -> (i32, bool, usize) {
        let b = doc.as_bytes();
        let start = doc.find("<div class='answer'>").expect("the hero must exist");
        let mut depth = 0i32;
        let mut i = start;
        let mut card_inside = false;
        while i < b.len() {
            if b[i..].starts_with(b"<div") {
                depth += 1;
                let tag_end = b[i..]
                    .iter()
                    .position(|&c| c == b'>')
                    .map(|e| i + e)
                    .unwrap_or(i);
                if depth > 1 && doc[i..tag_end].contains("class=\"card") {
                    card_inside = true;
                }
                i = tag_end;
            } else if b[i..].starts_with(b"</div>") {
                depth -= 1;
                i += 6;
                if depth == 0 {
                    return (0, card_inside, i - start);
                }
                continue;
            }
            i += 1;
        }
        (depth, card_inside, b.len() - start)
    }


    #[test]
    fn the_hero_closes_itself_and_holds_no_cards() {
        // MEASURED 2026-12-13 IN A BROWSER: the published page was 3,202 x 109,975 px — a blank strip
        // with the headline at pixel 54,980 — because one `</div>` was missing from the hero. `.answer`
        // is `display:flex; align-items:center`, so every later card became a flex item in one row.
        // Every string assertion and the stylesheet test passed throughout. Only the TREE saw it.
        let r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 50.0, "strain"),
            reading("gpu_rents", 6.0, 60.0, "pricing"),
            unavailable("distress_events", 6.0, "strain"),
        ]);
        let doc = render(&r);
        let (depth, card_inside, _) = hero_span(&doc);
        assert_eq!(
            depth, 0,
            "the hero block must return div depth to zero; a non-zero value swallows the document"
        );
        assert!(
            !card_inside,
            "no .card may be a child of .answer — that is the flex-row collapse"
        );
    }

    #[test]
    fn the_hero_span_is_small_relative_to_the_page() {
        // The hero is a header, not a container. 2026-12-12's hero spanned 233 characters; the broken
        // one spanned the rest of the document. A size check catches the failure even if depth is
        // balanced by two compensating mistakes in different places.
        let r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 50.0, "strain"),
            reading("gpu_rents", 6.0, 60.0, "pricing"),
        ]);
        let doc = render(&r);
        let (_, _, span) = hero_span(&doc);
        // ABSOLUTE CEILING, WITH THE RATIO PRINTED. Production measures 907 B against 155,820 B
        // (0.58%); this fixture is a tenth of that document, so the same hero is 1.3% of it — a ratio
        // threshold calibrated on production would red the suite here for arithmetic reasons, not
        // because anything broke. The ceiling is therefore absolute and generous, and the ratio is
        // printed so a future expansion has to be looked at rather than merely allowed.
        let ratio = 100.0 * span as f64 / doc.len() as f64;
        assert!(
            span < 4_000,
            "the hero must not contain the page: {span} B ({ratio:.2}% of a {} B document; \
             production is 907 B / 0.58%)",
            doc.len()
        );
    }

    #[test]
    fn a_reading_that_did_not_move_prints_as_one_number() {
        // THE DEFECT, IN ONE LINE. Measured 2026-12-13: baseline 58.95 and tonight 58.949999999999996 —
        // 7e-15 apart, i.e. the channel did not move — rendered as "59.0" against "58.9".
        let (then, now) = stress_pair(58.95, 58.949999999999996);
        assert_eq!(
            then, now,
            "one unchanged reading must not print as two numbers: {then} vs {now}"
        );
        // And a real move still prints as a real move.
        let (a, b) = stress_pair(40.0, 52.5);
        assert_eq!((a.as_str(), b.as_str()), ("40.0", "52.5"));
    }

    #[test]
    fn the_gap_sentence_is_one_fact_in_two_renderers() {
        // THE DEFECT: at full coverage the HTML said "nothing" and the JSON headline printed
        // "-0.0 of that weight is missing (-0.00%)". Two renderers computed one fact inline and
        // disagreed, because only one of them had a zero branch. Both now read GapFacts.
        let r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 50.0, "strain"),
            unavailable("distress_events", 6.0, "strain"),
        ]);
        let dq = &r.data_quality;
        let f = crate::report::gap_facts(dq.total_weight, dq.gap_weight, &dq.gaps, dq.retired.len());
        let text = crate::report::gap_summary_text(&f);
        let hero_html = hero(&render(&r)).to_string();
        let weight = format!("{:.1}", f.weight);
        assert!(f.weight > 0.0, "fixture must have a real gap");
        assert!(text.contains(&weight), "headline states the mass: {text}");
        assert!(
            hero_html.contains(&weight),
            "hero states the same mass: {hero_html}"
        );
        // The heaviest gap is named in both.
        let (label, _) = f.heaviest.clone().expect("a heaviest gap");
        assert!(text.contains(&label), "headline names it: {text}");
        assert!(hero_html.contains(&label), "hero names it: {hero_html}");

        // ZERO BRANCH — the one that produced the signed zero.
        let none = crate::report::gap_facts(225.0, 0.0, &[], 3);
        let zero = crate::report::gap_summary_text(&none);
        assert!(zero.contains("nothing is missing"), "{zero}");
        assert!(
            !zero.contains("-0.0") && !zero.contains("-0.00"),
            "a signed zero is not a measurement: {zero}"
        );

        let mut cleared = r.clone();
        cleared.data_quality.gap_weight = 0.0;
        cleared.data_quality.gaps.clear();
        let h2 = hero(&render(&cleared)).to_string();
        assert!(h2.contains("<b>nothing</b>"), "{h2}");
    }

    #[test]
    fn the_caveat_does_not_render_larger_than_the_finding_it_qualifies() {
        // ARCHITECT'S CLAUSE, from jester's read: a caveat is footnote-weight by definition. The
        // no-history line inherited the pair's 22px and rendered louder than the phase pill, so the page
        // shouted its provenance debt and murmured its reading — the same ranking error as the index
        // outranking the pair, one level down and on the disclaimer side.
        let css = style_block();
        let size = |sel: &str| -> f64 {
            let start = css.find(sel).unwrap_or_else(|| panic!("{sel} must exist"));
            let frag = &css[start..start + 200];
            let f = frag.find("font-size:").expect("a font-size");
            let rest = &frag[f + 10..];
            let end = rest.find("px").expect("px");
            rest[..end].trim().parse().expect("number")
        };
        // Footnote weight: below the finding AND below the blind mass. 12px, grey, italic — jester's
        // second read found it at 13px in the card's own colour, i.e. quieter in size and louder in
        // tone than "MISSING FROM THIS READING", which is the more important statement on the page.
        let caveat = size(".nogap {");
        assert!(
            caveat <= 12.0,
            ".nogap renders at {caveat}px; a caveat is footnote-weight (<=12px)"
        );
        assert!(
            style_block().contains(".nogap { font-size:12px; color:#666; font-style:italic"),
            "the caveat must be grey and italic, not the card's body colour"
        );
        let pair = size(".answer-pair {");
        let index = size(".answer-n {");
        assert!(
            caveat <= index,
            "the caveat ({caveat}px) must not outrank the index ({index}px) it annotates"
        );
        assert!(
            caveat < pair,
            "the caveat ({caveat}px) must not shout over the finding ({pair}px)"
        );
    }

    #[test]
    fn the_hero_names_elements_instead_of_pointing_at_the_layout() {
        // §3: *above*, *below* and *beside* are layout claims, and a reorder turns them into lies without
        // touching a string. Measured 2026-12-13: the pair moved above the index and "the index above"
        // survived the move — at 780px the index was at y=281 against the pair at y=113.
        let r = report_with_sub_scores(vec![
            reading("funding_gap", 10.0, 52.8, "strain"),
            reading("gpu_rents", 6.0, 60.0, "pricing"),
        ]);
        let doc = render(&r);
        let start = doc.find("<div class='answer'>").expect("hero");
        let (_, _, span) = hero_span(&doc);
        let hero_markup = &doc[start..start + span];
        for phrase in [" above ", " below ", " to the right ", " to the left "] {
            assert!(
                !hero_markup.contains(phrase),
                "the hero points at its own layout (\"{}\"): rename the element instead",
                phrase.trim()
            );
        }
    }

    /// The text a reader actually sees: tags removed, entities of interest decoded, whitespace
    /// collapsed. This exists because the guard that preceded it asserted a CSS margin, and the
    /// rendered DOM still read `42.9published index(trend only)` — it certified the fix I chose, not
    /// the defect I named. A separator is a fact about text, so the assertion has to be about text.
    fn text_of(fragment: &str) -> String {
        let mut out = String::new();
        let mut in_tag = false;
        for c in fragment.chars() {
            match c {
                '<' => in_tag = true,
                '>' => {
                    in_tag = false;
                    // A block boundary is a separation in the rendered flow, so it becomes a space.
                    out.push(' ');
                }
                _ if !in_tag => out.push(c),
                _ => {}
            }
        }
        out.replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn the_label_is_separated_from_the_number_in_the_text() {
        // TEXT ADJACENCY ONLY. This asserts that the rendered string reads `43.1 · published index`,
        // not that the label is comfortable where it lands — jester's read of `cd2fe3b2` found the
        // separator present and the label still wrapped into four lines, so the layout is fixed in
        // CSS and the name of this test no longer implies it can see layout. A guard that asserts one
        // property while its name claims another is the `margin-left` defect one layer over.
        let r = report_with_sub_scores(vec![
            reading("funding_gap", 10.0, 52.8, "strain"),
            reading("gpu_rents", 6.0, 60.0, "pricing"),
        ]);
        let doc = render(&r);
        let start = doc.find("<div class='answer-n'>").expect("index block");
        let end = start + doc[start..].find("</div>").expect("index block end") + 6;
        let text = text_of(&doc[start..end]);

        // `42.9 · published index (trend only)` — the number, a separator, then the label.
        let number_end = text.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(0);
        assert!(number_end > 0, "the index block must start with the number: {text:?}");
        let after = &text[number_end..];
        let separated = after
            .char_indices()
            .next()
            .map(|(i, c)| ("·—–|:()".contains(c)) || (c == ' ' && after[i..].trim_start().len() < after.len()))
            .unwrap_or(false);
        assert!(
            separated,
            "the number and its label render as one token, so the label reads as part of the \
             quantity: {text:?}"
        );
        assert!(
            !doc[start..end].contains("<br"),
            "a <br> inside the index block is a hard-coded line break, not a separator"
        );
        assert!(
            text.contains("published index"),
            "the label must still name the quantity: {text:?}"
        );
    }

    #[test]
    fn a_range_replaces_the_no_history_note_once_the_archive_carries_dial_history() {
        // THE PROMISE WITH AN EXPIRY DATE. The page printed "no dial history before this run — ranges
        // appear from tomorrow" on 12-14, 12-15 and 12-16 while runs.jsonl held three days of dial
        // readings. The note must be gated on the DATA, not on a stub that returns 0.
        let mut r = report_with_sub_scores(vec![
            reading("funding_gap", 10.0, 52.8, "strain"),
            reading("gpu_rents", 6.0, 36.0, "pricing"),
        ]);
        let mk = |date: &str, strain: f64, pricing: f64| {
            let mut p = crate::model::TrendPoint {
                date: date.into(),
                generated_at: format!("{date}T12:00:00Z"),
                composite: 43.0,
                coverage: 1.0,
                phase: "mid".into(),
                methodology_version: "3.5".into(),
                stresses: Default::default(),
                sub_scores: Default::default(),
            };
            p.sub_scores.insert("strain".into(), strain);
            p.sub_scores.insert("pricing".into(), pricing);
            p
        };
        r.trend.points = vec![mk("2026-12-14", 52.75, 35.77), mk("2026-12-16", 52.81, 39.26)];

        let doc = render(&r);
        assert!(
            !doc.contains("no dial history before this run"),
            "the archive holds two dated dial readings, so the no-history note is FALSE"
        );
        assert!(
            doc.contains("over 2 recorded days"),
            "the range line must name how many days carry dial readings"
        );
        assert!(
            doc.contains("pricing 35.8–39.3"),
            "the range must be the archive's actual min/max for the dial"
        );
        assert!(
            doc.contains("strain 52.8 on all 2 days"),
            "a zero-width range must say it was unchanged rather than print 52.8–52.8 as if it moved"
        );
        // And with one day only, the honest note is still the note.
        r.trend.points.truncate(1);
        let doc1 = render(&r);
        assert!(
            doc1.contains("no dial history before this run"),
            "a single dated reading is not a range"
        );
    }

    #[test]
    fn the_no_history_note_follows_the_status_badge() {
        // Reading order, asserted on positions in the document rather than on CSS heights: a reader
        // meets the pair, then the status, then the caveat about the dials having no history.
        let r = fragile_report();
        let doc = render(&r);
        let Some(note) = doc.find("no dial history before this run") else {
            panic!("this fixture has no dial history, so the note must be rendered");
        };
        let badge = doc.find("<div class='answer-phase'>").expect("status badge");
        let pair = doc.find("<div class='answer-pair'>").expect("dial pair");
        assert!(
            pair < badge && badge < note,
            "reading order is pair -> status -> provenance note; got pair={pair} badge={badge} note={note}"
        );
    }

    #[test]
    fn the_pair_renders_larger_than_the_index_it_ranks_beneath_it() {
        // ARCHITECT'S §3 HIERARCHY PROPERTY, mechanically: a quantity called a trend reference may not
        // be the largest type on the page. Before this, .answer-n was 34px against .answer-pair 14px.
        let css = style_block();
        let size = |sel: &str| -> f64 {
            let start = css.find(sel).unwrap_or_else(|| panic!("{sel} must exist"));
            let frag = &css[start..start + 120];
            let f = frag.find("font-size:").expect("a font-size");
            let rest = &frag[f + 10..];
            let end = rest.find("px").expect("px");
            rest[..end].trim().parse().expect("number")
        };
        let index = size(".answer-n {");
        let pair = size(".answer-pair {");
        assert!(
            pair >= index,
            "the pair ({pair}px) must not render smaller than the index it ranks beneath ({index}px)"
        );
    }


    #[test]
    fn the_sub_question_card_scores_each_group_separately() {
        // Two groups with a 60-point gap. The card must show BOTH scores, and must not
        // show either group's number as the other's.
        let r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 90.0, "strain"),
            reading("credit_hy", 12.0, 30.0, "pricing"),
        ]);
        let html = sub_questions_card(&r);
        assert!(
            html.contains("54.3") || html.contains("90.0"),
            "strain score must appear"
        );
        assert!(html.contains("30.0"), "pricing score must appear");
        // The point of the card: the groups are NOT blended into one figure here.
        assert!(html.contains("By question"), "the card must title itself");
        assert!(
            html.contains("byte-identical"),
            "the card must state that it does not feed the composite"
        );
    }

    #[test]
    fn an_unmeasured_group_reads_as_not_measured_never_as_zero() {
        // THE LOAD-BEARING RULE. A group whose source is dead must not render a 0.0,
        // which a reader would take for calm. Build readings where `demand` has no
        // available members at all.
        let r = report_with_sub_scores(vec![
            reading("capex_vs_cashflow", 14.0, 50.0, "strain"),
            // inference_demand is configured in `demand`; supplying nothing measured for
            // it leaves the group with zero available weight.
            crate::model::IndicatorReading {
                id: "inference_demand".into(),
                label: "inference_demand".into(),
                weight: 10.0,
                rationale: String::new(),
                reading: crate::model::Reading::Unavailable {
                    reason: "source down".into(),
                },
                contribution: None,
                group: Some("demand".into()),
            },
        ]);
        let html = sub_questions_card(&r);
        assert!(
            html.contains("not measured"),
            "an unmeasured group must SAY so: {}",
            &html[..html.len().min(400)]
        );
        // And it must not have substituted a numeric zero for that group.
        let demand_rows = html
            .lines()
            .filter(|l| l.contains("Demand reality"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !demand_rows.contains(">0.0<"),
            "an unmeasured group must never render a 0.0 score: {demand_rows}"
        );
    }

    #[test]
    fn the_sub_question_card_is_empty_when_there_are_no_sub_scores() {
        // A config predating the feature must not gain an empty card.
        let r = report_with_sub_scores(vec![reading("capex_vs_cashflow", 14.0, 50.0, "strain")]);
        let mut bare = r.clone();
        bare.sub_scores.clear();
        assert!(sub_questions_card(&bare).is_empty());
    }

    #[test]
    fn the_exposure_card_states_that_its_first_column_is_NOT_total_debt() {
        // THE CONFUSION THIS PREVENTS. The column was headed "debt/CFO" and the field was documented as
        // "Total long-term debt". Neither said that the number is LONG-TERM NOTES PAYABLE — so a reader
        // could set it beside Oracle's ~$129.5bn total combined debt and get a different answer for the
        // same company, with nothing on the page explaining why. Measured: the narrow ratio reads 2.68x
        // where a total-debt ratio reads ~2.8x, and a fiscal-year basis reads 3.83x.
        //
        // This guards the WORDING, because the wording IS the fix here: no arithmetic changed, so nothing
        // else in the suite would fail if the disclosure were deleted.
        let mut r = report_with_sub_scores(vec![]);
        r.exposure = vec![crate::exposure::CompanyExposure {
            ticker: "ORCL".into(),
            debt_to_cfo: Some(2.68),
            near_term_to_cfo: Some(0.16),
            lease_to_cfo: Some(0.76),
            commitments_to_cfo: Some(0.75),
            rpo_to_revenue: Some(9.83),
            notes: vec![],
        }];
        let h = exposure_card(&r);

        assert!(
            h.contains("NOT total debt"),
            "the card must say outright that the column is not total debt"
        );
        assert!(
            h.contains("LongTermNotesPayable"),
            "the card must name the tag Oracle actually files, not just 'debt'"
        );
        assert!(
            h.contains("129.5"),
            "the card must give the total-debt figure it is NOT, so the reader can see the gap"
        );
        assert!(
            !h.contains("<th>debt/CFO</th>"),
            "the ambiguous 'debt/CFO' header must not come back"
        );
    }
}
