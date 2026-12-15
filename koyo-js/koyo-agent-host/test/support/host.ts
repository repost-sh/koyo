import { mkdirSync } from "node:fs";

import { CliChats } from "../../src/cli/chats";
import { Containers } from "../../src/containers";
import { type Folder, folder } from "../../src/daemon/folder";
import { doorHandlers, type Host } from "../../src/host";
import { Moves } from "../../src/move/moves";
import { Showing } from "../../src/pipes/showing";
import { FakeProvider } from "../../src/providers/fake";
import type { Provider } from "../../src/providers/provider";
import type { Served } from "../../src/rpc/calls";
import { Sessions } from "../../src/rpc/sessions";
import { Store } from "../../src/store/store";
import { Uploads } from "../../src/threads/attachments";
import { Threads } from "../../src/threads/threads";
import { PLACES } from "./places";
import { scratch } from "./scratch";

/** The `koyo` the hosts here are put together with. */
export const KOYO = "/Applications/Koyo.app/Contents/MacOS/koyo";

/** A host put together in a test, as the daemon puts one together, and what the test reads. */
export interface Assembled {
  readonly served: Served;
  readonly host: Host;
  readonly store: Store;
  readonly provider: FakeProvider;
  readonly dir: Folder;
  /** Stops it, as one that exits does: its sockets close and its store with them. */
  readonly stop: () => void;
}

const assembled: Assembled[] = [];

/**
 * A host serving the folder `root`, a scratch folder unless named, `extra` providers after its
 * fake one, on a host if `onHost`: what `stopAssembled`, which a test file runs after each test,
 * stops. One put together again in the same folder has what the one before kept.
 */
export function assemble(
  extra: readonly Provider[] = [],
  onHost = false,
  root = scratch(),
): Assembled {
  const dir = folder(root);
  mkdirSync(dir.attachments, { recursive: true });
  const store = Store.open(dir.database);
  const provider = new FakeProvider();
  const providers = [provider, ...extra];
  const containers = new Containers({
    folder: dir.containers,
    terminals: dir.terminals,
    places: PLACES,
    store,
    answers: () => doorHandlers(host),
  });
  const threads = new Threads({
    store,
    providers,
    attachments: dir.attachments,
    koyo: KOYO,
    machine: dir.machine,
    readings: dir.readings,
    places: PLACES,
    door: (cwd) => {
      containers.open(cwd);
    },
    now: () => new Date().toISOString(),
  });
  const koyo = { program: KOYO, dataDir: dir.data };
  const cli = new CliChats({ store, threads, files: dir.cli, koyo });
  const host: Host = {
    threads,
    cli,
    containers,
    showing: new Showing(),
    providers,
    attachments: dir.attachments,
    uploads: Uploads.open(dir.uploads, dir.attachments),
    moves: new Moves({
      store, threads, cli, providers, attachments: dir.attachments, places: PLACES,
    }),
    shutdown: () => {},
    onHost,
  };
  const sessions = new Sessions();
  const stopping = new AbortController();
  let running = true;
  const made: Assembled = {
    served: { host, sessions, stopping: stopping.signal },
    host,
    store,
    provider,
    dir,
    stop: () => {
      if (running) {
        running = false;
        stopping.abort();
        sessions.closeAll();
        containers.stop();
        store.close();
      }
    },
  };
  assembled.push(made);
  return made;
}

/** Stops every host `assemble` put together. */
export function stopAssembled(): void {
  for (const made of assembled.splice(0)) {
    made.stop();
  }
}
