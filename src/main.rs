//! CLI entry point.

use bubble_watch::{config::Config, model::Reading, report};
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "bubble-watch",
    version,
    about = "Assess whether the AI capex/equity boom is a bubble, with published weights and auditable math.",
    long_about = "Reports a composite bubble-stress score derived from documented indicators. \
Every weight, anchor and threshold lives in config/indicators.toml. Indicators whose sources \
are unavailable are reported as gaps and contribute nothing — they are never imputed.\n\n\
This tool does not predict when a market will reverse, and it is not investment advice."
)]
struct Cli {
    /// Path to the indicator configuration.
    #[arg(long, global = true, default_value = "config/indicators.toml")]
    config: PathBuf,

    /// Use only cached responses; never touch the network.
    #[arg(long, global = true)]
    offline: bool,

    /// Directory for the HTTP response cache.
    #[arg(long, global = true, default_value = "data/cache")]
    cache_dir: PathBuf,

    /// Print the HTTP request log to stderr.
    #[arg(long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Fetch all sources and report source health.
    Fetch {
        /// Write the raw retrieved observations to this path as JSON. Used to
        /// capture a real, committed fixture so the offline test suite and the
        /// golden report run against genuine market data rather than invented
        /// numbers.
        #[arg(long)]
        dump_observations: Option<PathBuf>,
    },
    /// Compute and print the composite score.
    Score {
        /// Emit compact JSON instead of a human summary.
        #[arg(long)]
        json: bool,
    },
    /// Write a JSON report and a self-contained HTML dashboard.
    Report {
        /// Output directory.
        #[arg(long, default_value = ".")]
        out: PathBuf,
        /// Base filename (without extension).
        #[arg(long, default_value = "bubble-report")]
        name: String,
        /// Directory holding the run archive used for direction of travel.
        #[arg(long, default_value = "data/history")]
        history_dir: PathBuf,
        /// Do not append this run to the archive.
        #[arg(long)]
        no_record: bool,
    },
    /// Show exactly how the composite was built, indicator by indicator.
    Explain,
    /// Scan the cohort's 10-Ks for circular-financing disclosure edges, by naming a
    /// counterparty. Networked. Reports SILENCE separately from a zero, because a
    /// counterparty named nowhere is a coverage limit, not a clean bill of health.
    Circular {
        /// Search window start (YYYY-MM-DD).
        #[arg(long, default_value = "2024-01-01")]
        start: String,
        /// Search window end (YYYY-MM-DD). Defaults to TODAY, not a fixed date.
        ///
        /// A pinned default silently freezes the scan: every later run re-reads the same
        /// window and cannot see a new disclosure, while still looking successful.
        #[arg(long, default_value = "")]
        end: String,
        /// Pause between requests, in milliseconds. EDGAR rate-limits.
        #[arg(long, default_value_t = 200)]
        pause_ms: u64,
        /// Emit the full `ScanResult` as JSON instead of the human table.
        ///
        /// Exists so downstream tooling (the Jev reading-queue ranker) consumes a
        /// stable typed contract rather than screen-scraping a formatted table.
        /// The scan itself is unchanged; only the rendering differs.
        #[arg(long)]
        json: bool,
    },
    /// Survey FUND holdings of private AI companies from NPORT-P filings. Networked.
    ///
    /// This is the investor side of the circular loop with dollar values attached. It is a
    /// LOWER BOUND on institutional exposure: only US-registered funds file N-PORT, so
    /// sovereign funds, family offices and the strategic corporate investors are absent.
    Holdings {
        /// Search window start (YYYY-MM-DD).
        #[arg(long, default_value = "2025-01-01")]
        start: String,
        /// Search window end (YYYY-MM-DD).
        #[arg(long, default_value = "2026-09-20")]
        end: String,
        /// How many filings per name to fetch and parse.
        #[arg(long, default_value_t = 3)]
        per_name: usize,
        /// Pause between requests, in milliseconds.
        #[arg(long, default_value_t = 250)]
        pause_ms: u64,
    },
    /// Probe each source and print its health.
    Sources,
    /// Attribute the composite's recorded history to MODEL changes versus MARKET movement.
    ///
    /// Exists because a composite that can be raised by editing the model, and that reports no
    /// distinction between that and a genuine market move, will be misread by default.
    Drift {
        /// Directory holding the run archive.
        #[arg(long, default_value = "data/history")]
        history_dir: PathBuf,
    },
    /// Show direction of travel: the recorded run history and the delta against
    /// the most recent comparable baseline.
    Trend {
        /// Directory holding the run archive.
        #[arg(long, default_value = "data/history")]
        history_dir: PathBuf,
    },
    /// Generate the self-contained site (dashboard + per-day reports + index)
    /// into a directory that can be served with any static file server.
    Site {
        /// Output directory. Defaults to the configured site directory.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Directory holding the run archive.
        #[arg(long, default_value = "data/history")]
        history_dir: PathBuf,
        /// Do not append this run to the archive.
        ///
        /// WHY THIS EXISTS. `report` has had this flag all along and `site` had not, so re-rendering the
        /// dashboard to LOOK at it — which is a read, not a measurement — silently appended a second
        /// row for the same day. The archive is the measurement history; a display refresh should not be
        /// able to write to it. Discovered 2026-10-16 when regenerating the dashboard to see the day's
        /// fixes and finding no way to avoid polluting the series.
        #[arg(long)]
        no_record: bool,
        /// Also write the dated per-run report (HTML + JSON) into this directory.
        ///
        /// WHY THIS EXISTS, and it is a performance fix with a correctness bonus. The daily script used
        /// to run the FULL pipeline THREE times — `site` to record and rebuild the dashboard, then
        /// `score --json` purely to read a date out of the run, then `report` to write the dated files —
        /// and each invocation re-fetches every source from scratch. Measured 2026-10-17: that pushed
        /// the job past its 900 s `TimeoutStartSec` and systemd killed it mid-`report`, so the day's
        /// per-run report was never written at all (`start operation timed out`).
        ///
        /// The date is taken from THIS run's own `generated_at`, which also removes a hazard the shell
        /// used to carry: `date +%F` is the LOCAL date while the archive records UTC, so after 17:00
        /// Pacific the two disagree and a report lands under one name beside an archive row dated
        /// another. Deriving both from the same instant makes that impossible rather than documented.
        #[arg(long)]
        report_out: Option<PathBuf>,
    },
    /// Report which recent days have NO archive row.
    ///
    /// A daily series with a hole in it is a SILENT failure: nothing errors, the
    /// trend simply spans a gap as though the missing days never existed. Measured
    /// 2026-09-24: the host was off across the 13:30 timer slot and `Persistent=true`
    /// did not fire a catch-up run, so that day is absent with no trace anywhere in
    /// the output. This makes a missed run a visible gap instead.
    Doctor {
        /// Directory holding the run archive.
        #[arg(long, default_value = "data/history")]
        history_dir: PathBuf,
        /// How many days back to check.
        #[arg(long, default_value_t = 30)]
        days: i64,
    },
    /// Report whether this BINARY was built from the source tree it names, and exit
    /// non-zero if it was not.
    ///
    /// WHY THIS IS A COMMAND. The hazard it answers is a leaked falsification:
    /// `scripts/falsify.sh` restores the mutated SOURCE and proves the restore, but
    /// its `cargo test` builds the BINARY target from the mutated source too, and
    /// nothing used to check the artifact afterwards. A binary built from other
    /// source is invisible from the outside — same name, same path, and a clean
    /// working tree — so a scheduler can only ask it a question. This is that
    /// question, with the exit code as the machine-readable answer:
    ///
    ///   * `0` — VERIFIED: the tree is byte-identical to the one this binary was
    ///     compiled from, so the run may record.
    ///   * `5` — not verified (MISMATCH or UNKNOWN). `scripts/daily-refresh.sh`
    ///     rebuilds and, if it still cannot verify, REFUSES to run: a run recorded
    ///     by a binary built from other source is a falsified measurement in the
    ///     archive.
    ///
    /// The recording path refuses anyway (`history::decide_record`); this exists so
    /// the shell can act BEFORE running anything, and so a human can see both
    /// fingerprints side by side.
    ArtifactCheck,
}

