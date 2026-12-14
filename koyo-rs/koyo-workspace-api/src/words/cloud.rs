//! A host's readiness for Cloud, in the sentences of Add Server's sheet (`docs/cloud.md` 6.6),
//! each with the host's name: that it's being prepared and each step of it, as a checklist says
//! them beside a spinner or a check, with no "…"; that it's ready; or why it isn't; why it isn't,
//! short, as New Worktree says it of a server (6.2); and, for containers a firewall cuts off, the
//! two nftables rules that let them through.

use crate::cloud::{Check, Readiness, Step, Unready};

/// A gigabyte, as disks are counted: the storage Koyo makes and leaves is said in them.
const GB: u64 = 1_000_000_000;
/// A gibibyte, as memory is counted.
const GIB: u64 = 1 << 30;

impl Readiness {
    /// What the sheet says of the host `server`: "buildbox is ready for Cloud.", "Preparing
    /// buildbox for Cloud", or why it isn't ready.
    pub fn sentence(&self, server: &str) -> String {
        match self {
            Readiness::Ready => format!("{server} is ready for Cloud."),
            Readiness::Preparing { .. } => Readiness::preparation(server),
            Readiness::NotReady { reason, .. } => reason.sentence(server),
        }
    }

    /// The preparation of the host `server`, as the sheet's checklist says it over its steps,
    /// under way or failed: "Preparing buildbox for Cloud".
    pub fn preparation(server: &str) -> String {
        format!("Preparing {server} for Cloud")
    }
}

impl Step {
    /// The step, as the sheet says it under "Preparing buildbox for Cloud".
    pub fn sentence(&self) -> String {
        match self {
            Step::Storage { size, left } => format!(
                "Making storage: {} GB, leaving {} GB to the system",
                size / GB,
                left / GB
            ),
            Step::Network => "Checking that containers get a network".to_owned(),
            Step::Base => "Building the base image".to_owned(),
        }
    }
}

impl Unready {
    /// Why the host `server` isn't ready for Cloud.
    pub fn sentence(&self, server: &str) -> String {
        match self {
            Unready::NotLinux => format!("{server} is a Mac. Koyo's cloud runs on Linux servers."),
            Unready::NoIncus => format!(
                "Incus doesn't answer on {server}. Run Add Server over SSH again to set it up."
            ),
            Unready::NotAllowed => format!(
                "Koyo's user on {server} may not use Incus: it isn't in the group incus-admin."
            ),
            Unready::NoSpace { free, keeps } => format!(
                "{server} has {} GB free, and Koyo leaves {} GB to the system: none is left for \
                 its containers.",
                free / GB,
                keeps / GB
            ),
            Unready::NoMemory { total, keeps } => format!(
                "{server} has {} GiB of memory, and Koyo leaves {} GiB to the system: none is \
                 left for its containers.",
                total / GIB,
                keeps / GIB
            ),
            Unready::NoNetwork {
                bridge,
                failed: Check::Address | Check::Name,
            } => format!(
                "Koyo's containers on {server} get no network: something drops their requests to \
                 {server} on {bridge}, as a firewall does. Let them through, then choose Try Again."
            ),
            Unready::NoNetwork {
                failed: Check::Https,
                ..
            } => format!(
                "Koyo's containers on {server} can't connect out over HTTPS: something drops \
                 their connections, as a firewall does. Let them through, then choose Try Again."
            ),
            Unready::Failed { detail } => format!("Couldn't prepare {server} for Cloud: {detail}"),
        }
    }

    /// Why the host isn't ready for Cloud, short, as New Worktree says it after "Not ready for
    /// Cloud: " beside a server (`docs/cloud.md` 6.2): "its containers get no network."
    pub fn why(&self) -> String {
        match self {
            Unready::NotLinux => "it's a Mac.".to_owned(),
            Unready::NoIncus => {
                "Incus doesn't answer there. Run Add Server over SSH again to set it up.".to_owned()
            }
            Unready::NotAllowed => "Koyo's user isn't in incus-admin.".to_owned(),
            Unready::NoSpace { .. } => "no disk is left for its containers.".to_owned(),
            Unready::NoMemory { .. } => "no memory is left for its containers.".to_owned(),
            Unready::NoNetwork {
                failed: Check::Address | Check::Name,
                ..
            } => "its containers get no network.".to_owned(),
            Unready::NoNetwork {
                failed: Check::Https,
                ..
            } => "its containers can't connect out over HTTPS.".to_owned(),
            Unready::Failed { detail } => detail.clone(),
        }
    }

