//! The server's firewall (`docs/cloud.md` 3.1): the script lets Koyo's containers on `koyobr0`
//! reach the server's DHCP and DNS, and nothing else of it, through the firewall the server runs,
//! where it's one the script knows, as root or through `sudo`: firewalld, which gets a zone and a
//! policy of Koyo's, loaded by a reload; ufw, active, which allows those ports in on the bridge
//! and routes it; and the ruleset `nftables.service` loads, which gets a unit of Koyo's own that
//! puts Koyo's two rules first in each input chain that drops, each time the ruleset is loaded. A
//! firewall it doesn't know is left as it is, and one it can't change stops it with its
//! sentence.

use super::host::Host;
use super::stand_ins::{Firewall, Incus, Koyo, State, User};
use super::{SHELLS, join, linux_said};

/// `vmi3823688`'s ruleset (`.artifacts/cloud/m0/F02-image-launch.txt`), with Incus's table and a
/// second of the person's whose input chain drops too, as `nft list chains` lists them.
const DROPS: &str = "table inet host_firewall {\n\
                     \tchain input {\n\
                     \t\ttype filter hook input priority filter; policy drop;\n\
                     \t}\n\
                     \tchain trusted {\n\
                     \t}\n\
                     }\n\
                     table inet incus {\n\
                     \tchain pstrt.incusbr0 {\n\
                     \t\ttype nat hook postrouting priority srcnat; policy accept;\n\
                     \t}\n\
                     \tchain fwd.incusbr0 {\n\
                     \t\ttype filter hook forward priority filter; policy accept;\n\
                     \t}\n\
                     \tchain in.incusbr0 {\n\
                     \t\ttype filter hook input priority filter; policy accept;\n\
                     \t}\n\
                     }\n\
                     table ip6 host_firewall6 {\n\
                     \tchain input {\n\
                     \t\ttype filter hook input priority 0; policy drop;\n\
                     \t}\n\
                     \tchain output {\n\
                     \t\ttype filter hook output priority 0; policy drop;\n\
                     \t}\n\
                     }\n";
/// Debian's own `/etc/nftables.conf`, which accepts everything, as `nft list chains` lists it.
const OPEN: &str = "table inet filter {\n\
                    \tchain input {\n\
                    \t\ttype filter hook input priority filter; policy accept;\n\
                    \t}\n\
                    \tchain forward {\n\
                    \t\ttype filter hook forward priority filter; policy accept;\n\
                    \t}\n\
                    \tchain output {\n\
                    \t\ttype filter hook output priority filter; policy accept;\n\
                    \t}\n\
                    }\n";
/// Koyo's unit for nftables, as the script writes it.
const UNIT: &str = "[Unit]\n\
                    Description=Lets Koyo's containers through nftables\n\
                    After=nftables.service\n\
                    PartOf=nftables.service\n\
                    ReloadPropagatedFrom=nftables.service\n\
                    \n\
                    [Service]\n\
                    Type=oneshot\n\
                    RemainAfterExit=yes\n\
                    ExecStart=/usr/local/lib/koyo/nftables\n\
                    ExecReload=/usr/local/lib/koyo/nftables\n\
                    \n\
                    [Install]\n\
                    WantedBy=nftables.service\n";
/// Koyo's zone for firewalld, as the script writes it.
const ZONE: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
                    <zone target=\"DROP\">\n  \
                    <short>Koyo</short>\n  \
                    <description>Koyo's containers on koyobr0: this server's DHCP and DNS, and \
                    nothing else of it.</description>\n  \
                    <interface name=\"koyobr0\"/>\n  \
                    <service name=\"dhcp\"/>\n  \
                    <service name=\"dhcpv6\"/>\n  \
                    <service name=\"dns\"/>\n  \
                    <icmp-block-inversion/>\n  \
                    <icmp-block name=\"neighbour-advertisement\"/>\n  \
                    <icmp-block name=\"neighbour-solicitation\"/>\n  \
                    <icmp-block name=\"router-solicitation\"/>\n\
                    </zone>\n";
/// Koyo's policy for firewalld, as the script writes it.
const POLICY: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
                      <policy target=\"ACCEPT\">\n  \
                      <short>Koyo out</short>\n  \
                      <description>Koyo's containers on koyobr0 reach anywhere but this \
                      server.</description>\n  \
                      <ingress-zone name=\"koyo\"/>\n  \
                      <egress-zone name=\"ANY\"/>\n\
                      </policy>\n";
