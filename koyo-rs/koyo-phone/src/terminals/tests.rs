use koyo_term_engine::{Engine, MouseButton};

use super::*;

#[test]
fn a_wheel_over_a_cell_is_told_at_that_cell_to_a_program_tracking_the_mouse() {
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
}