fn main() {
    let cli = Cli::parse();

    if let Err(e) = run(&cli) {
        eprintln!("error: {}", e);
        std::process::exit(2);
    }
}

fn load_config(cli: &Cli) -> Result<Config, String> {
    Config::load(&cli.config).map_err(|e| e.to_string())
}

fn run(cli: &Cli) -> Result<(), String> {
    // BEFORE THE CONFIG IS LOADED. `artifact-check` is a question about this BINARY and
    // the tree it was built from; it does not read an indicator, and `scripts/daily-refresh.sh`
    // has to be able to ask it before it can trust any other command.
    if matches!(cli.cmd, Cmd::ArtifactCheck) {
        return artifact_check();
    }

    let cfg = load_config(cli)?;
    let cache = if cli.cache_dir.as_os_str().is_empty() {
        None
    } else {
        Some(cli.cache_dir.clone())
    };

    match &cli.cmd {
        Cmd::Holdings {
            start,
            end,
            per_name,
            pause_ms,
        } => {
            let fetcher = bubble_watch::http::Fetcher::new(cli.offline, cache.clone());
            let mut all: Vec<bubble_watch::sources::nport::FundHolding> = Vec::new();
            let mut errors: Vec<String> = Vec::new();
            let mut unfound: Vec<String> = Vec::new();
            let mut unparsed: Vec<String> = Vec::new();

            for name in bubble_watch::sources::nport::PRIVATE_AI_NAMES {
                match bubble_watch::sources::nport::find_filings(
                    &fetcher, name, start, end, *per_name,
                ) {
                    Ok(filings) if filings.is_empty() => unfound.push(name.to_string()),
                    Ok(filings) => {
                        for (filer_cik, date, id) in filings {
                            let (filer, cik) = filer_cik
                                .split_once('|')
                                .unwrap_or((filer_cik.as_str(), ""));
                            let Some(url) = bubble_watch::sources::nport::document_url(cik, &id)
                            else {
                                unparsed.push(format!("{}: unparseable id {}", name, id));
                                continue;
                            };
                            match fetcher.get(
                                &url,
                                "bubble-watch/0.1 (research; contact: research@example.invalid)",
                            ) {
                                Ok(xml) => {
                                    let (mut hs, dropped) =
                                        bubble_watch::sources::nport::parse_holdings(
                                            &xml,
                                            filer,
                                            cik,
                                            &date,
                                            &[*name],
                                        );
                                    if dropped > 0 {
                                        unparsed.push(format!(
                                            "{}: {} holding(s) in {} dropped for a missing valUSD",
                                            name, dropped, filer
                                        ));
                                    }
                                    all.append(&mut hs);
                                }
                                Err(e) => errors.push(format!("{} {}: {}", name, url, e)),
                            }
                            std::thread::sleep(std::time::Duration::from_millis(*pause_ms));
                        }
                    }
                    Err(e) => errors.push(format!("{}: {}", name, e)),
                }
            }

            println!("PRIVATE-AI HOLDINGS IN US-REGISTERED FUNDS (from NPORT-P)");
            println!("{}", "=".repeat(72));
            all.sort_by(|a, b| {
                b.val_usd
                    .partial_cmp(&a.val_usd)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            println!(
                "Holdings parsed: {}. Query errors: {}.",
                all.len(),
                errors.len()
            );
            println!();
            if !all.is_empty() {
                println!(
                    "{:>16}  {:<11} {:<34} {}",
                    "VALUE (USD)", "HOLDING", "FILED NAME", "L3?"
                );
                for h in &all {
                    println!(
                        "{:>16.0}  {:<11} {:<34} {}",
                        h.val_usd,
                        h.holding,
                        h.filed_name.chars().take(34).collect::<String>(),
                        if h.fair_value_level == Some(3) {
                            "LEVEL 3"
                        } else {
                            ""
                        }
                    );
                }
                let l3 = all.iter().filter(|h| h.fair_value_level == Some(3)).count();
                println!();
                println!(
                    "{} of {} holdings are FAIR-VALUE LEVEL 3 — valued from UNOBSERVABLE inputs,",
                    l3,
                    all.len()
                );
                println!(
                    "so the dollar figures are the filer's own estimate, not a transaction price."
                );
            }
            if !unfound.is_empty() {
                println!();
                println!("NAMES WITH NO HOLDING FOUND (a coverage limit, not a clean result):");
                for n in &unfound {
                    println!(
                        "  ! {} — only US-registered funds file N-PORT. Sovereign funds,",
                        n
                    );
                    println!(
                        "    family offices and the STRATEGIC corporate investors whose stakes"
                    );
                    println!("    are the actual circularity are NOT covered by this source.");
                }
            }
            if !unparsed.is_empty() {
                println!();
                println!("DROPPED / UNPARSABLE (reported, never zeroed):");
                for u in &unparsed {
                    println!("  ! {}", u);
                }
            }
            if !errors.is_empty() {
                println!();
                println!("QUERY ERRORS:");
                for e in &errors {
                    println!("  ! {}", e);
                }
            }
            Ok(())
        }
        Cmd::Circular {
            start,
            end,
            pause_ms,
            json,
        } => {
            let fetcher = bubble_watch::http::Fetcher::new(cli.offline, cache.clone());
            // A FROZEN WINDOW IS A SILENT FAILURE. This used to default to a hardcoded
            // 2026-09-20, so every future run would re-read the same filings and never see
            // a disclosure published after that date -- with no error and no visibly
            // different output, because the old edges keep matching. The window end
            // therefore tracks today unless it is pinned explicitly.
            let end = if end.is_empty() {
                bubble_watch::now_date()
            } else {
                end.clone()
            };
            let res = bubble_watch::sources::circularity::scan(&fetcher, start, &end, *pause_ms);
            // Machine-readable mode first: consumers get the typed ScanResult, including
            // the `silent` and `errors` fields, so a coverage gap cannot be silently
            // dropped by a downstream reader that only looks at `edges`.
            if *json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&res).map_err(|e| e.to_string())?
                );
                return Ok(());
            }
            println!("CIRCULAR-FINANCING DISCLOSURE SCAN");
            println!("{}", "=".repeat(72));
            println!(
                "Filers scanned: {}. Edges found: {}. Failed queries: {}.",
                res.filers_scanned,
                res.edges.len(),
                res.errors.len()
            );
            println!();
            if res.edges.is_empty() {
                println!("No disclosure edges found. This is NOT a clean result — see the");
                println!("silence notes below before reading anything into it.");
            } else {
                println!(
                    "{:<7} {:<12} {:>5}  {}",
                    "FILER", "COUNTERPARTY", "HITS", "LATEST FILINGS"
                );
                for e in &res.edges {
                    println!(
                        "{:<7} {:<12} {:>5}  {}",
                        e.filer,
                        e.counterparty,
                        e.hits,
                        e.dates
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    );
                    if let Some(p) = &e.verified_passage {
                        println!("        verified: {}", p);
                    }
                    match &e.magnitude {
                        Some(m) => println!("        magnitude: {}", m),
                        None => println!("        magnitude: not disclosed / not yet read"),
                    }
                }
            }
            if !res.silent.is_empty() {
                println!();
                println!("COUNTERPARTIES NAMED NOWHERE (read as a coverage limit, not as safety):");
                for s in &res.silent {
                    println!("  ! {}", s);
                }
            }
            if !res.errors.is_empty() {
                println!();
                println!("FAILED QUERIES (reported, not treated as zeros):");
                for e in &res.errors {
                    println!("  ! {}", e);
                }
            }
            Ok(())
        }
        Cmd::Sources => {
            let f = bubble_watch::http::Fetcher::new(cli.offline, cache.clone());
            let obs = bubble_watch::sources::fetch_all(&f, cli.offline);
            let health = bubble_watch::sources::source_health(&obs);
            println!(
                "{:<14} {:<12} {:<16} {}",
                "SOURCE", "STATUS", "COUNTS", "DETAIL"
            );
            for s in &health {
                println!(
                    "{:<14} {:<12} {:<16} {}",
                    s.name,
                    s.status,
                    format!("{} ok / {} fail", s.ok_count, s.failed_count),
                    s.detail
                );
            }
            note_failures(&obs);
            if cli.verbose {
                println!("\nRequest log:");
                for line in f.log.borrow().iter() {
                    println!("  {}", line);
                }
            }
            // Partial failure is normal and must not look like success.
            let degraded = health.iter().any(|s| s.status != "ok");
            if degraded {
                std::process::exit(4);
            }
            Ok(())
        }
        Cmd::Fetch { dump_observations } => {
            let f = bubble_watch::http::Fetcher::new(cli.offline, cache.clone());
            let obs = bubble_watch::sources::fetch_all(&f, cli.offline);
            let n_y = obs.yahoo.len();
            let n_f = obs.fred.len();
            let n_e = obs.edgar.len();
            println!(
                "fetched: yahoo={} fred={} edgar_filers={} failures={}",
                n_y,
                n_f,
                n_e,
                obs.failures.len()
            );
            println!("retrieved_at: {}", obs.retrieved_at);
            if let Some(path) = dump_observations {
                let json = serde_json::to_string_pretty(&obs)
                    .map_err(|e| format!("cannot serialise observations: {}", e))?;
                if let Some(parent) = path.parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                std::fs::write(&path, json).map_err(|e| e.to_string())?;
                println!("wrote {}", path.display());
            }
            if n_y == 0 && n_e == 0 {
                eprintln!("all primary sources failed — nothing usable was retrieved");
                std::process::exit(3);
            }
            if cli.verbose {
                for line in f.log.borrow().iter() {
                    println!("  {}", line);
                }
            }
            Ok(())
        }
        Cmd::Score { json } => {
            let (r, _) = bubble_watch::pipeline(&cfg, cli.offline, cache.clone());
            if *json {
                println!("{}", report::json::to_json(&r, true));
            } else {
                print_human(&r);
            }
            finish_code(&r);
            Ok(())
        }
        Cmd::Report {
            out,
            name,
            history_dir,
            no_record,
        } => {
            let (r, obs) = bubble_watch::pipeline_with_history(
                &cfg,
                cli.offline,
                cache.clone(),
                history_dir,
                !*no_record,
            );
            // The daily job runs THIS command, so this is the one place a failure has to be visible.
            note_failures(&obs);
            std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
            // ORDER: say what happened, then refuse, then publish. Emitting before this point meant a
            // run that failed its own filing contract still left a page behind it — and, after the
            // dirty-build refusal landed, it also meant a refused-record run exited 2 instead of 5,
            // because the publish failure arrived first and spoke about the wrong thing.
            let build = bubble_watch::build_info::collect(Some(out.as_path()));
            // A RECORDED run is archive material and must be traceable to a commit; an unrecorded one
            // (offline, refused, `--no-record`) is scratch and is written with `dirty:true` intact.
            // Requiring a clean tree for the scratch path too would red the suite for a fact about the
            // developer's working directory — the guard that gets deleted instead of obeyed.
            let (json_path, html_path) = if !*no_record && r.trend.recorded {
                report::emit_release_pair(out, name, &r, &build, true)?
            } else {
                report::emit_pair_with_build(out, name, &r, Some(&build), true)?
            };
            println!("wrote {}", json_path.display());
            println!("wrote {}", html_path.display());
            print_human(&r);
            // `--no-record` did not ask for a row, so there is nothing to require.
            if !*no_record {
                require_recorded(&r);
            }
            finish_code(&r);
            Ok(())
        }
        Cmd::Explain => {
            let (r, obs) = bubble_watch::pipeline(&cfg, cli.offline, cache.clone());
            explain(&r, &obs);
            finish_code(&r);
            Ok(())
        }
        Cmd::Drift { history_dir } => {
            let (archive, warnings) = bubble_watch::history::load(history_dir);
            let d = bubble_watch::drift::attribute_with_cfg(&archive, &cfg);
            println!("COMPOSITE HISTORY — MODEL vs MARKET");
            println!("{}", "=".repeat(72));
            println!("{}", d.statement());
            println!();
            println!(
                "{:<8} {:>6} {:>8} {:>8} {:>8}",
                "METHOD", "RUNS", "FIRST", "LAST", "RANGE"
            );
            for e in &d.epochs {
                println!(
                    "{:<8} {:>6} {:>8.1} {:>8.1} {:>8.2}",
                    e.methodology,
                    e.runs,
                    e.first_composite,
                    e.last_composite,
                    e.market_range()
                );
            }
            println!();
            println!(
                "Within-methodology range is the ONLY part attributable to the market. Every other \
                 movement in this table is the instrument changing."
            );
            if d.phase_changes_at_model_boundary > 0 {
                println!();
                println!(
                    "  ! The PHASE LABEL crossed at a model boundary ('{}' -> '{}'), so the TIMING \
                     OVERLAY also changed without the market moving: 'early' quotes 30-72 months \
                     and 'mid' quotes 15-42. A reader who saw the earlier range and the later one \
                     would reasonably conclude the window had halved. It had not.",
                    d.phase_first, d.phase_last
                );
            }
            for w in &warnings {
                println!("  ! {}", w);
            }
            Ok(())
        }
        Cmd::Trend { history_dir } => {
            let (r, _) = bubble_watch::pipeline_with_history(
                &cfg,
                cli.offline,
                cache.clone(),
                history_dir,
                false,
            );
            print_trend(&r);
            finish_code(&r);
            Ok(())
        }
        Cmd::Site {
            out,
            history_dir,
            no_record,
            report_out,
        } => {
            // Generate today's run, then rebuild the whole site so the dashboard reflects it
            // immediately. Recording is now opt-out: a re-render to LOOK at the dashboard is a read,
            // and it must not be able to append to the measurement archive.
            //
            // THE START RECORD GOES DOWN BEFORE ANY WORK. A run that is killed mid-fetch leaves
            // nothing behind, so without this the archive cannot tell "failed" from "never ran" —
            // which is how 2026-12-17's timeout and 2026-12-21's missing day went unseen.
            let start_build = bubble_watch::build_info::collect(cache.as_deref());
            let (attempt_path, abandoned) =
                match bubble_watch::attempts::begin(history_dir, &start_build.commit, chrono::Utc::now())
                {
                    Ok(x) => x,
                    Err(e) => {
                        eprintln!("warning: could not write the start record: {e}");
                        (PathBuf::new(), Vec::new())
                    }
                };
            for d in &abandoned {
                eprintln!(
                    "attempt {d}: start record with no finalization — the previous run never finished \
                     it. Recorded as abandoned by this run (see data/history/attempts/)."
                );
            }
            let (r, _) = bubble_watch::pipeline_with_history(
                &cfg,
                cli.offline,
                cache.clone(),
                history_dir,
                !*no_record,
            );
            let dir = out.clone().unwrap_or_else(|| PathBuf::from("site"));
            let mut published: Vec<String> = Vec::new();
            gen_site(&dir, history_dir, &r)?;

            // The dated per-run report, from the SAME run that just recorded and rebuilt the site.
            // One fetch, two consumers — this is what removes the second and third full pipelines.
            if let Some(rdir) = report_out {
                let date = bubble_watch::history::date_of(&r.generated_at);
                std::fs::create_dir_all(rdir).map_err(|e| e.to_string())?;
                let build = bubble_watch::build_info::collect(cache.as_deref());
                let (json_path, html_path) = report::emit_release_pair(
                    &rdir,
                    &format!("ai-bubble-watch-{}", date),
                    &r,
                    &build,
                    false,
                )?;
                println!("wrote {}", json_path.display());
                println!("wrote {}", html_path.display());
                published.push(json_path.display().to_string());
                published.push(html_path.display().to_string());
            }

            // FINALIZE: the attempt becomes a published one only now, after the pair is on disk.
            if !attempt_path.as_os_str().is_empty() {
                if let Err(e) = bubble_watch::attempts::finish(
                    &attempt_path,
                    &published,
                    chrono::Utc::now(),
                ) {
                    eprintln!("warning: could not finalize the start record: {e}");
                }
            }

            print_human(&r);
            // THE UNATTENDED PATH. This is what the 13:32 timer runs, and the thing
            // that RECORDS. A refusal here must fail the unit rather than print a
            // warning into a journal nobody reads.
            if !*no_record {
                require_recorded(&r);
            }
            finish_code(&r);
            Ok(())
        }
        Cmd::Doctor { history_dir, days } => {
            let (rows, problems) = bubble_watch::history::load(history_dir);
            for p in &problems {
                eprintln!("archive problem: {p}");
            }
            let today = bubble_watch::now_date();
            let missing = bubble_watch::history::missing_dates(&rows, &today, *days);

            println!(
                "archive: {} row(s) across {} distinct date(s), checked {} day(s) to {}",
                rows.len(),
                rows.iter()
                    .map(|r| r.date.as_str())
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                days,
                today
            );

            if missing.is_empty() {
                println!("no gaps: every day in the window has at least one run recorded");
                return Ok(());
            }

            // A gap is reported as a FAILURE, not a note: a daily instrument whose
            // history has holes silently compares across them, and that is the whole
            // reason this command exists.
            println!("\n{} GAP(S) — days with no recorded run:", missing.len());
            for d in &missing {
                println!("  {d}");
            }
            println!(
                "\nA gap is not cosmetic: `trend` spans it as though the missing days never \
                 existed, so direction of travel is computed across an interval nothing was \
                 measured in. Check whether the host was off across the timer slot (measured \
                 2026-09-24: the host booted at 13:55, after the 13:30 run, and Persistent=true \
                 did NOT fire a catch-up)."
            );
            std::process::exit(1);
        }
        Cmd::ArtifactCheck => {
            // Handled before the config is read; see the top of `run`.
            artifact_check()
        }
    }
}