/// Koyo's two rules, first in a chain that drops.
const RULES: &str = "\t\tiifname \"koyobr0\" udp dport { 53, 67, 547 } accept comment \"koyo\"\n\
                     \t\tiifname \"koyobr0\" tcp dport 53 accept comment \"koyo\"\n";

/// A server whose user `koyo` and Incus are ready, with `firewall`, the script run as `user`.
fn server(user: User, firewall: Firewall) -> State {
    State {
        incus: Incus::Running,
        user,
        koyo: Koyo::Ready,
        firewall,
        ..State::LINUX
    }
}

/// `calls` as the script makes them as `user`: as they are as root, and otherwise each after
/// `sudo`'s that ran it.
fn as_user(user: User, calls: &[&str]) -> Vec<String> {
    (calls.iter())
        .flat_map(|&call| match user {
            User::Root => vec![call.to_owned()],
            _ => vec![format!("sudo {call}"), call.to_owned()],
        })
        .collect()
}

/// The calls of `nft` that put Koyo's two rules first in the chain `chain`.
fn inserts(chain: &str) -> [String; 2] {
    [
        format!("nft insert rule {chain} iifname \"koyobr0\" tcp dport 53 accept comment \"koyo\""),
        format!(
            "nft insert rule {chain} iifname \"koyobr0\" udp dport {{ 53, 67, 547 }} accept comment \"koyo\""
        ),
    ]
}

/// Runs the script again on `host`, which changes nothing but the switch to `koyo` and Koyo's
/// own steps.
fn rerun_changes_nothing(host: &Host, shell: &str) {
    let again = host.run(&host.facts());
    assert_eq!(
        (again.code, again.err.as_str(), again.out.as_str()),
        (Some(0), "", linux_said("", false).as_str()),
        "{shell}: {again:?}"
    );
    let changes = again.changes();
    assert_eq!(
        changes[1..],
        ["koyo install", "koyo remote on", join().as_str()],
        "{shell}: {changes:?}"
    );
}

#[test]
fn nftables_with_input_chains_that_drop_gets_koyos_unit_which_puts_its_rules_first_at_each_load()
{
    let unit = [
        "install -D -m 755 /dev/stdin /usr/local/lib/koyo/nftables",
        "install -D -m 644 /dev/stdin /etc/systemd/system/koyo-nftables.service",
        "systemctl daemon-reload",
        "systemctl enable --now koyo-nftables.service",
    ];
    let mut inserted: Vec<String> = inserts("inet host_firewall input").into();
    inserted.extend(inserts("ip6 host_firewall6 input"));
    for shell in SHELLS {
        for user in [User::Root, User::Person] {
            let host = Host::new("nftables", shell, server(user, Firewall::Nftables(DROPS)));
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}: {ran:?}"
            );
            assert_eq!(
                ran.out,
                linux_said("Letting Koyo's containers through nftables…\n", true),
                "{shell}"
            );
            let mut made = as_user(user, &unit);
            made.extend(inserted.iter().cloned());
            assert_eq!(
                ran.changes_by(&["install", "systemctl", "nft"]),
                made,
                "{shell}"
            );
            assert_eq!(host.kept("nftables-unit").as_deref(), Some(UNIT), "{shell}");
            for chain in ["inet.host_firewall.input", "ip6.host_firewall6.input"] {
                assert_eq!(
                    host.kept(&format!("nft.{chain}")).as_deref(),
                    Some(RULES),
                    "{shell}: {chain}"
                );
            }
            for chain in ["inet.incus.in.incusbr0", "ip6.host_firewall6.output"] {
                assert_eq!(host.kept(&format!("nft.{chain}")), None, "{shell}: {chain}");
            }

            host.flush_nftables();
            let loaded = host.run_nftables_unit();
            assert_eq!(loaded.code, Some(0), "{shell}: {loaded:?}");
            assert_eq!(loaded.changes(), inserted, "{shell}: back after a restart");
            let reloaded = host.run_nftables_unit();
            assert!(
                reloaded.code == Some(0) && reloaded.changes().is_empty(),
                "{shell}: a reload that keeps them adds none: {reloaded:?}"
            );
            assert_eq!(
                host.kept("nft.inet.host_firewall.input").as_deref(),
                Some(RULES)
            );

            rerun_changes_nothing(&host, shell);
        }
    }
}

