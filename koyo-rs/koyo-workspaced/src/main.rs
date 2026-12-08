//! `koyo-workspaced`: the workspace service on its own, for tests and the command line, saying
//! this crate's version as its release. See the library's documentation.

use std::io::{self, Write as _};
use std::process::ExitCode;

use koyo_workspaced::Own;

fn main() -> ExitCode {
    let program = match std::env::current_exe() {
        Ok(program) => program,
        Err(error) => {
            let _ = writeln!(
                io::stderr(),
                "koyo-workspaced: no program to run again: {error}"
            );
            return ExitCode::FAILURE;
        }
    };
    let own = Own {
        program,
        words: Vec::new(),
    };
    koyo_workspaced::main(env!("CARGO_PKG_VERSION"), own, std::env::args().skip(1))
}
