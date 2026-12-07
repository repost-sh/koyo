//! `koyo-termd`: the terminal daemon on its own, for tests and the command line. The app
//! runs the same daemon as `koyo termd`. See the library's documentation. It hands itself in as
//! the program that runs a chat's CLI, which it isn't: a chat opened in it starts and fails
//! saying how `koyo-termd` is run.

use std::io::Write as _;
use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::current_exe() {
        Ok(itself) => koyo_termd::main(std::env::args().skip(1), env!("CARGO_PKG_VERSION"), itself),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "koyo-termd: can't find itself: {error}");
            ExitCode::FAILURE
        }
    }
}
