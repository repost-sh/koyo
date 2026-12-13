//! A folder is the container named by its first folder in the work folder, and this machine's
//! otherwise (C11).

use std::path::Path;

use koyo_incus::Client;
use koyo_place::{Layout, Place, Places, Site};

fn place(folder: &str) -> Option<String> {
    let places = Places::new(Client::new("/nowhere/incus.sock", "koyo"), Layout::server());
    match places.of(Path::new(folder)) {
        Place::Container(container) => Some(container.name().to_owned()),
        Place::Here => None,
    }
}

#[test]
fn a_folder_in_a_servers_work_folder_is_its_containers_and_any_other_is_here() {
    assert_eq!(place("/var/lib/koyo/work/web").as_deref(), Some("web"));
    assert_eq!(place("/var/lib/koyo/work/web/").as_deref(), Some("web"));
    assert_eq!(place("/var/lib/koyo/work/web/src/lib").as_deref(), Some("web"));
    assert_eq!(place("/var/lib/koyo/work/api-2").as_deref(), Some("api-2"));
    assert_eq!(place("/var/lib/koyo/work"), None);
    assert_eq!(place("/var/lib/koyo/workshop/web"), None);
    assert_eq!(place("/var/lib/koyo/repository.git"), None);
    assert_eq!(place("/Users/me/code/web"), None);
    assert_eq!(place("var/lib/koyo/work/web"), None);
}

#[test]
fn the_work_folder_is_the_layouts() {
    let incus = Client::new("/nowhere/incus.sock", "koyo");
    let layout = Layout {
        work: "/srv/work".to_owned(),
        ..Layout::server()
    };
    let places = Places::new(incus, layout);
    assert!(matches!(places.of(Path::new("/srv/work/web")), Place::Container(_)));
    assert!(matches!(places.of(Path::new("/var/lib/koyo/work/web")), Place::Here));
    let worktree = match places.of(Path::new("/srv/work/web/src/lib")) {
        Place::Container(container) => Some(container.worktree()),
        Place::Here => None,
    };
    assert_eq!(worktree.as_deref(), Some(Path::new("/srv/work/web")));
}

#[test]
fn the_container_s_repository_is_beside_its_work_folder() {
    assert_eq!(Layout::server().repository(), "/var/lib/koyo/repository.git");
    let layout = Layout {
        work: "/srv/scratch/layout/work".to_owned(),
        ..Layout::server()
    };
    assert_eq!(layout.repository(), "/srv/scratch/layout/repository.git");
}

/// The words a program of Koyo's is told where the containers are by: each it isn't told is a
/// server's, and the places they make are of the Incus and folders they name.
#[test]
fn the_containers_are_where_the_words_say_and_a_servers_where_they_say_nothing() {
    let read = |words: &[&str]| -> Result<(Site, Vec<String>), String> {
        let mut site = Site::server();
        let mut words = words.iter().map(|word| (*word).to_owned());
        let mut others = Vec::new();
        while let Some(word) = words.next() {
            if !site.take(&word, &mut words)? {
                others.push(word);
            }
        }
        Ok((site, others))
    };
    assert_eq!(read(&["--foreground"]), Ok((Site::server(), vec!["--foreground".to_owned()])));
    let said = ["--work", "/srv/work", "--dir", "--incus", "/srv/incus.sock", "--doors", "/srv/doors"];
    let (site, others) = read(&said).unwrap();
    assert_eq!(others, ["--dir"]);
    let expected = Site {
        incus: "/srv/incus.sock".into(),
        layout: Layout {
            work: "/srv/work".to_owned(),
            doors: Some("/srv/doors".to_owned()),
            ..Layout::server()
        },
    };
    assert!(!Site::server().words().contains(&"--doors".to_owned()), "a server's doors go unsaid");
    let data = Path::new("/srv/data");
    assert_eq!(site.layout.door("web", data), Path::new("/srv/doors/web.sock"));
    assert_eq!(Layout::server().door("web", data), Path::new("/srv/data/agents/host.sock"));
    assert_eq!(site, expected);
    assert!(read(&["--home"]).is_err());

    let words: Vec<String> = site.words();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    assert_eq!(read(&words).unwrap().0, site);
    let places = site.places();
    assert_eq!(places.site(), site);
    assert!(matches!(places.of(Path::new("/srv/work/web")), Place::Container(_)));
    assert!(matches!(places.of(Path::new("/var/lib/koyo/work/web")), Place::Here));
}
