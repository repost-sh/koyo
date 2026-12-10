//! Cloud on the host as a client follows it (`docs/cloud.md` 3.1): a Mac never prepared; a Linux
//! host prepared as its service starts and again on **Try Again**, against a stand-in Incus
//! that keeps what it's asked to make, listening where the service is told Incus does.

use koyo_workspace_control::{Cloud, Notice, Readiness};

use crate::{Host, WAIT};

/// Cloud on `host` once no preparation is under way, as a client following it is told.
pub fn settled(host: &Host) -> Cloud {
    let client = host.client();
    let notices = client.subscribe();
    let now = client.follow_cloud().unwrap();
    if !matches!(now.readiness, Readiness::Preparing { .. }) {
        return now;
    }
    loop {
        match notices.recv_timeout(WAIT) {
            Ok(Notice::Cloud(cloud)) if !matches!(cloud.readiness, Readiness::Preparing { .. }) => {
                return cloud;
            }
            Ok(Notice::Cloud(_)) => {}
            other => panic!("the preparation never ended: {other:?}"),
        }
    }
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_mac_is_never_prepared_for_cloud_even_with_incus_listening() {
    use koyo_incus::testing::{Reply, Standin};
    use koyo_workspace_control::Unready;

    let host = Host::new();
    let incus = Standin::at(&host.incus, |_| Reply::Error(500, "not asked".to_owned())).unwrap();
    let mac = Cloud {
        incus: None,
        pool: None,
        readiness: Readiness::NotReady {
            reason: Unready::NotLinux,
            done: Vec::new(),
            failed: None,
        },
    };
    assert_eq!(host.client.follow_cloud().unwrap(), mac);
    host.client.prepare_cloud().unwrap();
    let facts = host.client.facts().unwrap();
    assert_eq!((facts.system.as_str(), facts.cloud), ("macOS", mac));
    assert_eq!(incus.requests().len(), 0);
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI32, Ordering};

    use crossbeam_channel::Receiver;
    use koyo_incus::Resources;
    use koyo_incus::testing::{Model, Program, Standin};
    use koyo_workspace_control::{Check, Cloud, Notice, Pool, Readiness, Step, Unready};

    use super::settled;
    use crate::{Host, WAIT};

    const GB: u64 = 1_000_000_000;
    /// What a container the service starts runs first, as root: it ends once the container is
    /// up, or exits 3 when it got no address.
    const UP: &str = include_str!("../../src/cloud/up.sh");

    /// The readiness `notices` say, once in a row, until a preparation ends.
    fn said(notices: &Receiver<Notice>) -> Vec<Readiness> {
        let mut said: Vec<Readiness> = Vec::new();
        loop {
            match notices.recv_timeout(WAIT) {
                Ok(Notice::Cloud(cloud)) => {
                    let ended = !matches!(cloud.readiness, Readiness::Preparing { .. });
                    if said.last() != Some(&cloud.readiness) {
                        said.push(cloud.readiness);
                    }
                    if ended {
                        return said;
                    }
                }
                other => panic!("the preparation never ended: {other:?}"),
            }
        }
    }

    fn preparing(done: &[Step], step: Option<Step>) -> Readiness {
        Readiness::Preparing {
            done: done.to_vec(),
            step,
        }
    }

    /// Not ready, as `reason` says, after the steps `done`, failed at `failed`.
    fn failed(reason: Unready, done: &[Step], failed: Option<Step>) -> Readiness {
        Readiness::NotReady {
            reason,
            done: done.to_vec(),
            failed,
        }
    }

    #[test]
    fn a_client_follows_the_host_s_preparation_and_tries_again() {
        let host = Host::new();
        let no_incus = failed(Unready::NoIncus, &[], None);
        assert_eq!(settled(&host).readiness, no_incus);
        let facts = host.client.facts().unwrap();
        assert_eq!(facts.system, koyo_gateway_control::System::Linux);

        let (checking, checked) = crossbeam_channel::unbounded();
        let (release, released) = crossbeam_channel::unbounded::<()>();
        let up = Arc::new(AtomicI32::new(3));
        let status = up.clone();
        let model = Model::new("6.0.4", Resources { cores: 8 }, move |_, exec| {
            if exec.instance == "network-check" && exec.argv.last().is_some_and(|run| run == UP) {
                checking.send(()).unwrap();
                released.recv_timeout(WAIT).unwrap();
                return Program::exits(status.load(Ordering::Relaxed));
            }
            Program::exits(0)
        });
        model.add_pool("koyo", "btrfs", 280 * GB, GB);
        let incus = Standin::model_at(&host.incus, &model).unwrap();

        let notices = host.client.subscribe();
        let followed = host.client.follow_cloud().unwrap();
        assert_eq!(followed.readiness, no_incus);
        host.client.prepare_cloud().unwrap();
        checked.recv_timeout(WAIT).unwrap();
        host.client.prepare_cloud().unwrap();
        release.send(()).unwrap();
        let cut_off = Unready::NoNetwork {
            bridge: "koyobr0".to_owned(),
            failed: Check::Address,
        };
        let check = Step::Network;
        let steps = [preparing(&[], None), preparing(&[], Some(check))];
        let ended = failed(cut_off, &[], Some(check));
        assert_eq!(said(&notices), [steps.as_slice(), &[ended]].concat());
        let checks = || {
            let execs = incus.execs().into_iter();
            execs.filter(|exec| exec.instance == "network-check" && exec.argv.last().is_some_and(|run| run == UP)).count()
        };
        assert_eq!(checks(), 1);

        up.store(0, Ordering::Relaxed);
        release.send(()).unwrap();
        host.client.prepare_cloud().unwrap();
        let base = Step::Base;
        let steps = [
            preparing(&[], None),
            preparing(&[], Some(check)),
            preparing(&[check], None),
            preparing(&[check], Some(base)),
            preparing(&[check, base], None),
        ];
        assert_eq!(said(&notices), [steps.as_slice(), &[Readiness::Ready]].concat());
        assert_eq!(checks(), 2);
        let ready = Cloud {
            incus: Some("6.0.4".to_owned()),
            pool: Some(Pool {
                size: 280 * GB,
                free: 279 * GB,
            }),
            readiness: Readiness::Ready,
        };
        assert_eq!(host.client.facts().unwrap().cloud, ready);
        assert_eq!(settled(&host), ready);
    }
}
