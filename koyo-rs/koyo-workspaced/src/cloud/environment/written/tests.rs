//! What's written, as the panel reads it from what nix's lock, git and Compose say.

use koyo_workspace_control::{ComposeService, Dependency};

use super::{branch, managers, resolved};

/// A flake's lock as `nix flake lock` writes it for `inputs.nixpkgs.url` set to `url`'s
/// `original`.
fn lock(original: &str) -> String {
    format!(
        r#"{{"nodes": {{"nixpkgs": {{"locked": {{"lastModified": 1765000000, "narHash": "sha256-x",
        "owner": "NixOS", "repo": "nixpkgs", "rev": "0d3b", "type": "github"}},
        "original": {original}}}, "root": {{"inputs": {{"nixpkgs": "nixpkgs"}}}}}},
        "root": "root", "version": 7}}"#
    )
}

#[test]
fn the_nixpkgs_branch_is_the_one_the_lock_s_input_follows() {
    let branch_of = r#"{"owner": "NixOS", "ref": "nixos-26.11", "repo": "nixpkgs",
        "type": "github"}"#;
    let pinned = lock(branch_of);
    assert_eq!(branch(pinned.as_bytes()), Ok("nixos-26.11".to_owned()));
    let commit = lock(r#"{"owner": "NixOS", "repo": "nixpkgs", "rev": "0d3b", "type": "github"}"#);
    let no_branch = Err(".koyo/flake.lock pins nixpkgs to no branch".to_owned());
    assert_eq!(branch(commit.as_bytes()), no_branch);
    let none = r#"{"nodes": {"root": {}}, "root": "root", "version": 7}"#;
    assert_eq!(branch(none.as_bytes()), Err(".koyo/flake.lock has no input nixpkgs".to_owned()));
    assert!(branch(b"{").unwrap_err().starts_with(".koyo/flake.lock doesn't read: "));
}

#[test]
fn each_lockfile_is_said_beside_the_package_manager_that_installs_from_it() {
    let found = vec!["api/uv.lock".to_owned(), "pnpm-lock.yaml".to_owned()];
    let dependency = |manager: &str, lockfile: &str| Dependency {
        manager: manager.into(),
        lockfile: lockfile.into(),
    };
    assert_eq!(
        managers(found),
        [dependency("uv", "api/uv.lock"), dependency("pnpm", "pnpm-lock.yaml")]
    );
}

#[test]
fn the_services_are_compose_s_by_name_with_their_image_and_published_ports() {
    let printed = br#"{"name": "monorepo", "services": {
        "redis": {"image": "redis:7", "ports": [{"mode": "ingress", "target": 6379,
            "published": "6379", "protocol": "tcp"}]},
        "db": {"image": "postgres:16", "environment": {"POSTGRES_PASSWORD": "dev"},
            "ports": [{"mode": "ingress", "target": 5432, "published": "5432",
            "protocol": "tcp"}, {"mode": "ingress", "target": 9000}]},
        "dns": {"image": "coredns/coredns:1.11", "ports": [{"mode": "ingress", "target": 53,
            "published": "5353", "protocol": "udp"}]},
        "worker": {"build": {"context": "/var/lib/koyo/work/monorepo/worker"}}},
        "volumes": {"data": {"name": "monorepo_data"}}}"#;
    let service = |name: &str, image: Option<&str>, ports: &[&str]| ComposeService {
        name: name.into(),
        image: image.map(Into::into),
        ports: ports.iter().map(|port| (*port).to_owned()).collect(),
    };
    assert_eq!(
        resolved(printed),
        Ok(vec![
            service("db", Some("postgres:16"), &["5432"]),
            service("dns", Some("coredns/coredns:1.11"), &["5353/udp"]),
            service("redis", Some("redis:7"), &["6379"]),
            service("worker", None, &[]),
        ])
    );
    assert!(resolved(b"no").unwrap_err().starts_with("docker compose config printed no project"));
}
