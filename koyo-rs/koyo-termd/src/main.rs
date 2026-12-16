//! `koyo-termd`: the terminal daemon on its own, for tests and the command line. The app
//! runs the same daemon as `koyo termd`. See the library's documentation. It hands itself in as
//! the program that runs a chat's CLI, which it isn't: a chat opened in it starts and fails
//! saying how `koyo-termd` is run.

use std::io::Write as _;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().map(String::as_str) == Some(koyo_termd::holder::WORD) {
        return koyo_termd::holder::main(args.skip(1));
    }
    match std::env::current_exe() {
        Ok(itself) => koyo_termd::main(args, env!("CARGO_PKG_VERSION"), itself),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "koyo-termd: can't find itself: {error}");
            ExitCode::FAILURE
        }
    }
}
