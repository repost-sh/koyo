//! A folder is the container named by its first folder in the work folder, and this machine's
//! otherwise (C11).

use std::path::Path;

use koyo_incus::Client;
use koyo_place::{Layout, Place, Places};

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
}
