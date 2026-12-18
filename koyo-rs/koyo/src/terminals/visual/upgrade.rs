//! A daemon of another build under the app: a stand-in on the daemon's socket that welcomes a
//! session as another build's daemon and stops when told to. The person's shell comes back as a
//! tab that says so; the notice's button has the app stop the stand-in, and the shell runs again
//! on this build's daemon.

use koyo_term::TerminalView;
use koyo_term_control::Status;

use super::older::Older;
use super::{control, stop_daemon, terminal, wait_until};
use crate::shell::Shared;
use crate::visual::{Drawn, Result};

pub(super) fn other_build(drawn: &mut Drawn, said: &mut Vec<String>) -> Result<()> {
    let shell = drawn.shell.clone();
    let closed = terminal(drawn)?.downgrade();
    (drawn.cx).update(|cx| {
        shell.update(cx, |shell, cx| {
            let by = shell.win;
            (shell.shared).update(cx, |shared, cx| shared.let_go_of_shown_terminal(by, cx));
        });
    });
    wait_until(drawn, "the tab to close", |drawn| {
        Ok(terminal(drawn).is_err())
    })?;
    wait_until(drawn, "its view to go", |_| Ok(closed.upgrade().is_none()))?;
    let own = drawn
        .cx
        .update(|cx| shell.read(cx).shared.read(cx).own_terminals(cx));
    let dir = own
        .ok_or("the app has no terminal client")?
        .daemon()
        .dir()
        .clone();
    let lock = std::fs::File::create(dir.start_lock()).map_err(|error| error.to_string())?;
    lock.lock().map_err(|error| error.to_string())?;
    stop_daemon(&dir)?;
    wait_until(drawn, "the daemon to stop", |_| Ok(!dir.socket().exists()))?;
    let older = Older::start(&dir)?;
    drop(lock);

    (drawn.cx).update(|cx| {
        shell.update(cx, |shell, cx| {
            shell.shared.update(cx, Shared::restore_terminals_again);
        });
    });
    wait_until(
        drawn,
        "a tab saying the terminals are another build's",
        |drawn| {
            Ok(
                terminal(drawn)
                    .is_ok_and(|view| drawn.cx.read(|cx| view.read(cx).is_other_build())),
            )
        },
    )?;
    said.push(format!("{}", drawn.save("other-build.png")?.display()));

    let view = terminal(drawn)?;
    (drawn.cx).update(|cx| view.update(cx, TerminalView::replace_daemon));
    drop(view);
    wait_until(drawn, "the other build's daemon to stop", |_| {
        Ok(older.stopped())
    })?;
    control::holds(
        drawn,
        "the shell back on this build's daemon, at its prompt",
        |state| state.status == Status::Idle && state.reason == "prompt",
    )?;
    said.push(format!("{}", drawn.save("replaced.png")?.display()));
    said.push(
        "a daemon of another build was replaced from the tab's notice, and the shell came back"
            .into(),
    );
    Ok(())
}

