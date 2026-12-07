//! The Linux artifacts of this release, as its bundle names them (`docs/remote.md` 7.6, 8.3):
//! what a Linux host this Koyo asks to update fetches and checks. `script/bundle` writes them into
//! the bundle's `Info.plist` as `KoyoHostArtifacts`, which the signature seals, so they're this
//! very release's word: the folder they're published in and, for each Linux target, the
//! artifact's SHA-256 and size.
//!
//! ```text
//! KoyoHostArtifacts = {
//!     address = "https://…/v0.2.0";
//!     artifacts = ( { target = "aarch64-unknown-linux-gnu"; sha256 = "…"; bytes = 41234567; … }, … );
//! }
//! ```
//!
//! A bundle made here names none, and asks no Linux host to update, as it doesn't update itself
//! (`docs/updates.md` 2.4).
//!
//! What a host added over SSH is given is this release's too ([`for_hosts`]): its feed and the
//! requirement its own signature designates, which a Mac host fetches Koyo by and holds it to,
//! and these artifacts, which a Linux host fetches. A bundle with no feed, or no signature to
//! read a requirement from, adds no Mac; one with no artifacts adds no Linux host.

use std::path::Path;

use koyo_gateway_control::update::Artifact;
use koyo_host::enrol;
use serde::Deserialize;

use super::installed::{self, Unreleased, bundled, info};
use crate::blocking::Blocking;

/// The key the artifacts are under.
const KEY: &str = "KoyoHostArtifacts";

/// The key as the bundle holds it. Keys it doesn't name, a target's file among them, are left
/// alone.
#[derive(Deserialize)]
struct Sealed {
    address: String,
    artifacts: Vec<SealedArtifact>,
}

#[derive(Deserialize)]
struct SealedArtifact {
    target: String,
    sha256: String,
    bytes: u64,
    /// The oldest glibc its programs run on.
    glibc: String,
}

/// The Linux artifacts of the release this Koyo is, if its bundle names them.
pub fn host_artifacts(may: Blocking<'_>) -> Option<Vec<Artifact>> {
    let (_, bundle) = bundled()?;
    artifacts_of(&bundle, may)
}

/// The Linux artifacts `bundle` names in its `Info.plist`, if it names them in a folder over
/// HTTPS.
fn artifacts_of(bundle: &Path, may: Blocking<'_>) -> Option<Vec<Artifact>> {
    let Sealed { address, artifacts } = sealed_of(bundle, may)?;
    Some(
        (artifacts.into_iter())
            .map(|artifact| Artifact {
                target: artifact.target,
                address: address.clone(),
                sha256: artifact.sha256,
                bytes: artifact.bytes,
            })
            .collect(),
    )
}

/// What `bundle`'s `Info.plist` holds under [`KEY`], its address over HTTPS with no `/` after
/// it, if it holds that. A value that isn't one is logged: the bundle was made wrongly.
fn sealed_of(bundle: &Path, may: Blocking<'_>) -> Option<Sealed> {
    let info = info(bundle, may)
        .inspect_err(|error| log::warn!("updates: {error}"))
        .ok()?;
    let value = info.get(KEY)?;
    let mut sealed: Sealed = plist::from_value(value)
        .inspect_err(|error| log::warn!("updates: the bundle's {KEY} doesn't read: {error}"))
        .ok()?;
    if !sealed.address.starts_with("https://") {
        log::warn!(
            "updates: the bundle's {KEY} names {:?}, not an https address",
            sealed.address
        );
        return None;
    }
    sealed.address = sealed.address.trim_end_matches('/').to_owned();
    Some(sealed)
}

/// What this Koyo gives a host it adds over SSH (`docs/remote.md` 8.3): a Mac, this release's
/// feed and designated requirement, which its Koyo is fetched by and held to, and a Linux host,
/// the Linux artifacts this bundle carries. Each is its own: a build made here that names where
/// its Linux artifacts are adds a Linux host, and no Mac.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForHosts {
    /// For a build that wasn't released, why it gives a Mac none.
    pub mac: Result<enrol::Mac, Unreleased>,
    pub linux: Option<enrol::Linux>,
}

/// What this Koyo gives a host it adds over SSH.
pub fn for_hosts(may: Blocking<'_>) -> ForHosts {
    let mac = installed::find(may).map(|installed| enrol::Mac {
        feed: installed.feed.address().to_owned(),
        requirement: installed.trust.text_of().to_owned(),
    });
    let sealed = bundled().and_then(|(_, bundle)| sealed_of(&bundle, may));
    ForHosts {
        mac,
        linux: sealed.as_ref().and_then(linux_of),
    }
}

