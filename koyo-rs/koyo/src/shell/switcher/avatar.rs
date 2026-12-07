//! A project's picture, as the tab switcher's card shows it (`docs/tab-switcher.md`): the avatar
//! its git host shows for it. The project's key, its remote's host and path (`docs/hosts.md`
//! 3.1), says which host and owner; the avatar is fetched once, with the system's `curl` as the
//! search suggestions are, and kept in the app's data folder, where a later launch finds it. With
//! no remote, or nothing to fetch, the project's initials stand in.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use gpui_kit::{App, AppContext as _, Context, Entity, Global};

use crate::blocking::{self, Blocking};
use crate::place::Key;
use crate::settings;

/// How long a kept avatar is shown before it's fetched again, in case it changed.
const FRESH: Duration = Duration::from_hours(7 * 24);
/// How long a host has to answer each request.
const TIMEOUT: &str = "10";

/// The avatars fetched, by project, and the projects whose avatar was asked for, each once. What
/// shows one reads the fetched ones, so one arriving builds again what shows it; noting one
/// asked for writes nothing it reads.
struct Avatars {
    fetched: Entity<HashMap<Key, PathBuf>>,
    asked: RefCell<HashSet<Key>>,
}

impl Global for Avatars {}

/// The picture shown for the project known by `project`: its git host's avatar once it's been
/// fetched, which asking for it the first time starts.
pub fn picture(project: &Key, cx: &mut App) -> Option<PathBuf> {
    if !cx.has_global::<Avatars>() {
        let fetched = cx.new(|_| HashMap::new());
        cx.set_global(Avatars { fetched, asked: RefCell::default() });
    }
    let avatars = cx.global::<Avatars>();
    if let Some(found) = avatars.fetched.read(cx).get(project) {
        return Some(found.clone());
    }
    if !avatars.asked.borrow_mut().insert(project.clone()) || cfg!(test) {
        return None;
    }
    let (fetched, project) = (avatars.fetched.clone(), project.clone());
    let remote = Remote::of(&project)?;
    let folder = settings::data_dir().map(|data| data.join("avatars"));
    let fetching = blocking::spawn(cx.background_executor(), move |may| {
        fetch(&remote, &folder?, may)
    });
    cx.spawn(async move |cx| {
        if let Some(found) = fetching.await {
            fetched.update(cx, |fetched, cx| arrived(fetched, project, found, cx));
        }
    })
    .detach();
    None
}

/// `project`'s avatar is the picture at `found`: what shows it is built again.
fn arrived(
    fetched: &mut HashMap<Key, PathBuf>,
    project: Key,
    found: PathBuf,
    cx: &mut Context<HashMap<Key, PathBuf>>,
) {
    fetched.insert(project, found);
    cx.notify();
}

/// The host and owner a remote's URL names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub host: String,
    /// Everything before the repository's name: a user, an organisation, or GitLab's groups.
    pub owner: String,
    pub repo: String,
}

impl Remote {
    /// The host, owner and repository of the project known by `key`, its remote's host and path;
    /// none for a key its host minted, as its repository has no remote.
    pub fn of(key: &Key) -> Option<Remote> {
        let Key::Remote { remote } = key else {
            return None;
        };
        let (host, path) = remote.split_once('/')?;
        let (owner, repo) = path.rsplit_once('/')?;
        Some(Remote {
            host: host.to_owned(),
            owner: owner.to_owned(),
            repo: repo.to_owned(),
        })
    }

    /// Where the avatar is kept: a file per host and owner, the repository's own on hosts that
    /// give repositories theirs.
    fn kept_at(&self, folder: &Path) -> PathBuf {
        let name = format!("{}__{}", self.owner, self.repo).replace(['/', '\\', ':'], "_");
        folder
            .join(self.host.replace(['/', '\\', ':'], "_"))
            .join(name)
    }

    /// The addresses to try for the picture, in order: an image's, or an API's that names
    /// one in its JSON, with the path to it.
    fn sources(&self) -> Vec<Source> {
        let Remote { host, owner, repo } = self;
        let first = owner.split('/').next().unwrap_or(owner);
        let encoded =
            |text: &str| form_urlencoded::byte_serialize(text.as_bytes()).collect::<String>();
        let project = encoded(&format!("{owner}/{repo}"));
        let gitlab = |host: &str| {
            vec![
                Source::Json(
                    format!("https://{host}/api/v4/projects/{project}"),
                    &["avatar_url"],
                ),
                Source::Json(
                    format!("https://{host}/api/v4/groups/{}", encoded(owner)),
                    &["avatar_url"],
                ),
                Source::Json(
                    format!("https://{host}/api/v4/users?username={}", encoded(first)),
                    &["0", "avatar_url"],
                ),
            ]
        };
        match host.as_str() {
            "github.com" => vec![
                Source::Image(format!(
                    "https://avatars.githubusercontent.com/{first}?size=128"
                )),
                Source::Image(format!("https://github.com/{first}.png?size=128")),
            ],
            "bitbucket.org" => vec![
                Source::Json(
                    format!("https://api.bitbucket.org/2.0/repositories/{first}/{repo}"),
                    &["links", "avatar", "href"],
                ),
                Source::Json(
                    format!("https://api.bitbucket.org/2.0/workspaces/{first}"),
                    &["links", "avatar", "href"],
                ),
            ],
            host if host.contains("gitlab") => gitlab(host),
            host => {
                let mut sources = vec![
                    Source::Json(
                        format!("https://{host}/api/v1/repos/{first}/{repo}"),
                        &["avatar_url"],
                    ),
                    Source::Json(
                        format!("https://{host}/api/v1/repos/{first}/{repo}"),
                        &["owner", "avatar_url"],
                    ),
                ];
                sources.extend(gitlab(host));
                sources
            }
        }
    }
}

