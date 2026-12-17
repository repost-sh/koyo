//! Where a checkout's `HEAD` is, to tell whether it moved.

use crate::Checkout;
use crate::changes::failed;
use crate::command::Result;

/// Where a checkout's `HEAD` is: the branch it's on, none when it's detached, and the commit it's
/// at, none on a branch with no commits yet. Two are equal when `HEAD` hasn't moved between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadAt {
    branch: Option<String>,
    commit: Option<gix::ObjectId>,
}

impl HeadAt {
    /// The branch it's on; none when it's detached.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }
}

impl Checkout {
    /// Where `HEAD` is now.
    pub fn head(&self) -> Result<HeadAt> {
        let repo = self.repo.to_thread_local();
        let head = repo.head().map_err(failed)?;
        Ok(HeadAt {
            branch: head.referent_name().map(|name| name.shorten().to_string()),
            commit: head.id().map(gix::Id::detach),
        })
    }
}
