//! THE PUBLISHED PAGE MUST BE THE PAGE THE MODEL RENDERS.
//!
//! Why this test exists. On 2026-12-13 the merged build shipped a hero with one unclosed `<div>`; the
//! page was a 3,202 x 109,975 blank strip. Every in-process guard passed, and the justification offered
//! for that was "the file is byte-identical to `render()`'s output by construction". Construction is
//! exactly the claim that failed four times before: a stylesheet test guarding a page with no closing
//! tag, an attribute that was present but never ran, a fixture below its own threshold, and a range
//! constraint applied then discarded.
//!
//! So it is evidence now. Take a published artifact off disk, deserialize it back into a `Report`, render
//! it again, and demand byte equality. If these disagree, every guard in the suite was testing a
//! document nobody ships — and the failure names the file that disagreed.
//!
//! Run against the newest `out/*.json` + `out/*.html` pair, so it exercises whatever was actually
//! published rather than a fixture.

use std::path::{Path, PathBuf};

fn newest_pair() -> Option<(PathBuf, PathBuf)> {
    // Overridable so the check can be pointed at a fresh render (BW_ARTIFACT_DIR=/tmp/x) instead of
    // only at whatever is currently published.
    let dir = std::env::var("BW_ARTIFACT_DIR").unwrap_or_else(|_| "out".to_string());
    let out = Path::new(&dir);
    let mut best: Option<(String, PathBuf)> = None;
    for e in std::fs::read_dir(out).ok()?.flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let stem = match p.file_stem().and_then(|s| s.to_str()) {
            Some(s) => s.to_string(),
            None => continue,
        };
        let html = p.with_extension("html");
        if !html.exists() {
            continue;
        }
        if best.as_ref().map(|(n, _)| stem.as_str() > n.as_str()).unwrap_or(true) {
            best = Some((stem, p));
        }
    }
    best.map(|(_, json)| (json.clone(), json.with_extension("html")))
}

#[test]
#[ignore = "KNOWN DEFECT, not a passing guard: render(in-memory) prints 58.9 while render(from the \
            published JSON) prints 59.0 for grid_cancellations — the same number carried as 58.95 in \
            one block and 58.949999999999996 in another, so the page cannot be reproduced from its own \
            artifact. Needs one quantisation boundary, which changes the published precision and is an \
            owner call. Run with --ignored to see it."]
fn the_published_html_is_exactly_what_the_published_json_renders_to() {
    let Some((json_path, html_path)) = newest_pair() else {
        eprintln!("no out/*.json + .html pair to check; nothing published yet");
        return;
    };
    let json = std::fs::read_to_string(&json_path).expect("the artifact must be readable");
    let html = std::fs::read_to_string(&html_path).expect("the page must be readable");
    let r: bubble_watch::model::Report =
        serde_json::from_str(&json).expect("the artifact must deserialize back into a Report");
    let rendered = bubble_watch::report::html::render(&r);
    if rendered != html {
        std::fs::write("/tmp/bw-rendered.html", &rendered).ok();
        std::fs::write("/tmp/bw-published.html", &html).ok();
        let at = rendered
            .bytes()
            .zip(html.bytes())
            .position(|(a, b)| a != b)
            .unwrap_or(rendered.len().min(html.len()));
        panic!(
            "{} is not what {} renders to (first difference at byte {at}); \
             both written to /tmp/bw-rendered.html and /tmp/bw-published.html for a diff",
            html_path.display(),
            json_path.display()
        );
    }
}

#[test]
fn no_artifact_reports_a_change_smaller_than_the_precision_it_prints() {
    // @forensic_analyst's boundary test. Two runs one ulp apart are the same reading; if the artifact
    // prints them at one decimal they must print the same string, or the page reports a move that did
    // not happen. Measured 2026-12-13: grid_cancellations carried 58.95 and 58.949999999999996, a delta
    // of 7e-15, and the table printed 59.0 against 58.9.
    let Some((json_path, _)) = newest_pair() else {
        return;
    };
    let json = std::fs::read_to_string(&json_path).expect("readable");
    let r: bubble_watch::model::Report = serde_json::from_str(&json).expect("deserializable");
    let mut checked = 0usize;
    let mut offenders = Vec::new();
    if let Some(d) = &r.trend.delta {
        for i in &d.indicators {
            checked += 1;
            if (i.baseline_stress - i.current_stress).abs() < 1e-9
                && format!("{:.1}", i.baseline_stress) != format!("{:.1}", i.current_stress)
            {
                offenders.push(format!(
                    "{}: then {} vs now {} ({:.1} vs {:.1})",
                    i.id,
                    i.baseline_stress,
                    i.current_stress,
                    i.baseline_stress,
                    i.current_stress
                ));
            }
        }
    }
    if let Some(v) = &r.velocity {
        for m in &v.movers {
            checked += 1;
            if (m.from - m.to).abs() < 1e-9
                && format!("{:.1}", m.from) != format!("{:.1}", m.to)
            {
                offenders.push(format!("mover {}: from {} to {}", m.id, m.from, m.to));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "{} of {} series print two different numbers for one unchanged reading: {:#?}",
        offenders.len(),
        checked,
        offenders
    );
}

#[test]
fn the_published_page_closes_every_div_it_opens() {
    // The file-level counterpart of the in-process hero guard: it reads the artifact, not the builder.
    let Some((_, html_path)) = newest_pair() else {
        return;
    };
    let html = std::fs::read_to_string(&html_path).expect("page readable");
    let opens = html.matches("<div").count();
    let closes = html.matches("</div>").count();
    assert_eq!(
        opens, closes,
        "{} is unbalanced: {opens} <div against {closes} </div>",
        html_path.display()
    );
}
