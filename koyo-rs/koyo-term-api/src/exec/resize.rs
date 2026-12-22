//! Sizing a terminal for every viewer: `terminal_resize` pins
//! its cells or unpins it, then waits for the program to redraw and reads the screen; and the size `terminal_open` was given, pinned for the agent
//! that asked for it.

use serde_json::{Value, json};

use super::{Done, Executor, invalid, shape};
use crate::catalog::args::{CellsArg, ReadSpec, ResizeArgs, WaitFor, WaitSpec};
use crate::{
    Handle, Pinned, ProtocolError, Size, TerminalRecord, pin_cells_error,
};

/// How long the screen holds still before a resize's answer reads it, and the most it waits:
/// a program redraws after `SIGWINCH`, so the screen right after the resize is the old one.
const SETTLE_MS: u64 = 300;
const SETTLE_TIMEOUT_MS: u64 = 25_000;

impl Executor {
    pub(super) fn resize(&self, args: &ResizeArgs) -> Result<Done, ProtocolError> {
        let cells = cells(args)?;
        let handle = &args.terminal;
        let (size, pinned) = self.pin(handle, cells)?;
        let waited = self.wait_for(handle, &settle(), None)?;
        let (read, _) = self.read_spec(handle, ReadSpec::default())?;
        let title = waited.title();
        let sized = match &pinned {
            Some(pinned) => format!("pinned {title} at {}x{}", pinned.cols, pinned.rows),
            None => format!("{title} fills its views again, {}x{}", size.cols, size.rows),
        };
        Ok(Done {
            summary: format!("{sized}; {}", waited.words()),
            structured: json!({
                "size": { "cols": size.cols, "rows": size.rows },
                "pinned": pinned.as_ref().map(shape::pinned),
                "wait": waited.json(),
                "read": read,
            }),
        })
    }

    /// Pins `handle` at `cells`, or unpins it with `None`.
    fn pin(
        &self,
        handle: &Handle,
        cells: Option<(u16, u16)>,
    ) -> Result<(Size, Option<Pinned>), ProtocolError> {
        self.claiming(handle, || self.connection.pin(handle, cells))
    }

    /// Pins the size `terminal_open` was given, so the first view attaching doesn't size it
    /// away. What refused it doesn't undo the open, which stands: the answer says it.
    pub(super) fn pin_opened(
        &self,
        record: &mut TerminalRecord,
        size: CellsArg,
    ) -> Result<(), ProtocolError> {
        within(size.cols, size.rows)?;
        let (now, pinned) = self.pin(&record.handle, Some((size.cols, size.rows)))?;
        record.size = now;
        record.pinned = pinned;
        Ok(())
    }
}

/// What `terminal_open`'s answer says of the size it pinned, after its summary: `pinned` with
/// the pin, or `pinned: null` and `pinRefused` with what refused it.
pub(super) fn opened(
    structured: &mut Value,
    record: &TerminalRecord,
    pinned: Result<(), ProtocolError>,
) -> String {
    let size = record.size;
    match pinned {
        Ok(()) => {
            structured["pinned"] = record.pinned.as_ref().map_or(Value::Null, shape::pinned);
            format!("; pinned at {}x{}", size.cols, size.rows)
        }
        Err(error) => {
            structured["pinned"] = Value::Null;
            structured["pinRefused"] =
                json!({ "code": error.code.word(), "message": error.message });
            format!("; not pinned: {}", error.message)
        }
    }
}

/// The cells `args` ask for, `None` to unpin.
fn cells(args: &ResizeArgs) -> Result<Option<(u16, u16)>, ProtocolError> {
    match (args.cols, args.rows, args.fill) {
        (None, None, Some(true)) => Ok(None),
        (_, _, Some(true)) => Err(invalid("fill: true takes no cols or rows")),
        (Some(cols), Some(rows), _) => within(cols, rows).map(|()| Some((cols, rows))),
        _ => Err(invalid("give cols and rows, or fill: true")),
    }
}

fn within(cols: u16, rows: u16) -> Result<(), ProtocolError> {
    pin_cells_error(cols, rows).map_or(Ok(()), |message| Err(invalid(message)))
}

/// What a resize waits for before it reads the screen: that it holds still.
fn settle() -> WaitSpec {
    WaitSpec {
        until: WaitFor::Stable,
        pattern: None,
        stable_ms: Some(SETTLE_MS),
        timeout_ms: Some(SETTLE_TIMEOUT_MS),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn args(mut value: Value) -> ResizeArgs {
        value["terminal"] = json!("term_x");
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_resize_asks_for_cells_within_the_limits_or_for_fill() {
        let ask = |value| cells(&args(value)).map_err(|error| error.code);
        assert_eq!(ask(json!({ "cols": 120, "rows": 40 })), Ok(Some((120, 40))));
        assert_eq!(ask(json!({ "cols": 2, "rows": 1000 })), Ok(Some((2, 1000))));
        assert_eq!(ask(json!({ "fill": true })), Ok(None));
        let refused = Err(ErrorCode::InvalidArgument);
        assert_eq!(ask(json!({ "cols": 1, "rows": 24 })), refused);
        assert_eq!(ask(json!({ "cols": 80, "rows": 1001 })), refused);
        assert_eq!(ask(json!({ "cols": 80 })), refused);
        assert_eq!(ask(json!({})), refused);
        assert_eq!(ask(json!({ "fill": false })), refused);
        assert_eq!(
            ask(json!({ "fill": true, "cols": 80, "rows": 24 })),
            refused
        );
    }
}