    /// The two rules that let containers reach the host's DHCP and DNS on Koyo's bridge, for
    /// the input chain of a host's nftables: for containers that get no address or resolve no
    /// name, which a firewall's drop of their requests to the host causes (F02).
    pub fn nftables(&self) -> Option<[String; 2]> {
        match self {
            Unready::NoNetwork {
                bridge,
                failed: Check::Address | Check::Name,
            } => Some([
                format!("iifname \"{bridge}\" udp dport {{ 53, 67, 547 }} accept"),
                format!("iifname \"{bridge}\" tcp dport 53 accept"),
            ]),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preparation_reads_as_add_server_s_sheet_says() {
        let preparing = Readiness::Preparing {
            done: Vec::new(),
            step: None,
        };
        assert_eq!(preparing.sentence("buildbox"), "Preparing buildbox for Cloud");
        let storage = Step::Storage {
            size: 260_400_000_000,
            left: 20 * GB,
        };
        assert_eq!(
            storage.sentence(),
            "Making storage: 260 GB, leaving 20 GB to the system"
        );
        assert_eq!(
            Step::Network.sentence(),
            "Checking that containers get a network"
        );
        assert_eq!(Step::Base.sentence(), "Building the base image");
        assert_eq!(
            Readiness::Ready.sentence("buildbox"),
            "buildbox is ready for Cloud."
        );
    }

    #[test]
    fn containers_without_a_network_read_with_the_rules_that_let_them_through() {
        let cut_off = Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Name,
        };
        assert_eq!(
            Readiness::NotReady {
                reason: cut_off.clone(),
                done: vec![Step::Storage {
                    size: 260 * GB,
                    left: 20 * GB,
                }],
                failed: Some(Step::Network),
            }
            .sentence("buildbox"),
            "Koyo's containers on buildbox get no network: something drops their requests to \
             buildbox on koyobr0, as a firewall does. Let them through, then choose Try Again."
        );
        assert_eq!(
            cut_off.nftables(),
            Some([
                "iifname \"koyobr0\" udp dport { 53, 67, 547 } accept".to_owned(),
                "iifname \"koyobr0\" tcp dport 53 accept".to_owned(),
            ])
        );
        let no_https = Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Https,
        };
        assert_eq!(no_https.nftables(), None);
        assert_eq!(
            Unready::NotLinux.sentence("mini"),
            "mini is a Mac. Koyo's cloud runs on Linux servers."
        );
        assert_eq!(
            Unready::NoIncus.sentence("buildbox"),
            "Incus doesn't answer on buildbox. Run Add Server over SSH again to set it up."
        );
        let small = Unready::NoSpace {
            free: 12_500_000_000,
            keeps: 20 * GB,
        };
        assert_eq!(
            small.sentence("buildbox"),
            "buildbox has 12 GB free, and Koyo leaves 20 GB to the system: none is left for its \
             containers."
        );
    }

    #[test]
    fn each_reason_reads_short_as_new_worktree_says_it_of_a_server() {
        let network = |failed| Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed,
        };
        let failed = Unready::Failed {
            detail: "Incus said the pool exists.".to_owned(),
        };
        let reasons = [
            (Unready::NotLinux, "it's a Mac."),
            (
                Unready::NoIncus,
                "Incus doesn't answer there. Run Add Server over SSH again to set it up.",
            ),
            (Unready::NotAllowed, "Koyo's user isn't in incus-admin."),
            (
                Unready::NoSpace {
                    free: 12_500_000_000,
                    keeps: 20 * GB,
                },
                "no disk is left for its containers.",
            ),
            (
                Unready::NoMemory {
                    total: 2 * GIB,
                    keeps: 3 * GIB,
                },
                "no memory is left for its containers.",
            ),
            (network(Check::Address), "its containers get no network."),
            (network(Check::Name), "its containers get no network."),
            (network(Check::Https), "its containers can't connect out over HTTPS."),
            (failed, "Incus said the pool exists."),
        ];
        for (reason, why) in reasons {
            assert_eq!(reason.why(), why, "{reason:?}");
        }
    }
}