/// Answer "was this binary built from the source it names?" and exit non-zero if not.
///
/// Split out of `run` so it can be reached BEFORE `Config::load`: the question is about
/// the artifact, not the model, and a scheduler has to ask it before it can trust
/// anything else the binary would say.
fn artifact_check() -> Result<(), String> {
    let s = bubble_watch::build_id::check();
    println!("ARTIFACT CHECK — was this binary built from the source it names?");
    println!("{}", "=".repeat(72));
    match std::env::current_exe() {
        Ok(p) => println!("  binary:            {}", p.display()),
        Err(e) => println!("  binary:            (could not resolve: {})", e),
    }
    println!(
        "  source tree:       {}",
        bubble_watch::build_id::SOURCE_ROOT
    );
    println!(
        "  baked fingerprint: {}  ({} file(s) at build time)",
        if s.baked().is_empty() {
            "(none — this build recorded no fingerprint)"
        } else {
            s.baked()
        },
        bubble_watch::build_id::EMBEDDED_FILES
    );
    match s.on_disk() {
        Some(d) => println!("  tree fingerprint:  {}", d),
        None => println!("  tree fingerprint:  (could not be computed)"),
    }
    println!("  verdict:           {}", s.verdict_word());
    println!();
    println!("  {}", s.summary());
    if let Some(r) = s.refusal() {
        println!();
        println!("  A run from this binary will NOT be recorded to the measurement archive.");
        println!();
        println!("  {}", wrap(&r, 72));
        std::process::exit(5);
    }
    println!();
    println!("  A run from this binary may be recorded: it was built from this tree.");
    Ok(())
}

