//! What a project is known by on every host that holds it (`docs/hosts.md` 3.1), when its
//! repository has a remote: the remote, normalised so each form of one repository's address
//! gives the same key. A project whose repository has none is known by a key its host mints.

use crate::Repo;

/// The key a remote at `url` gives its repository: the host and path the URL names, lower-case,
/// with no user, password or port, and no trailing `/` or `.git`, as `github.com/owner/repo`.
/// None when it names a folder, by its path or by `file://`, or isn't an address git reaches by
/// itself.
pub fn remote_key(url: &str) -> Option<String> {
    let url = url.trim();
    let (authority, path) = match url.split_once("://") {
        Some((scheme, _)) if scheme.eq_ignore_ascii_case("file") => return None,
        Some((_, rest)) => rest.split_once('/')?,
        None => scp_like(url)?,
    };
    let host = host(authority).to_lowercase();
    let path = path.trim_matches('/');
    let path = path
        .strip_suffix(".git")
        .unwrap_or(path)
        .trim_end_matches('/');
    let path = path.to_lowercase();
    (!host.is_empty() && !path.is_empty()).then(|| format!("{host}/{path}"))
}

/// The host and path of git's scp-like form, `[user@]host:path`, the host in brackets when it
/// has colons of its own: a colon before any slash, as git reads it. Git's
/// `<transport>::<address>` names a helper, not a host.
fn scp_like(url: &str) -> Option<(&str, &str)> {
    let bracket = (url.find("@[").map(|at| at + 1)).or_else(|| url.starts_with('[').then_some(0));
    let host_end = match bracket {
        Some(open) => open + url[open..].find(']')?,
        None => 0,
    };
    let colon = host_end + url[host_end..].find(':')?;
    let (authority, path) = (&url[..colon], &url[colon + 1..]);
    let reads = !authority.contains('/') && !path.starts_with(':');
    reads.then_some((authority, path))
}

/// The host an authority names, less its user, password and port.
fn host(authority: &str) -> &str {
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    match host.strip_prefix('[') {
        Some(bracketed) => bracketed
            .split_once(']')
            .map_or(bracketed, |(host, _)| host),
        None => host.split_once(':').map_or(host, |(host, _)| host),
    }
}

impl Repo {
    /// The key its remote (`default_remote`) gives it (`remote_key`); none with no remote, or
    /// one that names a folder.
    pub fn remote_key(&self) -> Option<String> {
        self.remote_url().as_deref().and_then(remote_key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_of_one_repositorys_address_gives_one_key() {
        for url in [
            "git@github.com:Owner/Repo.git",
            "github.com:owner/repo",
            "ssh://git@github.com/owner/repo.git",
            "ssh://git@GitHub.com:22/Owner/Repo",
            "git+ssh://git@github.com/owner/repo.git",
            "git://github.com/owner/repo.git",
            "http://github.com/owner/repo",
            "https://github.com/Owner/Repo.git",
            "https://me:secret@github.com:443/owner/repo.git/",
            "https://github.com/owner/repo/",
            "  https://github.com/owner/repo\n",
        ] {
            assert_eq!(
                remote_key(url).as_deref(),
                Some("github.com/owner/repo"),
                "{url}"
            );
        }
    }

    #[test]
    fn groups_stay_in_the_path() {
        for (url, key) in [
            (
                "ssh://git@gitlab.example.com:2222/team/web/site.git",
                "gitlab.example.com/team/web/site",
            ),
            (
                "git@gitlab.example.com:Team/Web/Site.git",
                "gitlab.example.com/team/web/site",
            ),
            ("ssh://git@[::1]:22/srv/repo.git", "::1/srv/repo"),
            ("git@[::1]:srv/repo.git", "::1/srv/repo"),
        ] {
            assert_eq!(remote_key(url).as_deref(), Some(key), "{url}");
        }
    }

    #[test]
    fn a_folder_or_what_git_doesnt_reach_by_itself_gives_no_key() {
        for url in [
            "/srv/git/project.git",
            "../origin.git",
            "origin.git",
            "./a:b",
            "file:///srv/git/project.git",
            "FILE://localhost/srv/project.git",
            "ext::ssh -p 22 host %S repo",
            "https://github.com",
            "https://github.com/.git",
            "git@github.com:",
            "",
        ] {
            assert_eq!(remote_key(url), None, "{url}");
        }
    }
}
