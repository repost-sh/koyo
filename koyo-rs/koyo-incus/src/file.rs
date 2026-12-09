//! Files in an instance, written, read and deleted through Incus as its root, so the server
//! never reaches into a container's disk itself (`docs/cloud.md` C8).

use std::io::Read;

use crate::http::Body;
use crate::{Client, IncusError};

/// What a pushed file holds.
pub enum Contents<'a> {
    Bytes(&'a [u8]),
    /// Read to its end, and sent as it is read.
    Reader(&'a mut dyn Read),
}

/// Where a pushed file goes, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Push<'a> {
    /// Its absolute path in the instance.
    pub path: &'a str,
    /// Its owner and mode in the instance, set when the push makes the file: Incus's REST API
    /// leaves an existing file's own.
    pub uid: u32,
    pub gid: u32,
    /// Its permissions: `0o600`.
    pub mode: u32,
    /// Whether the folders its path names that are missing are made first, owned by `uid` and
    /// `gid`, mode 0755, as `incus file push --create-dirs` makes them (F15).
    pub create_dirs: bool,
}

/// A folder to make in an instance, and whose it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Folder<'a> {
    /// Its absolute path in the instance, in a folder that is there.
    pub path: &'a str,
    /// Its owner and mode in the instance, set when it's made: Incus leaves a folder that's
    /// there as it is.
    pub uid: u32,
    pub gid: u32,
    pub mode: u32,
}

impl Client {
    /// Makes the folder `folder.path` in the instance `instance`, unless it's there.
    pub fn make_folder(&self, instance: &str, folder: &Folder<'_>) -> Result<(), IncusError> {
        let what = format!("make the folder {} in instance {instance}", folder.path);
        let headers = vec![
            ("X-Incus-uid", folder.uid.to_string()),
            ("X-Incus-gid", folder.gid.to_string()),
            ("X-Incus-mode", format!("{:04o}", folder.mode)),
            ("X-Incus-type", "directory".to_owned()),
        ];
        let target = self.files(instance, folder.path);
        self.change(&what, "POST", &target, headers, Body::Empty)
    }

    /// Writes `contents` to `push.path` in the instance `instance`, replacing what it held.
    pub fn push_file(
        &self,
        instance: &str,
        push: &Push<'_>,
        contents: Contents<'_>,
    ) -> Result<(), IncusError> {
        let what = format!("push {} to instance {instance}", push.path);
        if push.create_dirs {
            for folder in folders(push.path) {
                let headers = vec![
                    ("X-Incus-uid", push.uid.to_string()),
                    ("X-Incus-gid", push.gid.to_string()),
                    ("X-Incus-type", "directory".to_owned()),
                ];
                let target = self.files(instance, folder);
                self.change(&what, "POST", &target, headers, Body::Empty)?;
            }
        }
        let headers = vec![
            ("X-Incus-uid", push.uid.to_string()),
            ("X-Incus-gid", push.gid.to_string()),
            ("X-Incus-mode", format!("{:04o}", push.mode)),
            ("X-Incus-type", "file".to_owned()),
            ("X-Incus-write", "overwrite".to_owned()),
        ];
        let body = match contents {
            Contents::Bytes(bytes) => Body::Bytes(bytes),
            Contents::Reader(reader) => Body::Stream(reader),
        };
        let target = self.files(instance, push.path);
        self.change(&what, "POST", &target, headers, body)
    }

    /// What the file `path` in the instance `instance` holds.
    pub fn pull_file(&self, instance: &str, path: &str) -> Result<Vec<u8>, IncusError> {
        let what = format!("pull {path} from instance {instance}");
        let response = self.fetch(&what, &self.files(instance, path))?;
        match response.header("X-Incus-type") {
            Some("file") => Ok(response.body),
            kind => Err(IncusError::answer(
                &what,
                format!("a {}, not a file", kind.unwrap_or("path of no type")),
            )),
        }
    }

    /// Deletes the file, or the empty folder, `path` in the instance `instance`.
    pub fn delete_file(&self, instance: &str, path: &str) -> Result<(), IncusError> {
        let what = format!("delete {path} from instance {instance}");
        let target = self.files(instance, path);
        self.change(&what, "DELETE", &target, Vec::new(), Body::Empty)
    }

    fn files(&self, instance: &str, path: &str) -> crate::rest::Target {
        self.scoped(&["instances", instance, "files"]).query("path", path)
    }
}

/// The folders `path` is in, outermost first, the root apart.
fn folders(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .filter(|(at, _)| *at > 0)
        .map(|(at, _)| &path[..at])
}