/// Write the servable site: a dashboard, an index, and one report per recorded
/// run plus a `latest.html` alias.
///
/// Per-day reports are only written for dates present in the archive, so the
/// site never links to a page that does not exist.
fn gen_site(
    dir: &std::path::Path,
    history_dir: &std::path::Path,
    latest: &bubble_watch::model::Report,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;

    // THE CANONICAL PAGE MUST BE THE SAME DOCUMENT AS THE DATED ARTIFACT.
    // `out/<date>.html` is rendered from the JSON as it was written to disk (see
    // `report::emit_pair_with_build`), so `site/latest.html` must come from the same round-trip or
    // the two disagree whenever a float lands on a rounding boundary. Measured 2026-12-17:
    // `gpu_rents` delta printed +11.1 from the in-memory Report and +11.2 from the JSON, the two
    // files had the same byte length and different hashes, and `status.sh`'s `latest:` check —
    // which matches the canonical page to an artifact by content hash — failed for a reason no
    // reader could have guessed from the page. Round-trip first, then render one thing.
    let round_tripped: bubble_watch::model::Report =
        serde_json::from_str(&bubble_watch::report::json::to_json(latest, false)).map_err(|e| {
            format!("the current report does not survive its own JSON round-trip: {e}")
        })?;
    let latest = &round_tripped;

    let (points, warnings) = bubble_watch::history::load(history_dir);
    for w in &warnings {
        eprintln!("warning: {}", w);
    }
    let series = bubble_watch::history::daily_series(&points);

    // Publish the archived per-run report pages into the site, so any past date
    // can be opened in full.
    let archived = bubble_watch::history::reports_dir(history_dir);
    let mut report_pages = std::collections::BTreeSet::new();
    if let Ok(entries) = std::fs::read_dir(&archived) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(date) = name.strip_suffix(".html") {
                let dst = dir.join(&name);
                if std::fs::copy(e.path(), &dst).is_ok() {
                    report_pages.insert(date.to_string());
                }
            }
        }
    }

    // The current run's own report, plus aliases for convenience.
    std::fs::write(dir.join("latest.html"), report::html::render(latest))
        .map_err(|e| e.to_string())?;
    let today = bubble_watch::history::date_of(&latest.generated_at);
    std::fs::write(
        dir.join(format!("{}.html", today)),
        report::html::render(latest),
    )
    .map_err(|e| e.to_string())?;
    report_pages.insert(today.clone());

    let have_page = |d: &str| report_pages.contains(d);

    std::fs::write(
        dir.join("dashboard.html"),
        report::html::render_dashboard(&series, Some(latest), cfg_sparkline_points(), &have_page),
    )
    .map_err(|e| e.to_string())?;
    std::fs::write(dir.join("index.html"), report::html::render_index())
        .map_err(|e| e.to_string())?;

    // A plain-text copy of the series, so the history is usable without a
    // browser and diffable in git.
    let mut csv = String::from("date,composite,coverage,phase\n");
    for p in &series {
        csv.push_str(&format!(
            "{},{:.4},{:.4},{}\n",
            p.date, p.composite, p.coverage, p.phase
        ));
    }
    std::fs::write(dir.join("series.csv"), csv).map_err(|e| e.to_string())?;

    println!("wrote {}", dir.join("dashboard.html").display());
    println!("wrote {}", dir.join("index.html").display());
    println!("wrote {}", dir.join("latest.html").display());
    println!("wrote {}", dir.join("series.csv").display());
    println!(
        "site contains {} recorded run(s); {} full report page(s) published",
        series.len(),
        report_pages.len()
    );
    Ok(())
}

