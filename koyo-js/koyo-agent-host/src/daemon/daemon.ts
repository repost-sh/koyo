import { mkdirSync, rmSync } from "node:fs";

import { CliChats } from "../cli/chats";
import { Containers } from "../containers";
import { handlers } from "../host";
import { log, logTo } from "../log";
import { Moves } from "../move/moves";
import { Windows } from "../pipes/window";
import type { Places } from "../place/place";
import { eventLine, HOST_VERSION } from "../protocol/wire";
import type { Provider } from "../providers/provider";
import { stampOf } from "../providers/shared/files";
import { serve } from "../server/server";
import { Store } from "../store/store";
import { Uploads } from "../threads/attachments";
import { Threads } from "../threads/threads";
import { claim, folder } from "./folder";
import { followFile } from "./followed";

/** How long the host waits with nothing to do before it exits. */
const IDLE_MS = 10 * 60_000;
/** How often it looks. */
const IDLE_CHECK_MS = 60_000;
/** How often it looks at whom the device follows. */
const FOLLOWED_CHECK_MS = 1_000;

export interface Options {
  /** The host's folder, `settings::data_dir()/agents`. */
  readonly root: string;
  /**
   * Koyo's own program on this machine, from whoever starts the host: what a chat runs for Koyo's
   * tools and a chat's CLI runs to report.
   */
  readonly koyo: string;
  /** Logs to stderr rather than the folder's log. */
  readonly foreground: boolean;
  /**
   * Runs under a service manager (docs/remote.md 7.4), which keeps it running: it serves until
   * it's stopped, never exiting for having nothing to do.
   */
  readonly service: boolean;
  /**
   * What told the file of what this device is as a host (`Folder.asHost`, `stampOf`) as it was
   * when the host read it, at its start. Once it's another, as a join from the command line
   * makes it, the host stops, for whoever keeps it to start it again in the Claude folder then
   * given (docs/hosts.md 5.2): its service manager, which starts it again as it exits, or its
   * client, when one next asks. The gateway's stops and starts leave it as it is.
   */
  readonly followed: string | undefined;
  /**
   * Whether this device is a host, as the file of what it is as a host said at the host's start
   * (`readAsHost`): Koyo puts each harness there itself (docs/hosts.md 5.2, H14).
   */
  readonly onHost: boolean;
  readonly providers: readonly Provider[];
  /** The place of each folder, where a chat there runs and its files are. */
  readonly places: Places;
  /**
   * How long a window pipe waits for the app it's asked of to serve it or refuse it, in
   * milliseconds (`HANDSHAKE_LIMIT`).
   */
  readonly handshake: number;
  /** Says the host listens: the `ready` line on stdout its starter waits for. */
  readonly ready: () => void;
}

/** What `run` came to: serving until stopped, or nothing, as another host serves. */
export type Served = "stopped" | "another";

/** Serves until the host stops; resolves once it has, with what was live settled. */
export async function run(options: Options): Promise<Served> {
  const dir = folder(options.root);
  const lock = claim(dir);
  if (lock.kind === "taken") {
    log.info(`Another host serves ${dir.root} (${lock.holder}).`);
    return "another";
  }
  if (!options.foreground) {
    logTo(dir.log);
  }
  mkdirSync(dir.attachments, { recursive: true, mode: 0o700 });
  const uploads = Uploads.open(dir.uploads, dir.attachments);
  const store = Store.open(dir.database);
  const windows = new Windows(options.handshake);
  const containers = new Containers({
    folder: dir.containers,
    terminals: dir.terminals,
    places: options.places,
    store,
    windows,
    answers: () => answers,
  });
  const threads = new Threads({
    store,
    providers: options.providers,
    attachments: dir.attachments,
    koyo: options.koyo,
    machine: dir.machine,
    readings: dir.readings,
    places: options.places,
    door: (cwd) => {
      containers.open(cwd);
    },
    now: () => new Date().toISOString(),
  });
  const koyo = { program: options.koyo, dataDir: dir.data };
  const cli = new CliChats({ store, threads, files: dir.cli, koyo });
  const moves = new Moves({
    store,
    threads,
    cli,
    providers: options.providers,
    attachments: dir.attachments,
    places: options.places,
  });

  const stopped = Promise.withResolvers<undefined>();
  let stopping = false;
  const stop = (why: string): void => {
    if (stopping) {
      return;
    }
    stopping = true;
    log.info(`Stopping: ${why}.`);
    stopped.resolve(undefined);
  };
  const answers = handlers({
    threads,
    cli,
    containers,
    windows,
    providers: options.providers,
    attachments: dir.attachments,
    uploads,
    moves,
    shutdown: () => {
      stop("a client asked");
    },
    onHost: options.onHost,
  });
  threads.recover();
  const unfollowGiven = followFile(dir.given, () => {
    threads.tell(eventLine("providers.changed", {}));
  });
  const server = serve(dir.socket, answers);
  containers.recover();
  const onSignal = (signal: NodeJS.Signals): void => {
    stop(signal);
  };
  process.on("SIGTERM", onSignal);
  process.on("SIGINT", onSignal);
  const isIdle = (): boolean => server.clients() === 0 && !threads.busy();
  const stopIdle = (): void => {
    stop("nothing to do for ten minutes");
  };
  const idle = options.service ? undefined : watchIdle(isIdle, stopIdle);
  const following = setInterval(() => {
    if (stampOf(dir.asHost) !== options.followed) {
      stop("the main machine this device follows changed");
    }
  }, FOLLOWED_CHECK_MS);
  log.info(`Host ${String(HOST_VERSION)} (pid ${String(process.pid)}) serves ${dir.socket}.`);
  options.ready();

  await stopped.promise;
  clearInterval(idle);
  clearInterval(following);
  unfollowGiven();
  process.off("SIGTERM", onSignal);
  process.off("SIGINT", onSignal);
  server.stop();
  containers.stop();
  await threads.shutdown();
  store.close();
  rmSync(dir.socket, { force: true });
  log.info("Stopped.");
  return "stopped";
}

/** Calls `done` once `idle` has held for `IDLE_MS`, looking every minute. */
function watchIdle(idle: () => boolean, done: () => void): Timer {
  let since: number | undefined;
  return setInterval(() => {
    if (!idle()) {
      since = undefined;
      return;
    }
    since ??= Date.now();
    if (Date.now() - since >= IDLE_MS) {
      done();
    }
  }, IDLE_CHECK_MS);
}
