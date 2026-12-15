//! `koyo-gateway`: the gateway on its own, for tests and the command line, saying this crate's
//! version as its release and the commit the checkout is at as its build's. It's no install's, so
//! it doesn't update itself. See the library's documentation.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args = std::env::args().skip(1);
    koyo_gateway::main(env!("CARGO_PKG_VERSION"), env!("KOYO_COMMIT"), None, args).code()
}
