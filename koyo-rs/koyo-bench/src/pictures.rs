//! The pictures command: what it costs to keep a picture of a tab, sharp, and to show it
//! again, by every way there is to do it on a Mac. A pane's frame of a page (`page`) is made
//! smaller to each width, compressed, kept and made paintable again by each way
//! (`pipeline`), each stage timed in wall and CPU time, and what's shown is held to a careful
//! downscale of the same size (`quality`). Today's capture is timed apart (`capture`).

mod capture;
mod clock;
mod cpu;
mod frame;
mod image_io;
mod metal;
mod page;
mod pipeline;
mod quality;
mod quartz;
mod table;
mod vt;

use std::io::Write as _;

use anyhow::{Context as _, Result};
use serde::Serialize;

use self::capture::Capture;
use self::frame::Size;
use self::pipeline::{Kind, Row, Source};
use crate::report::{self, Machine};
use crate::suite::progress;

/// Runs of each stage before the timed ones, so caches, sessions and pools are warm.
const WARMUP: usize = 3;

/// The widths pictures are kept at, besides the frame's own.
const WIDTHS: [u32; 4] = [640, 960, 1280, 1600];

#[derive(Serialize)]
pub struct Results {
    pub timestamp: String,
    pub machine: Machine,
    pub build_profile: &'static str,
    pub runs: usize,
    pub pages: Vec<PageInfo>,
    pub captures: Vec<Capture>,
    pub rows: Vec<Row>,
}

#[derive(Serialize)]
pub struct PageInfo {
    pub name: String,
    pub file: String,
    pub hash: String,
}

/// Every way at every width on every page whose description has one of `only`'s texts in it,
/// `runs` timed runs each.
pub fn run(only: &str, runs: usize) -> Result<()> {
    let pages = page::ensure()?;
    let wanted = |what: &str| only.split(',').any(|text| what.contains(text));
    let mut results = Results {
        timestamp: chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        machine: report::machine(),
        build_profile: report::build_profile(),
        runs,
        pages: Vec::new(),
        captures: Vec::new(),
        rows: Vec::new(),
    };
    for page in &pages {
        let name = page.name();
        results.pages.push(PageInfo {
            name: name.clone(),
            file: page.file.clone(),
            hash: page.hash.clone(),
        });
        if wanted(&format!("{name} capture")) {
            progress(&format!("{name}: today's capture"))?;
            results.captures.push(capture::measure(page, runs)?);
        }
        let source = Source {
            frame: page.frame.clone(),
            surface: vt::upload(&page.frame)?,
        };
        for size in sizes(page.frame.size) {
            let reference = quality::reference(&source.frame, size)?;
            for kind in Kind::ALL {
                let what = format!("{name} {} {}", kind.name(), size.width);
                if !wanted(&what) {
                    continue;
                }
                progress(&what)?;
                let mut row = pipeline::measure(kind, &source, size, &reference, runs)
                    .with_context(|| format!("measuring {what}"))?;
                row.page.clone_from(&name);
                results.rows.push(row);
            }
        }
    }
    let path = report::write_json(&format!("pictures-{}", results.timestamp), &results)?;
    let mut out = std::io::stdout().lock();
    write!(out, "{}", table::table(&results)?)?;
    writeln!(out, "\nresults: {}", path.display())?;
    Ok(())
}

/// Every width a picture is kept at, the frame's own last, each with the frame's shape.
fn sizes(frame: Size) -> Vec<Size> {
    WIDTHS
        .into_iter()
        .filter(|&width| width < frame.width)
        .chain([frame.width])
        .map(|width| frame.at_width(width))
        .collect()
}