/// Sparkline length, read from the shipped config so the site and the report
/// agree on how much history to draw.
fn cfg_sparkline_points() -> usize {
    Config::load(std::path::Path::new("config/indicators.toml"))
        .map(|c| c.trend.sparkline_points)
        .unwrap_or(30)
}

/// Direction of travel, in a form that makes the comparability rule visible
/// rather than merely implied.
fn print_trend(r: &bubble_watch::model::Report) {
    println!("DIRECTION OF TRAVEL");
    println!("{}", "=".repeat(72));
    println!("{}", wrap(&r.layman.direction_of_travel, 72));
    println!();

    for w in &r.trend.warnings {
        println!("  ! {}", w);
    }

    println!(
        "recorded runs (one per date, newest last): {}",
        r.trend.points.len()
    );
    if r.trend.points.is_empty() {
        println!("  (no runs recorded yet)");
    } else {
        println!(
            "  {:<12} {:>9} {:>9}  {}",
            "DATE", "COMPOSITE", "COVERAGE", "PHASE"
        );
        for p in &r.trend.points {
            println!(
                "  {:<12} {:>9.2} {:>8.0}%  {}",
                p.date,
                p.composite,
                p.coverage * 100.0,
                p.phase
            );
        }
    }
    println!("{}", "-".repeat(72));

    match &r.trend.delta {
        Some(d) => {
            println!(
                "vs {} ({:.0} days): composite {:+.2} -> {}  [{} phase {} {} phase]",
                d.baseline_date,
                d.elapsed_days,
                d.composite_delta,
                d.direction.as_str(),
                d.phase_then,
                if d.phase_changed { "->" } else { "=" },
                d.phase_now
            );
            println!(
                "baseline coverage {:.0}% vs current {:.0}% (within tolerance)",
                d.baseline_coverage * 100.0,
                r.coverage * 100.0
            );
            if !d.indicators.is_empty() {
                println!();
                println!(
                    "  {:<26} {:>9} {:>9} {:>8}  {}",
                    "INDICATOR", "THEN", "NOW", "CHANGE", "DIRECTION"
                );
                for i in &d.indicators {
                    println!(
                        "  {:<26} {:>9.1} {:>9.1} {:>+8.1}  {}",
                        i.id,
                        i.baseline_stress,
                        i.current_stress,
                        i.delta,
                        i.direction.as_str()
                    );
                }
            }
        }
        None => {
            println!("No delta reported.");
            if let Some(reason) = &r.trend.reason {
                println!("{}", wrap(reason, 72));
            }
        }
    }
    println!("{}", "=".repeat(72));
    println!(
        "The trend is CONTEXT only: it never enters the composite, which is derived above it."
    );
}

