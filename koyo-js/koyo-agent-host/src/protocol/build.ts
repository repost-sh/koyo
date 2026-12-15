import { z } from "zod";

import manifest from "../../../../koyo-rs/Cargo.toml";
import hostVersion from "./host-version.json";

/**
 * The host's version (docs/chat.md C9): its build's, which `script/daemon-version` keeps beside
 * a fingerprint of the host's sources, so a change a running host must restart for raises it.
 * It's the number in `host-version.json`, which the app is compiled from too
 * (`koyo-rs/koyo-chat-api/src/lib.rs`), so an app and the host it carries say the same. The host
 * writes it beside its socket before it listens (`writeVersion`), which an app reads before it
 * says a word to it.
 */
export const HOST_VERSION: number = hostVersion;

/** What the host reads of the Rust workspace's manifest. */
const Manifest = z.object({
  workspace: z.object({ package: z.object({ version: z.string().min(1) }) }),
});

/**
 * The release of Koyo this host came with, as `0.2.0`: the workspace's version, which
 * `script/release-version` sets in its manifest, read from it as the host is built.
 */
export const RELEASE: string = Manifest.parse(manifest).workspace.package.version;
