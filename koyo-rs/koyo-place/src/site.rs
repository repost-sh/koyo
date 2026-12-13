//! Where a machine's containers are: the socket of the Incus that runs them, and their
//! [`Layout`]. The terminal daemon, the agent host, `koyo container exec` and `koyo cli-chat run`
//! are told it by [`INCUS`], [`WORK`], [`HOME`] and [`DOORS`], a server's for each one left out, as the
//! workspace service is told `--incus` (`docs/cloud.md` 3.3): so the chain runs against a test's
//! stand-in Incus and folders as it does against a server's, each part telling the next its own
//! ([`Site::words`]).

use std::path::PathBuf;

use koyo_incus::Client;

use crate::{Layout, PROJECT, Places};

/// The word before the socket of the Incus that runs the containers.
pub const INCUS: &str = "--incus";
/// The word before the folder of the containers' worktrees ([`Layout::work`]).
pub const WORK: &str = "--work";
/// The word before `koyo`'s home in each container ([`Layout::home`]).
pub const HOME: &str = "--home";
/// The word before the folder of the containers' doors ([`Layout::doors`]).
pub const DOORS: &str = "--doors";

/// Where a machine's containers are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    /// The socket of the Incus that runs them.
    pub incus: PathBuf,
    pub layout: Layout,
}

impl Site {
    /// A server's: its Incus on [`koyo_incus::SOCKET`], its containers laid out as
    /// [`Layout::server`] says.
    pub fn server() -> Site {
        Site {
            incus: PathBuf::from(koyo_incus::SOCKET),
            layout: Layout::server(),
        }
    }

    /// Takes `word`, and the value after it from `rest`, when `word` is one of the site's:
    /// whether it was; an error when its value is missing.
    pub fn take(
        &mut self,
        word: &str,
        rest: &mut impl Iterator<Item = String>,
    ) -> Result<bool, String> {
        let mut value = || rest.next().ok_or_else(|| format!("{word} needs a value"));
        match word {
            INCUS => self.incus = PathBuf::from(value()?),
            WORK => self.layout.work = value()?,
            HOME => self.layout.home = value()?,
            DOORS => self.layout.doors = Some(value()?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The words that tell a program of Koyo's the site, which it reads back with
    /// [`Site::take`].
    pub fn words(&self) -> Vec<String> {
        let mut words = vec![
            INCUS.to_owned(),
            self.incus.to_string_lossy().into_owned(),
            WORK.to_owned(),
            self.layout.work.clone(),
            HOME.to_owned(),
            self.layout.home.clone(),
        ];
        if let Some(doors) = &self.layout.doors {
            words.extend([DOORS.to_owned(), doors.clone()]);
        }
        words
    }

    /// The places of its machine: its containers, through its Incus, and this machine.
    pub fn places(&self) -> Places {
        Places::new(Client::new(&self.incus, PROJECT), self.layout.clone())
    }
}