fn finish_code(r: &bubble_watch::model::Report) {
    if r.data_quality.available_weight == 0.0 {
        std::process::exit(3);
    }
    if r.coverage < 0.5 {
        std::process::exit(4);
    }

    // THREE OUTCOMES, NOT TWO — AND THE MESSAGE IS DERIVED FROM `failures[]`, NOT RETYPED.
    //
    // THE DEFECT THIS REPLACES. This block matched `403` and reported it as "refused for want of a
    // CREDENTIAL". From 2026-12-18 to 2026-12-29 the 403 was EIA's edge refusing a PUBLIC .xlsx
    // (no key is sent to that URL at all — the same fetch worked through 12-17), so the message sent
    // the next person looking for an API key that does not exist, while `failures[]` in the very
    // artifact quoted the server's own words saying "Access Denied". That is the failures[]-vs-reason
    // split one layer down: the taxonomy was a second author of the same event, and it was the one
    // a person acted on.
    //
    // AND the other half: exit 6 FAILED the unit for a run that HAD published. So from 12-18 the
    // unit sat in `failed` state every day beside a perfectly good artifact, `systemctl is-failed`
    // meant nothing, and the daily red became background noise. A status code that lies is worse
    // than no status code.
    //
    // So: classify each failure from its own recorded reason, quote that reason rather than
    // paraphrasing it, and use three outcomes —
    //   exit 0  published clean;
    //   exit 7  PUBLISHED DEGRADED: the pair is on disk and complete, some sources were not;
    //           the unit lists 7 in SuccessExitStatus, so it does not fail — the artifact carries
    //           the loss in its build block and failures[];
    //   exit 6  a source said 401 / refused credentials. That is an auth fault, it does not clear by
    //           itself, and it still fails the unit.
    let classify = |f: &bubble_watch::model::SourceFailure| -> &'static str {
        bubble_watch::model::failure_kind(&f.reason)
    };
    let quote = |f: &bubble_watch::model::SourceFailure| -> String {
        // The server's own words, on one line, truncated. Whoever reads this should not have to open
        // the artifact to learn what the server said.
        let one = f.reason.split_whitespace().collect::<Vec<_>>().join(" ");
        if one.chars().count() > 160 {
            format!("{}…", one.chars().take(160).collect::<String>())
        } else {
            one
        }
    };
    let auth: Vec<&bubble_watch::model::SourceFailure> = r
        .failures
        .iter()
        .filter(|f| classify(f) == "credential")
        .collect();
    if !auth.is_empty() {
        eprintln!();
        eprintln!(
            "error: {} source(s) refused this run for want of a CREDENTIAL (exit 6).",
            auth.len()
        );
        for f in &auth {
            eprintln!("       {} — {}", f.source, quote(f));
        }
        eprintln!(
            "       The report and the archive row were still written; systemd will mark the unit \
             failed."
        );
        std::process::exit(6);
    }

    // PUBLISHED BUT DEGRADED — not a failed run. Named rather than silently exited 0, so the
    // journal says which source was missing and why, and `is-failed` keeps meaning one thing.
    let degraded: Vec<&bubble_watch::model::SourceFailure> = r
        .failures
        .iter()
        .filter(|f| matches!(classify(f), "rate-limited" | "access-blocked"))
        .collect();
    if !degraded.is_empty() {
        eprintln!();
        eprintln!(
            "note: published DEGRADED (exit 7): the pair is on disk; {} source(s) were not \
             available this run:",
            degraded.len()
        );
        for f in &degraded {
            eprintln!("       {:<24} {} — {}", f.source, classify(f), quote(f));
        }
        eprintln!(
            "       Exit 7 is listed in SuccessExitStatus, so the unit does not fail: the deliverable \
             exists and the gap is recorded here and in failures[]."
        );
        std::process::exit(7);
    }
}

/// A run that ASKED to record a measurement and did not record one must FAIL.
///
/// WHY THIS EXISTS. The recording rules (offline, and a binary that cannot account
/// for its own source — see `history::decide_record`) push a `NOT RECORDED` warning
/// onto the report, and that warning reaches the HTML, the JSON and the terminal.
/// That is not enough for the unattended path: `scripts/daily-refresh.sh` runs
/// `site` from systemd and propagates its exit code, so a run that quietly recorded
/// nothing would leave the archive one day short, the dashboard stale for a day, and
/// a unit that reports SUCCESS. A silence that looks like success is exactly the
/// defect the archive rules exist to prevent.
///
/// Exit 5 is documented in README.md, SPEC.md and the daily-refresh header.
fn require_recorded(r: &bubble_watch::model::Report) {
    if r.trend.recorded {
        return;
    }
    eprintln!();
    eprintln!("error: this run asked to record a measurement and did NOT record one (exit 5).");
    eprintln!("       The reason is in the warnings above; data/history/runs.jsonl is unchanged.");
    std::process::exit(5);
}