#[test]
fn nftables_with_no_chain_that_drops_gets_koyos_unit_and_keeps_its_chains_as_they_are() {
    for shell in SHELLS {
        let host = Host::new(
            "nftables-open",
            shell,
            server(User::Person, Firewall::Nftables(OPEN)),
        );
        let ran = host.run(&host.facts());
        assert_eq!(
            (ran.code, ran.err.as_str()),
            (Some(0), ""),
            "{shell}: {ran:?}"
        );
        assert_eq!(
            ran.out,
            linux_said("Letting Koyo's containers through nftables…\n", true),
            "{shell}"
        );
        assert!(ran.changes_by(&["nft"]).is_empty(), "{shell}: {ran:?}");
        assert!(
            host.kept("koyo-nftables").is_some() && host.kept("nft.inet.filter.input").is_none(),
            "{shell}"
        );
        rerun_changes_nothing(&host, shell);
    }
}

#[test]
fn ufw_active_allows_dhcp_and_dns_in_on_the_bridge_and_routes_it_both_ways() {
    let rules = [
        "ufw allow in on koyobr0 to any port 53,67,547 proto udp",
        "ufw allow in on koyobr0 to any port 53 proto tcp",
        "ufw route allow in on koyobr0",
        "ufw route allow out on koyobr0",
    ];
    for shell in SHELLS {
        for user in [User::Root, User::Person] {
            let host = Host::new("ufw", shell, server(user, Firewall::Ufw { active: true }));
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}: {ran:?}"
            );
            assert_eq!(
                ran.out,
                linux_said("Letting Koyo's containers through ufw…\n", true),
                "{shell}"
            );
            assert_eq!(ran.changes_by(&["ufw"]), as_user(user, &rules), "{shell}");
            assert_eq!(
                host.kept("ufw-rules"),
                Some(rules.map(|rule| format!("{rule}\n")).concat()),
                "{shell}"
            );
            rerun_changes_nothing(&host, shell);
        }
    }
}

#[test]
fn firewalld_running_gets_koyos_zone_and_policy_for_good_and_loads_them() {
    let calls = [
        "install -D -m 644 /dev/stdin /etc/firewalld/zones/koyo.xml",
        "install -D -m 644 /dev/stdin /etc/firewalld/policies/koyo-out.xml",
        "firewall-cmd --reload",
    ];
    for shell in SHELLS {
        for user in [User::Root, User::Person] {
            let host = Host::new("firewalld", shell, server(user, Firewall::Firewalld));
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}: {ran:?}"
            );
            assert_eq!(
                ran.out,
                linux_said("Letting Koyo's containers through firewalld…\n", true),
                "{shell}"
            );
            assert_eq!(
                ran.changes_by(&["install", "firewall-cmd"]),
                as_user(user, &calls),
                "{shell}"
            );
            assert_eq!(host.kept("zone-loaded").as_deref(), Some(ZONE), "{shell}");
            assert_eq!(
                host.kept("policy-loaded").as_deref(),
                Some(POLICY),
                "{shell}"
            );
            rerun_changes_nothing(&host, shell);
        }
    }
}

#[test]
fn a_server_without_a_firewall_the_script_knows_is_left_as_it_is() {
    for shell in SHELLS {
        for firewall in [Firewall::Absent, Firewall::Ufw { active: false }] {
            let host = Host::new("no-firewall", shell, server(User::Person, firewall));
            let ran = host.run(&host.facts());
            assert_eq!(
                (ran.code, ran.err.as_str()),
                (Some(0), ""),
                "{shell}: {ran:?}"
            );
            assert_eq!(ran.out, linux_said("", true), "{shell}");
            assert!(
                ran.changes_by(&["install", "systemctl", "nft", "ufw", "firewall-cmd"])
                    .is_empty(),
                "{shell}: {ran:?}"
            );
        }
    }
}

#[test]
fn a_firewall_the_script_cant_change_stops_it_with_its_sentence_before_fetching_koyo() {
    for shell in SHELLS {
        for (firewall, name) in [
            (Firewall::Nftables(DROPS), "nftables"),
            (Firewall::Firewalld, "firewalld"),
        ] {
            let host = Host::new("firewall-cant", shell, server(User::Unprivileged, firewall));
            let ran = host.run(&host.facts());
            assert_eq!(ran.code, Some(1), "{shell}: {ran:?}");
            assert_eq!(
                ran.err,
                format!("Koyo couldn't let its containers through {name} on buildbox.\n"),
                "{shell}"
            );
            assert_eq!(
                ran.out,
                format!(
                    "Setting up Koyo on buildbox.\nLetting Koyo's containers through {name}…\n"
                ),
                "{shell}"
            );
            assert!(ran.of(&["curl", "koyo"]).is_empty(), "{shell}: {ran:?}");
        }
    }
}
