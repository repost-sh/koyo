use koyo_term_api::Size;
use koyo_term_engine::{Engine, GridPoint, MouseButton, MouseInput};

use super::pointer::{clicks, pointer};

/// A wheel turned and a tap over a cell of a grid another device leads, larger than the phone's,
/// are told at that cell, not at the cell of the phone's grid under the finger.
#[test]
fn a_wheel_or_a_tap_over_a_cell_is_told_at_that_cell_to_a_program_tracking_the_mouse() {
    let phone = Size {
        cols: 40,
        rows: 12,
        cell_width_px: 27,
        cell_height_px: 51,
    };
    let mut engine = Engine::new(koyo_term_engine::Size::cells(80, 24), 1 << 20).unwrap();
    engine.write(b"\x1b[?1000h\x1b[?1006h");
    let (at, geometry) = pointer(GridPoint { col: 63, row: 20 }, (80, 24), phone);
    let turned = MouseInput {
        button: Some(MouseButton::WheelUp),
        ..at
    };
    assert_eq!(
        engine.encode_mouse(&turned, geometry).unwrap(),
        b"\x1b[<64;64;21M",
        "a grid another device leads, larger than the phone's, isn't told at the cell drawn"
    );
    let [press, release] = clicks(at);
    assert_eq!(
        (
            engine.encode_mouse(&press, geometry).unwrap(),
            engine.encode_mouse(&release, geometry).unwrap()
        ),
        (b"\x1b[<0;64;21M".to_vec(), b"\x1b[<0;64;21m".to_vec()),
        "a tap isn't a click of the left button at the cell drawn"
    );
}