/// Print the per-source fetch failures, if any.
///
/// WHY THIS IS SHARED RATHER THAN INLINE. It existed only in `Cmd::Sources`, while the DAILY job runs
/// `Cmd::Report` — so the one command that runs unattended was the one that stayed silent about
/// failures. Measured 2026-10-16: `distress_events` GAPped on every run for days and the `report` output
/// said nothing about why, which cost most of a day of diagnosis. A report that cannot say what failed
/// is not a report.
fn note_failures(obs: &bubble_watch::model::Observations) {
    if obs.failures.is_empty() {
        return;
    }
    println!();
    println!("SOURCE FAILURES ({}):", obs.failures.len());
    for f in &obs.failures {
        println!("  ! [{}] {} :: {}", f.source, f.endpoint, f.reason);
    }
    println!("  These are retrieval failures, NOT zeros. An indicator that rests on one will GAP.");
}

fn print_human(r: &bubble_watch::model::Report) {
    // Plain-English summary first, so a non-specialist can read the top of the
    // output and stop there if they want to.
    println!("PLAIN-ENGLISH SUMMARY");
    println!("{}", "=".repeat(72));
    println!("{}", wrap(&r.layman.what_this_is, 72));
    println!();
    println!("{}", wrap(&r.layman.the_score, 72));
    println!();
    println!("{}", wrap(&r.layman.what_is_stretched, 72));
    println!();
    println!("{}", wrap(&r.layman.what_is_calm, 72));
    println!();
    if !r.layman.the_questions_disagree.is_empty() {
        println!("{}", wrap(&r.layman.the_questions_disagree, 72));
        println!();
    }
    println!("{}", wrap(&r.layman.what_we_cannot_measure, 72));
    println!();
    println!("{}", wrap(&r.layman.about_timing, 72));
    println!();
    println!("{}", wrap_block(&r.layman.bottom_line, 72));
    println!();
    println!("{}", "=".repeat(72));
    println!("DETAIL (for reference)");
    println!("{}", "=".repeat(72));

    println!(
        "AI Bubble Watch — composite {:.1}/100  [{}]",
        r.composite,
        r.phase.to_uppercase()
    );
    println!(
        "coverage {:.0}%  confidence {}  generated {}",
        r.coverage * 100.0,
        r.confidence,
        r.generated_at
    );
    println!("{}", "-".repeat(72));
    println!("{}", r.phase_label);
    // The sub-questions, as a table. Placed in DETAIL rather than the summary because
    // the summary already states the disagreement in prose; this is the exact
    // arithmetic behind it, with each group's own coverage shown.
    if !r.sub_scores.is_empty() {
        println!();
        println!("BY QUESTION (each scored separately over its own available weight)");
        for s in &r.sub_scores {
            let label = r
                .sub_question_labels
                .iter()
                .find(|(k, _, _, _)| k == &s.key)
                .map(|(_, _, l, _)| l.as_str())
                .unwrap_or(s.key.as_str());
            let val = match s.score {
                Some(v) => format!("{:.1}", v),
                None => "NOT MEASURED".to_string(),
            };
            println!(
                "  {:<34} {:>12}   weight {:.0}  {}/{} measured  coverage {:.0}%",
                label,
                val,
                s.weight,
                s.measured,
                s.total,
                s.coverage * 100.0
            );
        }
        println!();
        println!(
            "  These do NOT feed back into the composite ({:.1}) — the composite is",
            r.composite
        );
        println!("  byte-identical with and without them. They are the same readings,");
        println!("  scored per question instead of blended into one number.");
    }

    // Declared judgment. Printed after the falsifiers: the reader has seen what would
    // disprove the thesis, and now sees what the tool DOES NOT claim to measure.
    if !r.judgments.is_empty() {
        let against = bubble_watch::subjective::against_count(&r.judgments);
        let jonly = bubble_watch::subjective::judgment_only_count(&r.judgments);
        println!();
        println!(
            "DECLARED JUDGMENT AND UNSCORED EVIDENCE ({} entries; {} bear against the thesis, {} are judgment only)",
            r.judgments.len(), against, jonly
        );
        println!("  NOT part of the composite. A belief averaged into a measurement would destroy");
        println!("  the distinction between the two, so judgment is declared here instead.");
        for j in &r.judgments {
            println!(
                "  [{} / {} / {}] {}",
                j.bears.as_str(),
                j.basis.as_str(),
                j.confidence.as_str(),
                j.claim
            );
            println!("      evidence : {}", j.evidence);
            println!("      falsifier: {}", j.must_not);
        }
    }

    // Falsification tests. Printed BEFORE the exposure table and after the score,
    // because the reader should see what would prove the tool wrong before they
    // see a number that might otherwise only reassure them one way.
    if !r.falsifiers.is_empty() {
        let against = bubble_watch::falsifiers::counter_evidence_count(&r.falsifiers);
        println!();
        println!(
            "FALSIFICATION TESTS - what would show the bubble thesis is WRONG ({} of {} read as counter-evidence)",
            against,
            r.falsifiers.len()
        );
        for f in &r.falsifiers {
            let mark = match f.verdict {
                bubble_watch::falsifiers::Verdict::CounterEvidence => "AGAINST ",
                bubble_watch::falsifiers::Verdict::ConsistentWithBubble => "for     ",
                bubble_watch::falsifiers::Verdict::Uninformative => "n/a     ",
            };
            println!("  [{}] {}", mark, f.question);
            println!("           reading: {}", f.reading);
            println!("           verdict: {}", f.verdict.as_str());
        }
        println!(
            "  These are NOT part of the composite. Averaging evidence for and against into one"
        );
        println!("  number would merge opposite meanings, so they are reported beside it.");
    }

    // Per-company exposure. CONTEXT, not part of the composite: company-level
    // analysis and a market-level score answer different questions.
    if !r.exposure.is_empty() {
        println!();
        println!("PER-COMPANY EXPOSURE (context only - never enters the composite)");
        println!(
            "{:<8}{:>11}{:>11}{:>9}{:>14}{:>11}",
            "COMPANY", "LTnotes/CFO", "due<1y/CFO", "leases", "commitments", "RPO/rev"
        );
        println!(
            "  NOTE: LTnotes/CFO is long-term notes payable (ORCL files LongTermNotesPayable, others \n  LongTermDebtNoncurrent) over TTM cash flow. It is NOT total debt - the current portion is \n  excluded, about 6% of Oracle's borrowing. Do not compare it with a total-debt figure."
        );
        for e in &r.exposure {
            let fmt = |v: Option<f64>, partial: bool| match v {
                Some(x) => format!("{:.2}", x),
                // Never render a missing value as 0.00. An absent disclosure is
                // not a small number.
                None => {
                    if partial {
                        "n/d".to_string()
                    } else {
                        "-".to_string()
                    }
                }
            };
            println!(
                "{:<8}{:>11}{:>11}{:>9}{:>14}{:>11}",
                e.ticker,
                fmt(e.debt_to_cfo, false),
                fmt(e.near_term_to_cfo, false),
                fmt(e.lease_to_cfo, false),
                fmt(e.commitments_to_cfo, e.is_partial()),
                fmt(e.rpo_to_revenue, false)
            );
        }
        println!("  'n/d' = not disclosed; a missing figure is named, never shown as 0.00.");
        println!("  Ordered most-exposed first by a simple rank key, not a probability.");
        for e in &r.exposure {
            for n in &e.notes {
                println!("    {}: {}", e.ticker, n);
            }
        }
    }

    // The second, independent method. Printed next to the composite and never
    // reconciled with it: if the two disagree, that IS the finding.
    match &r.explosiveness {
        Some(e) => {
            println!();
            println!(
                "explosiveness test (GSADF): statistic {:.2}, {} (simulated 5% critical value {:.2})",
                e.statistic, e.significance, e.critical.p95
            );
            println!(
                "  window tested: {} to {} over {} observations",
                e.window_start_date, e.window_end_date, e.observations
            );
            println!(
                "  This is a formal hypothesis test on the price series, NOT part of the composite."
            );
            println!(
                "  If it disagrees with the score above, that disagreement is the point: the two"
            );
            println!("  measure different things and neither is a forecast.");
        }
        None => {}
    }
    match (r.analog.range_months, &r.analog.band) {
        (Some(rg), Some(b)) => println!(
            "historical analog: band '{}' — {:.0}-{:.0} months to a peak in the reference analogs (NOT a probability)",
            b, rg[0], rg[1]
        ),
        _ => println!(
            "historical analog: {}",
            r.analog.band_note.as_deref().unwrap_or("not available")
        ),
    }
    println!("{}", "-".repeat(72));
    println!(
        "{:<26} {:>6} {:>7} {:>7}",
        "INDICATOR", "WEIGHT", "STRESS", "CONTRIB"
    );
    for i in &r.indicators {
        match &i.reading {
            Reading::Scored { stress, .. } => println!(
                "{:<26} {:>6.0} {:>7.1} {:>7}",
                i.id,
                i.weight,
                stress,
                i.contribution
                    .map(|c| format!("{:.2}", c))
                    .unwrap_or_else(|| "—".into())
            ),
            Reading::Unavailable { .. } => {
                println!("{:<26} {:>6.0} {:>7} {:>7}", i.id, i.weight, "GAP", "—")
            }
        }
    }
    println!("{}", "-".repeat(72));
    if !r.data_quality.unavailable.is_empty() {
        println!("GAPS ({}):", r.data_quality.unavailable.len());
        for g in &r.data_quality.unavailable {
            println!("  {} — {}", g.id, g.reason);
        }
    }
    println!("\n{}", r.headline);
    for c in &r.caveats {
        println!("  ! {}", c);
    }
    // OPERATIONAL WARNINGS BELONG ON THE TERMINAL TOO, not only in the document.
    //
    // These reached the HTML but not the console, because the loop that prints `trend.warnings` lives in
    // `print_trend` and this function did not print them at all. So `report --offline` refused to record a
    // measurement and told the operator NOTHING -- a smaller instance of the exact defect the refusal was
    // added to prevent. A refusal nobody can hear is indistinguishable from success.
    if !r.trend.warnings.is_empty() {
        println!();
        for w in &r.trend.warnings {
            println!("  ! {}", w);
        }
    }
    println!("\n{}", r.disclaimer);
}

