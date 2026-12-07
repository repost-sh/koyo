use koyo_term_engine::{Engine, Size};

use super::*;

fn engine(cols: u16, rows: u16) -> Engine {
    let size = Size {
        cols,
        rows,
        cell_width_px: 8,
        cell_height_px: 16,
    };
    Engine::new(size, 1 << 20).unwrap()
}

fn host() -> DeviceId {
    DeviceId::from_bytes([7; 32])
}

fn terminal() -> Handle {
    Handle("term_01".to_owned())
}

/// What each cell of `frame` shows, as the reader rebuilds it from its runs: per row, per
/// column, the text, whether it starts a wide character, its colors and attributes.
type Shown = Vec<Vec<(String, bool, Option<[u8; 3]>, Option<[u8; 3]>, u16)>>;

fn shown_by_engine(frame: &Frame) -> Shown {
    (frame.rows.iter())
        .map(|row| {
            (row.cells.iter())
                .map(|cell| {
                    if is_plain(cell) {
                        return (String::new(), false, None, None, 0);
                    }
                    let attributes = ATTRIBUTES
                        .iter()
                        .filter(|(attr, _)| cell.attrs.contains(*attr));
                    (
                        cell.grapheme.text().into_owned(),
                        cell.width == Width::Wide,
                        cell.fg.map(<[u8; 3]>::from),
                        cell.bg.map(<[u8; 3]>::from),
                        attributes.fold(0, |all, (_, bit)| all | bit),
                    )
                })
                .collect()
        })
        .collect()
}

fn shown_by_reader(read: &Unpacked) -> Shown {
    (read.lines.iter())
        .map(|row| {
            let mut cells = vec![(String::new(), false, None, None, 0); usize::from(read.cols)];
            for run in &row.runs {
                for (at, cell) in run.cells.iter().enumerate() {
                    cells[usize::from(run.first) + at] = (
                        cell.text.clone(),
                        cell.wide,
                        run.foreground,
                        run.background,
                        run.attributes,
                    );
                }
            }
            cells
        })
        .collect()
}

#[test]
fn a_frame_reads_back_cell_for_cell_with_its_colors_cursor_and_flags() {
    let mut engine = engine(20, 4);
    engine.write(b"\x1b]2;work\x07plain \x1b[1;31mred\x1b[0m \x1b[44mblue\x1b[0m\r\n");
    engine
        .write("wide \u{6f22}\u{5b57} flag \u{1f1ef}\u{1f1f5}\r\n\x1b[4:3mcurly\x1b[0m".as_bytes());
    let frame = engine.frame().unwrap();
    let packed = pack(&host(), &terminal(), &frame, true);
    let read = unpack(&packed).unwrap();

    assert_eq!(&packed[..2], &VERSION.to_le_bytes());
    assert_eq!((read.host, read.terminal.as_str()), (host(), "term_01"));
    assert_eq!((read.cols, read.rows), (20, 4));
    assert_eq!(read.sequence, frame.sequence);
    assert_eq!(read.flags & LEADS_ELSEWHERE, LEADS_ELSEWHERE);
    assert_eq!(read.title, "work");
    assert_eq!(read.foreground, <[u8; 3]>::from(frame.foreground));
    let cursor = frame.cursor.unwrap();
    assert_eq!(
        read.cursor.map(|at| (at.col, at.row)),
        Some((cursor.col, cursor.row))
    );
    assert_eq!(shown_by_reader(&read), shown_by_engine(&frame));
    let curly = &read.lines[2].runs[0];
    assert_eq!(curly.underline, 3);
    assert_eq!(read.text().lines().next(), Some("plain red blue"));
    assert!(
        read.text()
            .contains("wide \u{6f22}\u{5b57} flag \u{1f1ef}\u{1f1f5}")
    );
}

#[test]
fn a_blank_screen_packs_to_its_header_and_empty_rows() {
    let mut engine = engine(80, 24);
    let frame = engine.frame().unwrap();
    let packed = pack(&host(), &terminal(), &frame, false);
    let read = unpack(&packed).unwrap();
    assert!(read.lines.iter().all(|row| row.runs.is_empty()));
    assert_eq!(read.flags & LEADS_ELSEWHERE, 0);
    assert!(
        packed.len() < 200,
        "a blank screen took {} bytes",
        packed.len()
    );
    assert_eq!(read.text(), "\n".repeat(23));
}

#[test]
fn a_frame_of_another_version_or_cut_short_doesnt_read() {
    let mut engine = engine(10, 2);
    engine.write(b"hi");
    let packed = pack(&host(), &terminal(), &engine.frame().unwrap(), false);
    let mut other = packed.clone();
    other[..2].copy_from_slice(&(VERSION + 1).to_le_bytes());
    assert!(unpack(&other).is_err());
    assert!(unpack(&packed[..packed.len() - 1]).is_err());
    let mut longer = packed;
    longer.push(0);
    assert!(unpack(&longer).is_err());
}
