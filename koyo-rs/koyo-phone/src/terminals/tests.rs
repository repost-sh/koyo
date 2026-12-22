use koyo_term_api::Size;
use koyo_term_engine::{Engine, GridPoint, MouseButton, MouseInput};

use super::page::PageGrid;
use super::pointer::{clicks, pointer};

/// While a resize of the phone's is under way, the terminal's screens in the grids it asked for on
/// the way are its own; one in any other grid, or in a grid it has since left, is another device's.
#[test]
fn a_screen_in_a_grid_the_phone_is_leaving_isnt_another_devices() {
    let mut page = PageGrid::new(Some(Size::cells(40, 30)));
    assert!(!page.leads_elsewhere(40, 30));
    page.resize(Size::cells(48, 36));
    page.resize(Size::cells(56, 42));
    assert!(!page.leads_elsewhere(40, 30));
    assert!(!page.leads_elsewhere(48, 36));
    assert!(!page.leads_elsewhere(56, 42));
    assert!(page.leads_elsewhere(40, 30));
    assert!(page.leads_elsewhere(120, 35));
    assert!(PageGrid::default().leads_elsewhere(40, 30), "only watched");
}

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

/// A Mac's terminals are drawn in Koyo's own theme until its look comes, then in its look for the
/// phone's appearance, and a Mac that can't be reached leaves them in the look it last had.
#[test]
fn a_macs_terminals_take_its_look_for_the_phones_appearance() {
    let terminals = super::Terminals::default();
    let host = koyo_pool_api::DeviceId::from_bytes([7; 32]);
    let own = koyo_themes::Theme::default_for(true).colors;
    assert_eq!(terminals.colors(host), own);
    let [dracula, latte] = ["dracula-default", "catppuccin-latte"]
        .map(|id| koyo_themes::Theme::find(id).unwrap().colors);
    let look = koyo_app_api::Look {
        dark: dracula,
        light: latte,
    };
    terminals.take_look(host, Some(look));
    assert_eq!(terminals.colors(host), dracula);
    terminals.take_appearance(false);
    assert_eq!(terminals.colors(host), latte);
    terminals.take_look(host, None);
    assert_eq!(terminals.colors(host), latte);
    let other = koyo_pool_api::DeviceId::from_bytes([8; 32]);
    assert_eq!(terminals.colors(other), koyo_themes::Theme::default_for(false).colors);
}
