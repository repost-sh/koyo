import linkVersion from "./link-version.json";

/**
 * The link's version, which the extension's first line tells Koyo: the extension is a part of
 * the server Koyo ships, so another version is another Koyo's server. It's the number in
 * `link-version.json`, which Koyo is compiled from too (`koyo-rs/koyo/src/browser/editor/wire.rs`),
 * so the two ends can't say two versions.
 */
export const PROTOCOL: number = linkVersion;

/** What Koyo tells the workbench, one line each. */
export type Command = {
  readonly kind: "open";
  readonly path: string;
  readonly line: number | null;
  readonly column: number | null;
}
| { readonly kind: "changes" };

/** A line from Koyo read: the command it holds, or why it holds none. */
export type Parsed = { readonly ok: true; readonly command: Command }
  | { readonly ok: false; readonly error: string };

function isRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** A 1-based positive integer, or null. */
function isPlace(value: unknown): value is number | null {
  return value === null || (typeof value === "number" && Number.isInteger(value) && value >= 1);
}

function parseOpen(body: unknown): Parsed {
  if (!isRecord(body)) {
    return { ok: false, error: "open must be an object" };
  }
  const keys = Object.keys(body);
  if (keys.length !== 3 || !("path" in body) || !("line" in body) || !("column" in body)) {
    return { ok: false, error: "open expects path, line, and column" };
  }
  const { path, line, column } = body;
  if (typeof path !== "string" || !path.startsWith("/")) {
    return { ok: false, error: "open.path must be an absolute path" };
  }
  if (!isPlace(line) || !isPlace(column)) {
    return { ok: false, error: "open.line and open.column must be positive integers or null" };
  }
  return { ok: true, command: { kind: "open", path, line, column } };
}

function parseChanges(body: unknown): Parsed {
  return isRecord(body) && Object.keys(body).length === 0
    ? { ok: true, command: { kind: "changes" } }
    : { ok: false, error: "changes expects an empty object" };
}

export function parseCommand(line: string): Parsed {
  let value: unknown;
  try {
    value = JSON.parse(line);
  } catch (error) {
    return { ok: false, error: `not JSON: ${String(error)}` };
  }
  if (!isRecord(value)) {
    return { ok: false, error: "command must be an object" };
  }
  const keys = Object.keys(value);
  const [key] = keys;
  if (keys.length !== 1 || key === undefined) {
    return { ok: false, error: "command must have exactly one key" };
  }
  switch (key) {
    case "open":
      return parseOpen(value["open"]);
    case "changes":
      return parseChanges(value["changes"]);
    default:
      return { ok: false, error: `unknown command ${key}` };
  }
}

/** The one line the extension says, first: the folder its workbench has open. */
export function helloLine(folder: string): string {
  return `${JSON.stringify({ hello: { protocol: PROTOCOL, folder } })}\n`;
}
