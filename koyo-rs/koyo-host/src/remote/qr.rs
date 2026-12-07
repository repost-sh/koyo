//! A code drawn for a phone to scan (`docs/remote.md` 10.1): the modules of the QR code that
//! carries it, which a terminal draws here and the app's Settings page paints, and the
//! terminal's drawing.

use koyo_gateway_control::JoinCode;
use qrcode::{Color, QrCode};

/// The light modules a reader needs round a QR code to find it: four, as the standard asks.
const QUIET_ZONE: usize = 4;
/// Black on white, from the 256 colours' cube, which a terminal's theme leaves as they are:
/// a phone reads dark modules on light whatever the terminal's own colours.
const DARK_ON_LIGHT: &str = "\x1b[38;5;16;48;5;231m";
const PLAIN: &str = "\x1b[0m";

/// The modules of the QR code that carries `code` as a phone scans it (`{code:#}`), row by
/// row, `true` where a module is dark: a square, with no quiet zone, which whoever draws it
/// leaves round it.
pub fn modules(code: &JoinCode) -> Result<Vec<Vec<bool>>, String> {
    let qr = QrCode::new(format!("{code:#}")).map_err(|error| error.to_string())?;
    let colors = qr.to_colors();
    Ok((colors.chunks(qr.width()))
        .map(|row| row.iter().map(|color| *color == Color::Dark).collect())
        .collect())
}

/// `modules` drawn in a terminal, inside the quiet zone: a character is a module wide and two
/// high, in half blocks, dark on light.
pub(super) fn drawn(modules: &[Vec<bool>]) -> String {
    let dark = |x: usize, y: usize| {
        let x = x.checked_sub(QUIET_ZONE)?;
        let y = y.checked_sub(QUIET_ZONE)?;
        modules.get(y)?.get(x).copied()
    };
    let size = modules.len() + 2 * QUIET_ZONE;
    let mut lines = Vec::new();
    for y in (0..size).step_by(2) {
        let mut line = String::from(DARK_ON_LIGHT);
        for x in 0..size {
            let upper = dark(x, y).unwrap_or(false);
            let lower = dark(x, y + 1).unwrap_or(false);
            line.push(match (upper, lower) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        line.push_str(PLAIN);
        lines.push(line);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests;
