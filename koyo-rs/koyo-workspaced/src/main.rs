//! `koyo-workspaced`: the workspace service on its own, for tests and the command line, saying
//! this crate's version as its release. See the library's documentation.

use std::process::ExitCode;

fn main() -> ExitCode {
    koyo_workspaced::main(env!("CARGO_PKG_VERSION"), std::env::args().skip(1))
}