/// Where a picture may be found.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Image(String),
    /// An API's address, and the path through its JSON to the picture's.
    Json(String, &'static [&'static str]),
}

/// The avatar `remote` names, kept in `folder`: the kept one while it's fresh, or fetched from
/// its git host.
fn fetch(remote: &Remote, folder: &Path, may: Blocking<'_>) -> Option<PathBuf> {
    let kept = remote.kept_at(folder);
    let fresh = std::fs::metadata(&kept)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age < FRESH);
    if fresh {
        return Some(kept);
    }
    let fetched = remote.sources().into_iter().find_map(|source| {
        let image = match source {
            Source::Image(url) => url,
            Source::Json(url, path) => {
                let body = get(&url, "application/json")?;
                let json: serde_json::Value = serde_json::from_slice(&body).ok()?;
                let found =
                    path.iter()
                        .try_fold(&json, |value, key| match key.parse::<usize>() {
                            Ok(index) => value.get(index),
                            Err(_) => value.get(key),
                        })?;
                found.as_str()?.to_owned()
            }
        };
        get(&image, "image/*").filter(|bytes| is_image(bytes))
    });
    match fetched {
        Some(bytes) => {
            crate::kept_file::write_atomic(&kept, &bytes, may);
            Some(kept)
        }
        None => kept.exists().then_some(kept),
    }
}

/// What `url` answers, following redirects, if it answers well.
fn get(url: &str, accept: &str) -> Option<Vec<u8>> {
    let output = Command::new("curl")
        .arg("--disable")
        .args(["--fail", "--silent", "--location", "--compressed"])
        .args(["--proto", "=https", "--proto-redir", "=https"])
        .args(["--max-time", TIMEOUT, "--max-filesize", "2000000"])
        .args(["--header", &format!("Accept: {accept}")])
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .inspect_err(|error| log::debug!("couldn't fetch {url}: {error}"))
        .ok()?;
    (output.status.success() && !output.stdout.is_empty()).then_some(output.stdout)
}

/// Whether `bytes` read as a picture that can be shown.
fn is_image(bytes: &[u8]) -> bool {
    let svg = bytes.len() < 500_000
        && std::str::from_utf8(&bytes[..bytes.len().min(512)])
            .is_ok_and(|start| start.contains("<svg"));
    image::guess_format(bytes).is_ok() || svg
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::*;
    use crate::test_support::shell_on;

    /// A project's avatar arriving from its git host is the picture it has from then on.
    #[gpui_kit::test]
    fn an_avatar_arriving_is_the_picture_from_then_on(cx: &mut TestAppContext) {
        let (_, _, root) = shell_on("avatar-arrival", cx);
        let found = root.join("avatar.png");
        let key = Key::Remote {
            remote: "github.com/koyo/colosso".into(),
        };
        assert_eq!(cx.update(|cx| picture(&key, cx)), None, "asked for, not here yet");
        let fetched = cx.update(|cx| cx.global::<Avatars>().fetched.clone());
        fetched.update(cx, |fetched, cx| arrived(fetched, key.clone(), found.clone(), cx));
        assert_eq!(cx.update(|cx| picture(&key, cx)), Some(found), "the avatar");
    }

    fn remote(host: &str, owner: &str, repo: &str) -> Remote {
        Remote {
            host: host.into(),
            owner: owner.into(),
            repo: repo.into(),
        }
    }

    fn key(remote: &str) -> Key {
        Key::Remote {
            remote: remote.into(),
        }
    }

    #[test]
    fn a_projects_key_names_its_host_owner_and_repository() {
        assert_eq!(
            Remote::of(&key("github.com/koyo/colosso")),
            Some(remote("github.com", "koyo", "colosso"))
        );
        assert_eq!(
            Remote::of(&key("gitlab.example.com/team/web/site")),
            Some(remote("gitlab.example.com", "team/web", "site"))
        );
        assert_eq!(Remote::of(&key("github.com/lonely")), None);
        assert_eq!(Remote::of(&Key::Minted { id: "k".into() }), None, "no remote");
    }

    #[test]
    fn each_host_is_asked_where_it_keeps_its_avatars() {
        let github = Remote::of(&key("github.com/koyo/colosso")).unwrap();
        assert_eq!(
            github.sources(),
            vec![
                Source::Image("https://avatars.githubusercontent.com/koyo?size=128".into()),
                Source::Image("https://github.com/koyo.png?size=128".into()),
            ]
        );
        let gitlab = Remote::of(&key("gitlab.com/team/web/site")).unwrap();
        let Source::Json(first, _) = &gitlab.sources()[0] else {
            panic!("GitLab is asked through its API");
        };
        assert_eq!(
            first,
            "https://gitlab.com/api/v4/projects/team%2Fweb%2Fsite"
        );
        let bitbucket = Remote::of(&key("bitbucket.org/team/site")).unwrap();
        assert!(matches!(
            &bitbucket.sources()[0],
            Source::Json(url, _) if url == "https://api.bitbucket.org/2.0/repositories/team/site"
        ));
    }

    #[test]
    fn only_pictures_are_kept() {
        assert!(is_image(b"\x89PNG\r\n\x1a\n...."));
        assert!(is_image(b"<?xml version=\"1.0\"?><svg></svg>"));
        assert!(!is_image(b"<html>Not found</html>"));
    }
}
