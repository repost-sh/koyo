import { mkdir, readdir, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";

import manifest from "../package.json";
import { type Appearance, colorTheme } from "../src/themes";

/**
 * Builds the extension into dist/, a folder VS Code loads as it is (script/editor-server adds it
 * to the server's built-in extensions): the extension bundled into one CommonJS file for the
 * extension host's Node, `vscode` left for the host to give it; the two colour themes, made
 * from Koyo's palette; and the manifest, written last, so a build that stopped part way has
 * none and is built again. The folder is emptied rather than removed: in script/linux's container
 * another file system lies over it, which can't be removed.
 */
const root = join(import.meta.dir, "..");
const dist = join(root, "dist");

await mkdir(dist, { recursive: true });
for (const entry of await readdir(dist)) {
  await rm(join(dist, entry), { recursive: true, force: true });
}
const built = await Bun.build({
  entrypoints: [join(root, "src/extension.ts"), join(root, "src/launch.ts")],
  outdir: dist,
  target: "node",
  format: "cjs",
  minify: true,
  external: ["vscode"],
});
if (!built.success) {
  throw new AggregateError(built.logs, "The extension didn't build");
}

await mkdir(join(dist, "themes"));
const appearances: readonly Appearance[] = ["dark", "light"];
for (const appearance of appearances) {
  const file = join(dist, "themes", `koyo-${appearance}.json`);
  await writeFile(file, `${JSON.stringify(colorTheme(appearance), null, 2)}\n`);
}

/** What VS Code reads of the manifest: the workspace's own fields are left out. */
const {
  name, displayName, description, version, publisher, license, engines, extensionKind,
  activationEvents, main, contributes,
} = manifest;
const extension = {
  name, displayName, description, version, publisher, license, engines, extensionKind,
  activationEvents, main, contributes,
};
await writeFile(join(dist, "package.json"), `${JSON.stringify(extension, null, 2)}\n`);