/// The Linux artifacts `sealed` names as the enrolment script takes them: one for each
/// processor. A key that lacks one is logged, and gives none.
fn linux_of(sealed: &Sealed) -> Option<enrol::Linux> {
    let artifact = |arch: &str| {
        let target = format!("{arch}-unknown-linux-gnu");
        let found = (sealed.artifacts.iter()).find(|artifact| artifact.target == target);
        if found.is_none() {
            log::warn!("updates: the bundle's {KEY} has no artifact for {target}");
        }
        found.map(|artifact| enrol::Artifact {
            sha256: artifact.sha256.clone(),
            bytes: artifact.bytes,
            glibc: artifact.glibc.clone(),
        })
    };
    Some(enrol::Linux {
        aarch64: artifact("aarch64")?,
        x86_64: artifact("x86_64")?,
        artifacts: sealed.address.clone(),
    })
}

#[cfg(test)]
mod tests {
    use koyo_gateway_control::update::Artifact;
    use koyo_host::enrol;

    use super::{artifacts_of, linux_of, sealed_of};
    use crate::blocking::in_test;
    use crate::test_support::{scratch, write};

    fn plist(key: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>codes.koyo.desktop</string>
  {key}
</dict></plist>"#
        )
    }

    /// The key, as `script/bundle` seals it, with an artifact for each of `arches`.
    fn sealed(arches: &[&str]) -> String {
        let artifacts: Vec<String> = (arches.iter())
            .map(|arch| {
                format!(
                    "<dict>
        <key>target</key><string>{arch}-unknown-linux-gnu</string>
        <key>file</key><string>koyo-0.2.0-{arch}-unknown-linux-gnu.tar.gz</string>
        <key>sha256</key><string>ab</string>
        <key>bytes</key><integer>41234567</integer>
        <key>glibc</key><string>2.36</string>
      </dict>"
                )
            })
            .collect();
        let artifacts = artifacts.concat();
        format!(
            "<key>KoyoHostArtifacts</key><dict>
    <key>address</key><string>https://dl.koyo.codes/linux/v0.2.0/</string>
    <key>artifacts</key><array>{artifacts}</array>
  </dict>"
        )
    }

    #[test]
    fn a_bundle_names_its_linux_artifacts_in_its_info_plist_or_none() {
        let bundle = scratch("update-host-artifacts").join("Koyo.app");
        let named = |key: &str| {
            write(&bundle, "Contents/Info.plist", plist(key).as_bytes());
            in_test(|may| artifacts_of(&bundle, may))
        };
        assert_eq!(
            named(&sealed(&["aarch64"])),
            Some(vec![Artifact {
                target: "aarch64-unknown-linux-gnu".to_owned(),
                address: "https://dl.koyo.codes/linux/v0.2.0".to_owned(),
                sha256: "ab".to_owned(),
                bytes: 41_234_567,
            }])
        );
        assert_eq!(named(""), None, "a bundle made here names none");
        let plain = sealed(&["aarch64"]).replace("https://", "http://");
        assert_eq!(
            named(&plain),
            None,
            "artifacts are fetched over https alone"
        );
        assert_eq!(named("<key>KoyoHostArtifacts</key><true/>"), None);
    }

    #[test]
    fn a_bundle_gives_a_linux_host_an_artifact_for_each_processor_or_none() {
        let bundle = scratch("update-host-linux").join("Koyo.app");
        let linux = |key: &str| {
            write(&bundle, "Contents/Info.plist", plist(key).as_bytes());
            in_test(|may| sealed_of(&bundle, may)).as_ref().and_then(linux_of)
        };
        assert_eq!(linux(&sealed(&["aarch64"])), None, "one processor's alone");
        let artifact = enrol::Artifact {
            sha256: "ab".to_owned(),
            bytes: 41_234_567,
            glibc: "2.36".to_owned(),
        };
        assert_eq!(
            linux(&sealed(&["aarch64", "x86_64"])),
            Some(enrol::Linux {
                artifacts: "https://dl.koyo.codes/linux/v0.2.0".to_owned(),
                aarch64: artifact.clone(),
                x86_64: artifact,
            })
        );
    }
}