fn wrap_block(text: &str, width: usize) -> String {
    let mut out = String::new();
    for (i, line) in wrap(text, width - 2).lines().enumerate() {
        if i == 0 {
            out.push_str(&format!("| {}\n", line));
        } else {
            out.push_str(&format!("  {}\n", line));
        }
    }
    out.push_str(&format!("{}", "|".to_string()));
    out
}

/// Greedy word wrap, so long plain-English sentences stay readable in a
/// terminal instead of running off the edge.
fn wrap(text: &str, width: usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        if cur.is_empty() {
            cur.push_str(word);
        } else if cur.len() + 1 + word.len() <= width {
            cur.push(' ');
            cur.push_str(word);
        } else {
            lines.push(std::mem::take(&mut cur));
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines.join("\n")
}

fn explain(r: &bubble_watch::model::Report, obs: &bubble_watch::model::Observations) {
    println!("HOW THE COMPOSITE WAS BUILT");
    println!("{}", "=".repeat(72));
    let cfg = Config::load(std::path::Path::new("config/indicators.toml")).ok();
    println!(
        "composite = sum(weight_i * stress_i) / sum(weight_i) over AVAILABLE indicators only\n"
    );
    for i in &r.indicators {
        println!("[{}]  {}", i.id, i.label);
        println!("  configured weight : {}", i.weight);
        println!("  rationale         : {}", i.rationale);
        match &i.reading {
            Reading::Scored {
                stress,
                value,
                unit,
                detail,
                provenance,
            } => {
                println!("  raw value         : {:.4} {}", value, unit);
                println!("  stress            : {:.2} / 100", stress);
                println!(
                    "  contribution      : {}",
                    i.contribution
                        .map(|c| format!("{:.4}", c))
                        .unwrap_or_else(|| "0 (weight 0)".into())
                );
                if let Some(c) = cfg.as_ref().and_then(|c| c.indicator(&i.id)) {
                    let a: Vec<String> = c
                        .anchors
                        .iter()
                        .map(|p| format!("({}, {})", p[0], p[1]))
                        .collect();
                    println!("  anchors           : {}", a.join(" -> "));
                }
                println!("  detail            : {}", detail);
                println!(
                    "  provenance        : {} | {} | as of {} | retrieved {}",
                    provenance.source,
                    provenance.endpoint,
                    provenance.as_of,
                    provenance.retrieved_at
                );
            }
            Reading::Unavailable { reason } => {
                println!("  UNAVAILABLE — contributes nothing to the composite");
                println!("  reason            : {}", reason);
            }
        }
        println!();
    }
    println!("{}", "=".repeat(72));
    println!(
        "coverage {:.0}% ({} of {} weight available)",
        r.coverage * 100.0,
        r.data_quality.available_weight,
        r.data_quality.total_weight
    );
    println!(
        "sum of contributions check: {:.4} (should equal the composite {:.4})",
        r.indicators
            .iter()
            .filter_map(|i| i.contribution)
            .sum::<f64>(),
        r.composite
    );
    let _ = obs;
}
