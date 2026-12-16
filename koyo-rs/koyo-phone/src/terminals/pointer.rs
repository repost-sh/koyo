//! The phone's pointer over a terminal: the wheel a finger turns, the click a tap makes, and the
//! text selection a long-press and drag make over cells of the grid drawn, which the VT thread
//! handles locally or forwards to a program that tracks the mouse.

use crossbeam_channel::{RecvTimeoutError, bounded};
use koyo_pool_api::DeviceId;
use koyo_term_api::client::REQUEST_TIMEOUT;
use koyo_term_api::{Handle, Size};
use koyo_term_engine::{
    Geometry, GridPoint, Mods, MouseAction, MouseButton, MouseInput,
    SelectUnit as EngineSelectUnit,
};
use koyo_term_session::Command;
use serde::{Deserialize, Serialize};

use super::{Attached, taking};
use crate::error::PhoneError;
use crate::shared::Shared;

/// What a text selection snaps to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectUnit {
    Cell,
    Word,
    Line,
}

impl From<SelectUnit> for EngineSelectUnit {
    fn from(unit: SelectUnit) -> Self {
        match unit {
            SelectUnit::Cell => EngineSelectUnit::Cell,
            SelectUnit::Word => EngineSelectUnit::Word,
            SelectUnit::Line => EngineSelectUnit::Line,
        }
    }
}

/// Turns `terminal`'s wheel `rows` rows over `cell` of the grid drawn: the VT thread turns it
/// as it turns the Mac's.
pub(super) fn wheel(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
    rows: i32,
    cell: GridPoint,
) -> Result<(), PhoneError> {
    let (attached, grid) = taking(shared, host, terminal)?;
    let (at, geometry) = over(&attached, grid, cell);
    attached.vt.send(Command::Wheel { rows, at, geometry });
    Ok(())
}

/// Clicks `cell` of `terminal`'s grid drawn: the VT thread tells a program that tracks the
/// mouse, as it tells it of the Mac's click.
pub(super) fn click(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
    cell: GridPoint,
) -> Result<(), PhoneError> {
    let (attached, grid) = taking(shared, host, terminal)?;
    let (at, geometry) = over(&attached, grid, cell);
    for input in clicks(at) {
        attached.vt.send(Command::Mouse(input, geometry));
    }
    Ok(())
}

/// Selects cells from `anchor` to `head` on `terminal`'s local VT engine, snapped to `unit`.
pub(super) fn select(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
    anchor: GridPoint,
    head: GridPoint,
    unit: SelectUnit,
) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    attached.vt.send(Command::Select {
        anchor,
        head,
        unit: unit.into(),
        rectangle: false,
    });
    Ok(())
}

/// Clears any active text selection on `terminal`'s local VT engine.
pub(super) fn clear_selection(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
) -> Result<(), PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    attached.vt.send(Command::ClearSelection);
    Ok(())
}

/// Copies the active selection's unwrapped text from `terminal`'s local VT engine.
pub(super) fn copy(
    shared: &Shared,
    host: DeviceId,
    terminal: &Handle,
) -> Result<Option<String>, PhoneError> {
    let attached = shared.terminals_open.get(host, terminal)?;
    let (tx, rx) = bounded(1);
    attached.vt.send(Command::Copy(tx));
    match rx.recv_timeout(REQUEST_TIMEOUT) {
        Ok(text) => Ok(text),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => Err(PhoneError::NoAnswer),
    }
}

/// A click where `at` points: the left button pressed, then let go.
pub(super) fn clicks(at: MouseInput) -> [MouseInput; 2] {
    [MouseAction::Press, MouseAction::Release].map(|action| MouseInput {
        action,
        button: Some(MouseButton::Left),
        ..at
    })
}

/// The pointer over `cell` of the grid drawn, its last frame's, or before its first the phone's
/// own, `grid`, and that grid's size, as `pointer` gives them.
fn over(attached: &Attached, grid: Size, cell: GridPoint) -> (MouseInput, Geometry) {
    let drawn = (attached.last.lock().as_ref()).map_or((grid.cols, grid.rows), |frame| {
        (frame.cols, frame.row_count())
    });
    pointer(cell, drawn, grid)
}

/// The pointer over the middle of `cell` of a grid `drawn` columns by rows, each cell as many
/// pixels as one of the phone's `grid`, and that grid's size, as the mouse encoder reads them.
pub(super) fn pointer(cell: GridPoint, drawn: (u16, u16), grid: Size) -> (MouseInput, Geometry) {
    let (width, height) = (grid.cell_width_px, grid.cell_height_px);
    let middle = |index: u16, side: u32| (f32::from(index) + 0.5) * side as f32;
    let at = MouseInput {
        action: MouseAction::Press,
        button: None,
        mods: Mods::empty(),
        x: middle(cell.col, width),
        y: middle(cell.row, height),
        any_button_pressed: false,
    };
    let geometry = Geometry {
        width: u32::from(drawn.0) * width,
        height: u32::from(drawn.1) * height,
        cell_width: width,
        cell_height: height,
    };
    (at, geometry)
}
