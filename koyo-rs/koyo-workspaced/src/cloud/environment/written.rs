//! What an agent has written in a checkout's `.koyo/` (`docs/cloud.md` 4.2 step 4), as the
//! Environment panel shows it: the id of its tree as it would be committed, read in the
//! container's repository through an index of Koyo's own (`Repo::environment_written`); its
//! `.koyo/koyo.yml`'s scripts (`yml`); and the names of the packages its flake's dev shell takes,
//! as one `nix eval` of it says them, run plain in the checkout. A file that doesn't read, or a
//! flake nix can't evaluate, says why in place of what it would say.

use std::path::Path;

use koyo_git::Repo;
use koyo_place::{Config, Container, Layout, Place};
use koyo_workspace_control::{KoyoScripts, Read, Written};

use super::yml;
use crate::cloud::exec::plain_given;

/// What `nix eval` prints: the names of the packages the dev shell of the flake it's given in
/// [`FLAKE`] takes, as JSON.
const PACKAGES: &str = "let shell = (builtins.getFlake (builtins.getEnv \"KOYO_FLAKE\"))\
    .devShells.${builtins.currentSystem}.default; in \
    map (package: package.pname or package.name) (shell.nativeBuildInputs ++ shell.buildInputs)";
/// The variable that gives `nix eval` the flake, so its path is never Nix's source.
const FLAKE: &str = "KOYO_FLAKE";

/// What the checkout at `checkout` in `container`, laid out as `layout` says, has written in
/// `.koyo/`: none while it has no `.koyo/koyo.yml`.
pub fn written(
    container: &Container,
    layout: &Layout,
    checkout: &str,
) -> Result<Option<Written>, String> {
    let file = format!("{checkout}/.koyo/koyo.yml");
    let Some(bytes) = container.read(&file).map_err(|error| error.to_string())? else {
        return Ok(None);
    };
    let place = Place::Container(container.clone());
    let repository = Repo::open(&place, Path::new(&layout.repository()))
        .map_err(|error| error.message)?;
    let tree = (repository.environment_written(Path::new(checkout)))
        .map_err(|error| error.message)?;
    Ok(tree.map(|tree| Written {
        tree,
        scripts: match yml::parse(&bytes) {
            Ok(yml) => Read::Read(KoyoScripts {
                install: yml.install,
                start: yml.start,
            }),
            Err(why) => Read::Unread { why },
        },
        packages: packages(container, checkout),
    }))
}

/// The names of the packages the dev shell of the flake in the `.koyo/` of the checkout at
/// `checkout` in `container` takes, as `nix eval` says them; or why it couldn't.
fn packages(container: &Container, checkout: &str) -> Read<Vec<String>> {
    let nix = format!("{}/.nix-profile/bin/nix", container.home());
    let argv = [nix.as_str(), "eval", "--json", "--impure", "--expr", PACKAGES];
    let environment = Config::from([(FLAKE.to_owned(), format!("path:{checkout}/.koyo"))]);
    let evaluated = plain_given(container, &argv, checkout, (&environment, &[])).and_then(|printed| {
        serde_json::from_slice::<Vec<String>>(&printed)
            .map_err(|error| format!("nix eval printed no list of names: {error}"))
    });
    match evaluated {
        Ok(names) => Read::Read(names),
        Err(why) => Read::Unread { why },
    }
}
