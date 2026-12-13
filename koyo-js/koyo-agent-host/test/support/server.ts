import { chmodSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

import { Places } from "../../src/place/place";
import type { Given } from "../../src/providers/shared/given";
import { scratch } from "./scratch";

/**
 * What the server's `koyo` was asked to run: its arguments, the file of the program's
 * environment it was named written `<given>`; the environment it ran with itself; and what that
 * file held, the program's.
 */
export interface Run {
  readonly argv: readonly string[];
  readonly env: Readonly<Record<string, string>>;
  readonly given: Readonly<Record<string, string>>;
}

/**
 * A server whose containers' folders are this machine's own, in a scratch folder, and whose
 * `koyo container exec` runs the program it's given there, plainly: in the folder `--cwd`
 * names, with the environment of the file `--environment` names alone, which it takes, as the
 * helper does in a container. What each exec was asked is kept, for a test to read. `stat` and
 * `dd` there are GNU's, as a container's are.
 */
export interface Server {
  readonly places: Places;
  /** The socket of the server's Incus, which `koyo container exec` is told. */
  readonly incus: string;
  /** The folder of the server's worktrees, a folder each container. */
  readonly work: string;
  /** The home folder of every container's user. */
  readonly home: string;
  /** The folder of the containers' doors; `null` for a server's, each at the host's socket. */
  readonly doors: string | null;
  /** Claude's folder in every container, in the home folder. */
  readonly claudeHome: string;
  /** Koyo's data folder on the server. */
  readonly data: string;
  /** The host's own folder, where it writes the environment the helper takes. */
  readonly folder: string;
  /** What `koyo` was asked, in the order it ran. */
  readonly runs: () => Run[];
}

/** The server's `koyo`, which keeps what it's asked in the folder `LOG` and runs it. */
const KOYO = `#!/bin/bash
log='LOG'
stamp=$(/bin/date +%s)-$$
printf '%s\\n' "$@" >"$log/$stamp.argv"
/usr/bin/env >"$log/$stamp.env"
[ "$1" = container ] && [ "$2" = exec ] || exit 2
shift 2
: >"$log/$stamp.given"
while :; do
  case "$1" in
    --terminal|--plain) shift ;;
    --incus|--work|--home|--doors) shift 2 ;;
    --environment) cp "$2" "$log/$stamp.given" && rm -f "$2" || exit 125; shift 2 ;;
    --cwd) cwd=$2; shift 2 ;;
    --) shift; break ;;
    *) exit 2 ;;
  esac
done
given=()
while IFS= read -r -d '' variable; do given+=("$variable"); done <"$log/$stamp.given"
cd "$cwd" || exit 125
exec /usr/bin/env -i "\${given[@]}" PATH='BIN':/usr/bin:/bin "$@"
`;

/** GNU's `stat` as a container's base has it, for what Koyo asks of it. */
const STAT = `#!/bin/sh
if /usr/bin/stat --version >/dev/null 2>&1; then exec /usr/bin/stat "$@"; fi
[ $# = 5 ] && [ "$1" = -L ] && [ "$2" = -c ] && [ "$4" = -- ] || exit 2
case $3 in
  %.3Y) exec /usr/bin/stat -L -f %Fm -- "$5" ;;
  %s) exec /usr/bin/stat -L -f %z -- "$5" ;;
  *) exit 2 ;;
esac
`;

/**
 * GNU's `dd` as a container's base has it, for what Koyo asks of it: a piece of a file from a
 * byte on, a new file, or a piece written into one from a byte on.
 */
const DD = `#!/bin/sh
if /bin/dd --version >/dev/null 2>&1; then exec /bin/dd "$@"; fi
for arg; do
  case $arg in
    if=*) in=\${arg#if=} ;;
    of=*) out=\${arg#of=} ;;
    skip=*) skip=\${arg#skip=} ;;
    seek=*) seek=\${arg#seek=} ;;
    count=*) count=\${arg#count=} ;;
    conv=excl) new=1 ;;
    bs=*|status=none|iflag=skip_bytes,count_bytes|oflag=seek_bytes|conv=notrunc,nocreat) ;;
    *) exit 2 ;;
  esac
done
if [ -n "\${in-}" ]; then tail -c "+$((skip + 1))" -- "$in" | head -c "$count"; exit; fi
if [ -n "\${new-}" ]; then set -C; exec cat >"$out"; fi
[ -f "$out" ] || exit 1
exec /bin/dd of="$out" bs="$seek" seek=1 conv=notrunc status=none
`;

/**
 * A server whose processes are given `given`; with `withDoors`, one whose containers' doors are
 * in a folder of their own, as a stand-in's are.
 */
export function server(given: () => Given, withDoors = false): Server {
  const root = scratch();
  const made = (name: string): string => {
    const dir = join(root, name);
    mkdirSync(dir, { recursive: true });
    return dir;
  };
  const [log, bin, work, home, data, folder] = [made("log"), made("bin"), made("work"),
    made("home"), made("data"), made("agents")];
  const claudeHome = join(home, ".claude");
  const doors = withDoors ? join(root, "doors") : null;
  const incus = join(root, "incus.sock");
  const koyo = join(root, "koyo");
  script(koyo, KOYO.replace("LOG", log).replace("BIN", bin));
  script(join(bin, "stat"), STAT);
  script(join(bin, "dd"), DD);
  return {
    places: new Places({ koyo, incus, work, home, doors, data, folder, given }),
    incus,
    work,
    home,
    doors,
    claudeHome,
    data,
    folder,
    runs: () => runsIn(log),
  };
}

/** The words that tell `koyo container exec` where `on`'s containers are. */
export function siteOf(on: Server): string[] {
  return [
    "--incus",
    on.incus,
    "--work",
    on.work,
    "--home",
    on.home,
    ...on.doors === null ? [] : ["--doors", on.doors],
  ];
}

/** The folder `repo` of container `name`, made. */
export function checkout(on: Server, name: string, repo = "repo"): string {
  const folder = join(on.work, name, repo);
  mkdirSync(folder, { recursive: true });
  return folder;
}

function script(path: string, text: string): void {
  writeFileSync(path, text);
  chmodSync(path, 0o755);
}

/** The runs kept in `log`, in the order they ran. */
function runsIn(log: string): Run[] {
  const argvs = readdirSync(log).filter((name) => name.endsWith(".argv"));
  const ordered = argvs.toSorted((a, b) => {
    return statSync(join(log, a)).mtimeMs - statSync(join(log, b)).mtimeMs;
  });
  return ordered.map((name) => {
    const stem = name.slice(0, -".argv".length);
    const argv = readFileSync(join(log, name), "utf8").split("\n").slice(0, -1).map((word, at,
      words) => words[at - 1] === "--environment" ? "<given>" : word);
    const read = (kind: string, end: string): Record<string, string> => {
      const text = readFileSync(join(log, `${stem}.${kind}`), "utf8");
      return Object.fromEntries(text.split(end).flatMap((variable) => {
        const at = variable.indexOf("=");
        return at < 0 ? [] : [[variable.slice(0, at), variable.slice(at + 1)]];
      }));
    };
    return { argv, env: read("env", "\n"), given: read("given", "\0") };
  });
}
