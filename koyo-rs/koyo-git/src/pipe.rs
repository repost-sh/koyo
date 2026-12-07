//! A move's commits sent from one host's repository to another's over a connection Koyo makes
//! (`docs/hosts.md` H8): the destination fetches from the source, so git's own negotiation finds
//! what the two have in common and only what the destination lacks is sent. The fetch reaches the
//! source through a program that is the connection, by git's `ext::` transport, and the source
//! serves it on the byte stream that program's other end hands it.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::Path;

use crate::Repo;
use crate::command::Result;
use crate::hookless::Hookless;
use crate::snapshot::move_refs;

/// What a fetch asks the source's git to speak: protocol 2, whose ref listing names only the
/// refs asked for.
const PROTOCOL: &str = "version=2";

impl Repo {
    /// Serves a fetch from this repository on a connection: what the fetching side sends is read
    /// from `input` and what git answers is written to `output`, until the fetch is done and
    /// `input` ends. `protocol` is the `GIT_PROTOCOL` the fetching side asked for, which
    /// [`Repo::fetch_move`] hands its pipe.
    pub fn serve_fetch(
        &self,
        protocol: Option<&str>,
        input: impl Read + Send,
        output: impl Write + Send,
    ) -> Result<()> {
        let upload = Hookless::read(&self.path)?.git(&self.path);
        let upload = match protocol {
            Some(protocol) => upload.env("GIT_PROTOCOL", protocol),
            None => upload,
        };
        upload
            .arg("upload-pack")
            .arg(&self.path)
            .serve(input, output)
    }

    /// Fetches the commits of the move `id` into this repository, under the move's refs here,
    /// from a repository that serves the fetch ([`Repo::serve_fetch`]) at the other end of
    /// `pipe`: a program, with its arguments, whose standard input and output are the
    /// connection. It starts with `GIT_PROTOCOL` set to what it is to hand the other end.
    pub fn fetch_move(&self, id: &str, pipe: &Path, args: &[&OsStr]) -> Result<()> {
        let refs = move_refs(id);
        Hookless::read(&self.path)?
            .git(&self.path)
            .env("GIT_PROTOCOL", PROTOCOL)
            .args([
                "-c",
                "protocol.ext.allow=always",
                "fetch",
                "--quiet",
                "--atomic",
            ])
            .args(["--no-tags", "--no-write-fetch-head", "--no-auto-gc"])
            .arg(ext_address(pipe, args))
            .arg(format!("{refs}/*:{refs}/*"))
            .run()
    }
}

/// Git's `ext::` address for the connection `program` makes when run with `args`: each word with
/// its spaces and percent signs escaped, as `git remote-ext` reads them.
fn ext_address(program: &Path, args: &[&OsStr]) -> OsString {
    let mut address = b"ext::".to_vec();
    let words = std::iter::once(program.as_os_str()).chain(args.iter().copied());
    for (n, word) in words.enumerate() {
        if n > 0 {
            address.push(b' ');
        }
        for &byte in word.as_bytes() {
            if matches!(byte, b' ' | b'%') {
                address.push(b'%');
            }
            address.push(byte);
        }
    }
    OsString::from_vec(address)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipes_words_keep_their_spaces_and_percent_signs() {
        let address = ext_address(
            Path::new("/Applications/My Koyo.app/koyo"),
            &[OsStr::new("pipe"), OsStr::new("100%")],
        );
        assert_eq!(address, "ext::/Applications/My% Koyo.app/koyo pipe 100%%");
    }
}
