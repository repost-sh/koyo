//! The pictures command's results as tables for whoever ran it: today's capture, then each
//! page's ways and widths, then the notes.

use std::fmt::Write as _;

use super::Results;
use super::clock::Median;

pub fn table(results: &Results) -> Result<String, std::fmt::Error> {
    let mut out = String::new();
    let machine = &results.machine;
    writeln!(
        out,
        "koyo-bench pictures · {} build · {} ({} cores, {}) · medians of {} runs, wall ms (CPU ms, \
         with VideoToolbox's services' for this process)",
        results.build_profile, machine.cpu, machine.cores, machine.os, results.runs,
    )?;
    if !results.captures.is_empty() {
        captures(&mut out, results)?;
    }
    for page in &results.pages {
        let rows: Vec<_> = (results.rows.iter())
            .filter(|row| row.page == page.name)
            .collect();
        if rows.is_empty() {
            continue;
        }
        writeln!(out, "\n{} ({})", page.name, page.file)?;
        writeln!(
            out,
            "{:<22} {:>9} {:>15} {:>15} {:>15} {:>15} {:>9} {:>7} {:>6}",
            "pipeline",
            "size",
            "scale",
            "encode",
            "decode",
            "total",
            "kept KB",
            "PSNR",
            "SSIM"
        )?;
        for row in rows {
            let psnr = row
                .quality
                .psnr_db
                .map_or_else(|| "exact".to_owned(), |db| format!("{db:.2}"));
            writeln!(
                out,
                "{:<22} {:>9} {:>15} {:>15} {:>15} {:>15} {:>9.1} {:>7} {:>6.4}",
                row.pipeline,
                format!("{}x{}", row.width, row.height),
                ms(row.scale),
                ms(row.encode),
                ms(row.decode),
                ms(row.total),
                row.bytes as f64 / 1024.,
                psnr,
                row.quality.ssim,
            )?;
        }
    }
    let notes: Vec<String> = (results.rows.iter())
        .filter(|row| !row.notes.is_empty())
        .map(|row| {
            format!(
                "  {} {} {}: {}",
                row.page,
                row.pipeline,
                row.width,
                row.notes.join("; ")
            )
        })
        .collect();
    if !notes.is_empty() {
        writeln!(out, "\nnotes")?;
        for note in notes {
            writeln!(out, "{note}")?;
        }
    }
    Ok(out)
}

fn captures(out: &mut String, results: &Results) -> std::fmt::Result {
    writeln!(
        out,
        "\ntoday's capture: the engine's JPEG of the whole page (quality 70) as base64, decoded; \
         `shrink` is the stand-in's whole work on it, to a JPEG 720 wide"
    )?;
    writeln!(
        out,
        "{:<18} {:>8} {:>8} {:>15} {:>15} {:>15} {:>15} {:>15} {:>8}",
        "page",
        "jpeg KB",
        "b64 KB",
        "b64 decode",
        "image decode",
        "turbo decode",
        "zune decode",
        "shrink",
        "kept KB"
    )?;
    for capture in &results.captures {
        writeln!(
            out,
            "{:<18} {:>8.1} {:>8.1} {:>15} {:>15} {:>15} {:>15} {:>15} {:>8.1}",
            capture.page,
            capture.jpeg_bytes as f64 / 1024.,
            capture.base64_bytes as f64 / 1024.,
            ms(capture.base64_decode),
            ms(capture.decode_image),
            ms(capture.decode_turbojpeg),
            ms(capture.decode_zune),
            ms(capture.shrink_today),
            capture.shrink_today_bytes as f64 / 1024.,
        )?;
    }
    Ok(())
}

/// `1.23 (0.98)`: wall time, then CPU time, `VideoToolbox`'s services' with the process's.
fn ms(median: Median) -> String {
    format!(
        "{:.2} ({:.2})",
        median.wall,
        median.cpu + median.helpers_cpu
    )
}
