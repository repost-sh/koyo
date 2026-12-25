---
name: release
description: Release a new version of Koyo: tag it, build, sign, notarize and publish the Mac app on GitHub from this Mac, and get the phone app to TestFlight through the TestFlight workflow. Use when asked to "release", "cut a release", "ship a new version", "publish Koyo", "notarize and publish", "send the phone app to TestFlight", or /release.
---

# Release Koyo

A release is a version tag on `main`. The Mac app is built from that tag on this Mac with the repository's scripts and published as a GitHub release; every installed Koyo then updates itself from it. The phone app is built and uploaded to TestFlight by the TestFlight workflow on GitHub's own Mac.

Publishing can't be taken back: a release is published once, under a version that comes after the published one, and one that failed half way is made again under a new tag, never over the first (`script/publish`). So everything is checked before the tag is pushed and again before `script/publish` runs.

## Before the tag

1. The version: three numbers, the one after the latest tag (`git tag --sort=-v:refname | head -1`) unless the person names another. The tag is `v<version>`.
2. The commit: the tip of `main`, pushed, with nothing uncommitted. Work on a branch is on `main` first; if `main` has commits the branch lacks, they are merged and checked before anything is tagged.
3. `script/check` passes. It needs a Mac whose file watching works: when its file-watching tests time out and `fseventsd` sits at 100% CPU, the Mac needs a restart, not the tests a retry. Say which tests didn't run rather than release as though they had.
4. The phone's tests passed on GitHub's Mac for that commit: `script/phone-tested` says so. The push to `main` ran them (`.github/workflows/phone-tests.yml`), about half an hour from the push; while they run, follow them with `gh run watch <id> --exit-status` rather than tag. The tag's TestFlight run refuses a commit that didn't pass, and a tag isn't moved, so one that failed is fixed on `main` first.
5. CEF: `script/cef-update --check` prints nothing when the checkout is on the newest Chromium the `cef` crate carries. The framework in `.tools/cef/<version>/cef_macos_<arch>` has to be built from this checkout's patches: its `Resources/koyo-build.txt` lists a `patch` line for each file in `script/cef-patches/`. When it doesn't, run `script/cef` in a Koyo terminal; it can take two hours, and `script/browser-engine` packages the result.
6. Docker is running (`docker info`): the Linux host artifacts are built in it.
7. Signing, both in the login keychain of the Mac releases are made on: a `Developer ID Application` identity (`security find-identity -v -p codesigning`) and the notary profile `koyo-notary` (`xcrun notarytool history --keychain-profile koyo-notary` answers with the history when it's there).

## The Mac release

Long steps run in a Koyo terminal (`mcp__koyo__terminal_open`), not in Bash, so the person can watch them. Nothing in the worktree changes while they run: a commit or a checkout under a build puts the wrong commit in it.

1. Tag and push, which also starts the TestFlight workflow:

   ```sh
   git tag -a v<version> -m "Koyo <version>" <commit>
   git push origin v<version>
   ```

2. Build, sign and notarize, with `HEAD` at the tagged commit. About 25 minutes: the Linux artifacts, the release build, then Apple.

   ```sh
   script/release-version <version>
   script/hosts --release
   script/release \
     --feed https://github.com/repost-sh/koyo/releases/latest/download/feed.json \
     --host-artifacts https://github.com/repost-sh/koyo/releases/download/v<version> \
     --sign "<the Developer ID Application identity, as security prints it>" \
     --notary koyo-notary
   ```

   `script/release-version` writes the version into `koyo-rs/Cargo.toml` and the lockfile for the build and commits nothing. The result is in `koyo-rs/target/release-out/<target>/`: `Koyo-<version>.dmg`, a `koyo-<version>-<linux target>.tar.gz` for each processor, and `feed.json`.

3. Check it before it's published:

   ```sh
   spctl --assess --type open --context context:primary-signature -v koyo-rs/target/release-out/<target>/Koyo-<version>.dmg
   xcrun stapler validate koyo-rs/target/release-out/<target>/Koyo-<version>.dmg
   ```

   The first says `accepted` and `source=Notarized Developer ID`. `feed.json` names the version, and the app in `koyo-rs/target/bundle/Koyo.app` carries it as `CFBundleShortVersionString`, with the feed above as `KoyoUpdateFeed`.

4. Publish, then put the development version back:

   ```sh
   GITHUB_REPOSITORY=repost-sh/koyo GITHUB_TOKEN=$(gh auth token) script/publish github
   git checkout -- koyo-rs/Cargo.toml koyo-rs/Cargo.lock
   ```

   The image and the Linux artifacts go up first and the feed last. `gh release view v<version>` then lists the four files, not a draft, and `curl -fsSL https://github.com/repost-sh/koyo/releases/latest/download/feed.json` names the new version.

The Release and CEF workflows (`.github/workflows/release.yml`, `cef.yml`) do the same on a Mac of the project's own registered as a runner, and publish to a bucket as well. While no such runner is registered they are switched off (`gh api repos/repost-sh/koyo/actions/workflows --jq '.workflows[] | "\(.name): \(.state)"'`), and the Mac release is made as above.

## The phone, to TestFlight

`.github/workflows/testflight.yml` runs on GitHub's Xcode Mac for a pushed version tag, each night for `main` when its commit wasn't uploaded yet, and on demand. It tests nothing itself: it takes a commit that passed the phone's tests as it was pushed to `main` (`script/phone-tested`), archives the app unsigned, and has App Store Connect sign the archive and take it (`script/phone testflight upload --archive`), as the App Store Connect API key in the repository's secrets asks. What cargo built is read from the cache a run on `main` kept, since GitHub lets a tag's run read no other tag's: the nightly makes `main`'s again when the lockfile changed. A tag's build is the tag's version (`script/release-version`); its build number is the UTC time.

1. Find the run the tag started and follow it:

   ```sh
   gh run list --workflow testflight.yml --limit 3
   gh run watch <id> --exit-status
   ```

2. It ends with `Uploaded Koyo <version> (<build>) to TestFlight` in the log of its last job (`gh run view <id> --log | grep Uploaded`). Apple then processes the build for a few minutes before TestFlight lists it.

To start one by hand, as after a fix to the workflow or to `script/phone`: a run reads the workflow at the ref it runs on, so a fix made after the tag never reaches the tag's run. Run it on `main`, once its commit passed the phone's tests, and name the version:

```sh
gh workflow run testflight.yml --ref main -f version=<version>
```

`-f upload=false` builds alone, as to make `main`'s cache before a release whose lockfile changed that day.

## When it fails

- Report the first error with its step, from the terminal or from `gh run view <id> --log-failed`. Fix the cause in the script or the workflow; don't route around it.
- The phone's tests failing on the runner while they pass here is a failure of the tests on that machine, to be found and fixed. `-f skip-tests=true` uploads a commit that hasn't passed them: only when the person says so, and say then that the build went up untested by CI.
- `script/publish` refusing because the version is published already, or isn't after the published one: a new tag, one version on. Never move or reuse a tag.
- Notarization refused: `xcrun notarytool log <submission id> --keychain-profile koyo-notary` says why.
- A push that changes a workflow file is refused over HTTPS without the `workflow` scope; the repository's SSH remote takes it.

## Report

Say what was published and where: the release's address, that Gatekeeper accepts the image as notarized, what the feed names, and the TestFlight version and build with its run. Say as plainly what was not verified: checks that couldn't run, tests skipped, a build uploaded untested.
