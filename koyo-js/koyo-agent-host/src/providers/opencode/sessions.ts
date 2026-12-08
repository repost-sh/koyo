import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

import { z } from "zod";

import { foreignRow } from "../shared/files";

/** What opencode keeps of a session, of what Koyo reads. */
const Session = z.object({ directory: z.string().min(1) });

/**
 * The folder opencode started session `session` in, as its database keeps it (measured on
 * 2.4.3): `OPENCODE_DB`, or `opencode.db`, in its data folder. `null` when it keeps no such
 * session.
 */
export function opencodeStartedIn(session: string): string | null {
  const path = resolve(join(dataHome(), "opencode"), process.env["OPENCODE_DB"] ?? "opencode.db");
  if (!existsSync(path)) {
    return null;
  }
  const row = foreignRow(path, "SELECT directory FROM session_v2 WHERE id = ?", session);
  return row === null ? null : Session.parse(row).directory;
}

/** Where opencode keeps its data, in the folder of its own: `XDG_DATA_HOME`, or its default. */
function dataHome(): string {
  const given = process.env["XDG_DATA_HOME"];
  return given === undefined || given === "" ? join(homedir(), ".local", "share") : given;
}
