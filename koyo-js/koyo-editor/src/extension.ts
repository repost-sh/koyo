import * as vscode from "vscode";

import { perform } from "./commands";
import { setExplorer } from "./explorer";
import { openLink } from "./link";
import linkVariable from "./link-variable.json";
import { parseCommand } from "./protocol";

/**
 * The environment variable Koyo names its end of the link in when it starts the server: the one
 * in `link-variable.json`, which Koyo is compiled from too.
 */
const LINK: string = linkVariable;

/** The longest piece of a line from Koyo the log quotes when the line holds no command. */
const QUOTED = 200;

/**
 * Links this window to Koyo when Koyo started the server: says which folder it shows, and does
 * what Koyo asks, one command after another, once the Explorer is as it comes in Koyo. A server
 * Koyo didn't start has no link, and the extension does nothing in it.
 */
export function activate(context: vscode.ExtensionContext): void {
  const path = process.env[LINK];
  if (path === undefined || path === "") {
    return;
  }
  const log = vscode.window.createOutputChannel("Koyo", { log: true });
  context.subscriptions.push(log);
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
  if (folder?.scheme !== "file") {
    log.info("No folder is open, so this window isn't linked to Koyo.");
    return;
  }

  let queue = setExplorer(context.globalState).catch((error: unknown) => {
    log.error(`Couldn't set the Explorer as it comes: ${String(error)}`);
  });
  const close = openLink(path, folder.fsPath, {
    line(text) {
      const parsed = parseCommand(text);
      if (!parsed.ok) {
        log.warn(`Ignored a line from Koyo, ${text.slice(0, QUOTED)}: ${parsed.error}`);
        return;
      }
      queue = queue.then(async () => {
        await perform(parsed.command);
      }).catch((error: unknown) => {
        log.error(`Couldn't do what Koyo asked (${parsed.command.kind}): ${String(error)}`);
      });
    },
    ended(why) {
      log.info(`The link to Koyo ended: ${why}`);
    },
  });
  context.subscriptions.push({ dispose: close });
  log.info(`Linked to Koyo at ${path}, showing ${folder.fsPath}.`);
}
