import type { Socket } from "bun";

import { errorMessage, log } from "../log";
import { HostError } from "../protocol/errors";
import type { Client } from "../server/client";
import { socketAddress } from "../socket";
import { ConnectionEnd, type Heard, Pipe } from "./pipe";

const encoder = new TextEncoder();
const SUPERSEDED = "A newer pipe for this chat's terminals took this one's place.";

export interface TerminalsOptions {
  /** The terminal daemon's socket for containers (`TermDir::contained`). */
  readonly daemon: string;
  /** The container's worktree, `<work>/<name>`, which the daemon holds the pipe to. */
  readonly worktree: string;
  /** The client of the container's socket that asked, held until the pipe is made. */
  readonly client: Client;
  /** Runs once, as the pipe ends, or isn't made. */
  readonly ended: () => void;
}

/** The daemon's end of a pipe being made, which hears nothing until the pipe is. */
class Daemon {
  readonly end: ConnectionEnd;
  #heard: Heard | undefined;
  #closed = false;

  constructor(socket: Socket<Daemon>) {
    this.end = new ConnectionEnd({
      write: (bytes) => socket.write(bytes),
      pause: () => {
        socket.pause();
      },
      resume: () => {
        socket.resume();
      },
      end: () => {
        socket.end();
      },
    });
  }

  /** From now on its bytes and turns go to the pipe that hears it as `heard`. */
  join(heard: Heard): void {
    this.#heard = heard;
    if (this.#closed) {
      heard.closed();
    }
  }

  sent(bytes: Uint8Array): void {
    this.#heard?.sent(bytes);
  }

  drained(): void {
    this.end.drain();
    this.#heard?.drained();
  }

  closed(): void {
    this.#closed = true;
    this.#heard?.closed();
  }
}

/**
 * A pipe from a client of a container's socket to the terminal daemon (docs/cloud.md 5), made as
 * it's constructed: it dials the daemon's socket for containers, writes the one line that names
 * the container's worktree, then joins the two, the client's bytes past its request going first.
 * The daemon holds whoever comes through to that worktree, as an agent. One the daemon can't be
 * reached for, or that was ended as it was made, a newer pipe for the chat taking its place, is
 * refused, and ends the client's connection.
 */
export class Terminals {
  /** Settles once the pipe is made, or refused. */
  readonly made: Promise<void>;
  readonly #options: TerminalsOptions;
  #pipe: Pipe | undefined;
  #ended = false;

  constructor(options: TerminalsOptions) {
    this.#options = options;
    options.client.hold();
    this.made = this.#make();
  }

  /** Ends the pipe, made or not. */
  end(): void {
    this.#ended = true;
    this.#pipe?.end();
  }

  async #make(): Promise<void> {
    const { client, ended, worktree } = this.#options;
    let socket: Socket<Daemon>;
    try {
      socket = await dial(this.#options.daemon);
    } catch (error) {
      ended();
      log.warn("The terminal daemon's socket for containers wasn't reached", error);
      const message = `Koyo's terminal daemon wasn't reached here: ${errorMessage(error)}`;
      throw new HostError("internal", message, { last: true });
    }
    const daemon = socket.data;
    if (this.#ended) {
      daemon.end.end();
      ended();
      throw new HostError("conflict", SUPERSEDED, { last: true });
    }
    daemon.end.write(encoder.encode(`${JSON.stringify({ worktree })}\n`));
    const pipe = new Pipe(client.asEnd(), daemon.end, ended);
    this.#pipe = pipe;
    daemon.join(pipe.heard(1));
    client.join(pipe.heard(0));
  }
}

/** A connection to the daemon's socket at `path`. */
async function dial(path: string): Promise<Socket<Daemon>> {
  return await Bun.connect<Daemon>({
    unix: socketAddress(path),
    socket: {
      open(socket) {
        socket.data = new Daemon(socket);
      },
      data(socket, chunk) {
        socket.data.sent(chunk);
      },
      drain(socket) {
        socket.data.drained();
      },
      close(socket) {
        socket.data.closed();
      },
      error(socket, error) {
        log.warn("A terminal pipe's connection to the daemon failed", error);
        socket.data.closed();
      },
    },
  });
}
