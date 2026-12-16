//! Measures what the code editor costs the main thread on large files: opening them,
//! scrolling, typing, resizing and searching, each as the time from one input event through
//! the full frame drawn after it. The numbers are the baseline later editor work is judged
//! against; see README.md for the scenarios and their budgets.

mod finder;
mod fixtures;
mod generate;
mod harness;
mod pictures;
mod repo;
mod report;
mod run;
mod scan;
mod scenarios;
mod stats;
mod suite;
mod term;

use std::io::Write as _;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};

use crate::fixtures::{FIXTURES_DIR, RESULTS_DIR};
use crate::scenarios::Scenario;
use crate::stats::Deadline;
use crate::suite::Outcome;

const USAGE: &str = "\
usage: koyo-bench <command>

  all [--only TEXT,..] [--timeout SECS]
                                       run every scenario (or those whose id contains one of
                                       the TEXTs), making the fixtures they run on first,
                                       print the table, write the JSON
  fixtures                             make every fixture only
  list                                 list the scenario ids
  pictures [--only TEXT,..] [--runs N] a tab's picture kept and shown again, every way there
                                       is (or those whose description contains one of the
                                       TEXTs), N timed runs each (default 21): tables, JSON
  run ID [--timeout SECS]              run one scenario here and print its samples as JSON

Build with --release: that's the reference.";

/// How long one scenario may take, setup included, before it's cut short.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(60);

/// Timed runs of each picture pipeline, by default.
const PICTURE_RUNS: usize = 21;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    if first.as_deref() == Some(koyo_termd::holder::WORD) {
        return koyo_termd::holder::main(args);
    }
    if first.as_deref() == Some("termd") {
        return match std::env::current_exe() {
            Ok(itself) => koyo_termd::main(args, env!("CARGO_PKG_VERSION"), itself),
            Err(error) => {
                let _ = writeln!(std::io::stderr().lock(), "koyo-bench: {error}");
                ExitCode::FAILURE
            }
        };
    }
    match cli() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(std::io::stderr().lock(), "koyo-bench: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn cli() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let timeout = flag(&args, "--timeout")?
        .map(|secs| secs.parse::<u64>().map(Duration::from_secs))
        .transpose()
        .context("--timeout takes whole seconds")?
        .unwrap_or(DEFAULT_TIMEOUT);
    match args.first().map(String::as_str) {
        Some("all") => all(flag(&args, "--only")?.unwrap_or(""), timeout),
        Some("fixtures") => {
            let infos = fixtures::ensure(|_| true)?;
            let mut out = std::io::stdout().lock();
            for info in infos {
                writeln!(
                    out,
                    "{:<14} {:>11} bytes {:>9} lines {:>7} files  {}",
                    info.name, info.bytes, info.lines, info.files, info.file
                )?;
            }
            Ok(())
        }
        Some("pictures") => {
            let runs = flag(&args, "--runs")?
                .map(str::parse::<usize>)
                .transpose()
                .context("--runs takes a whole number")?
                .unwrap_or(PICTURE_RUNS);
            pictures::run(flag(&args, "--only")?.unwrap_or(""), runs)
        }
        Some("list") => {
            let mut out = std::io::stdout().lock();
            for scenario in Scenario::all() {
                writeln!(out, "{}", scenario.id())?;
            }
            Ok(())
        }
        Some("run") => {
            let id = args.get(1).context("run takes a scenario id; see `list`")?;
            let scenario = Scenario::from_id(id).with_context(|| format!("no scenario {id}"))?;
            let measured = run::run(scenario, Deadline::new(timeout))?;
            let mut out = std::io::stdout().lock();
            serde_json::to_writer(&mut out, &measured)?;
            writeln!(out)?;
            Ok(())
        }
        _ => {
            let mut out = std::io::stdout().lock();
            writeln!(out, "{USAGE}")?;
            writeln!(
                out,
                "Fixtures go to {FIXTURES_DIR}/, results to {RESULTS_DIR}/."
            )?;
            Ok(())
        }
    }
}

/// The value after `name`, if `name` was given.
fn flag<'a>(args: &'a [String], name: &str) -> Result<Option<&'a str>> {
    let Some(at) = args.iter().position(|arg| arg == name) else {
        return Ok(None);
    };
    match args.get(at + 1) {
        Some(value) => Ok(Some(value)),
        None => bail!("{name} needs a value"),
    }
}

fn all(only: &str, timeout: Duration) -> Result<()> {
    let scenarios: Vec<Scenario> = Scenario::all()
        .into_iter()
        .filter(|scenario| only.split(',').any(|text| scenario.id().contains(text)))
        .collect();
    if scenarios.is_empty() {
        bail!("no scenario id contains {only:?}; see `list`");
    }
    let fixtures =
        fixtures::ensure(|fixture| (scenarios.iter()).any(|scenario| scenario.fixture == fixture))?;
    let timestamp = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let outcomes = suite::run_all(&scenarios, timeout)?;
    let scale_factor = outcomes.iter().find_map(|(_, outcome)| match outcome {
        Outcome::Measured(measured) if measured.scale_factor > 0. => Some(measured.scale_factor),
        _ => None,
    });
    let rows = report::rows(outcomes, &fixtures);
    let results = report::Results {
        timestamp,
        machine: report::machine(),
        build_profile: report::build_profile(),
        versions: report::versions(),
        window: report::window(scale_factor),
        timeout_s: timeout.as_secs(),
        fixtures,
        scenarios: rows,
    };
    let path = report::write_json(&results.timestamp, &results)?;
    let mut out = std::io::stdout().lock();
    write!(out, "{}", report::table(&results)?)?;
    writeln!(out, "\nresults: {}", path.display())?;
    Ok(())
}
