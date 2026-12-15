import type { CliChats } from "./cli/chats";
import type { Containers } from "./containers";
import type { Moves } from "./move/moves";
import type { Showing } from "./pipes/showing";
import { HOST_VERSION, RELEASE } from "./protocol/build";
import type { ChatViewStatus } from "./protocol/methods";
import { type Handlers, PROTOCOL } from "./protocol/wire";
import type { ChatView, Provider, ProviderReport } from "./providers/provider";
import type { Client } from "./server/client";
import type { Uploads } from "./threads/attachments";
import type { Threads } from "./threads/threads";

export interface Host {
  readonly threads: Threads;
  /** The chats that run in a provider's own CLI. */
  readonly cli: CliChats;
  /** The socket of each container, its processes' door to the host. */
  readonly containers: Containers;
  /** Which app window shows and acts for each chat. */
  readonly showing: Showing;
  readonly providers: readonly Provider[];
  /** The folder the messages' attachments are in. */
  readonly attachments: string;
  /** The attachments on their way in, in pieces. */
  readonly uploads: Uploads;
  /** What a workspace service asks of the host as it moves a worktree's chats. */
  readonly moves: Moves;
  /** Stops the host: its reply goes first, as the stop starts after the step that asks. */
  readonly shutdown: () => void;
  /**
   * Whether this device is a host, which follows a main machine (docs/hosts.md 5.2): Koyo puts
   * each harness there itself, and the person installs and signs in to none (H14).
   */
  readonly onHost: boolean;
}

/** What `ListProviders` says of a provider's chats in Koyo's chat view; `null` without one. */
export function chatViewStatus(chatView: ChatView | null): ChatViewStatus | null {
  return chatView === null
    ? null
    : { capabilities: chatView.capabilities, instructions: chatView.instructions() };
}

/**
 * What `ListProviders` says of a provider's report on this device: on a host, no command to
 * install its harness or sign in to it, as Koyo puts each harness there itself, and the person
 * signs in to none (docs/hosts.md 5.2, H14).
 */
export function reportHere(report: ProviderReport, onHost: boolean): ProviderReport {
  return onHost ? { ...report, installCommand: null, signInCommand: null } : report;
}

/**
 * What a container's door answers its processes, on its lines (`Containers`): a hello, the
 * reports of the container's CLI chats, and pipes for its chats.
 */
export function doorHandlers(host: Host): Handlers<Client> {
  const { threads, cli, containers } = host;
  return {
    "hello": ({ protocol, release }, client) => {
      client.greet(protocol, release);
      return {
        protocol: PROTOCOL,
        release: RELEASE,
        version: HOST_VERSION,
        pid: process.pid,
        busy: threads.busy(),
      };
    },
    "cli.report": (params, client) => {
      containers.check(params.chat, client.container);
      return cli.report(params);
    },
    "pipe.terminals": async (chat, client) => await containers.terminals(chat, client),
    "pipe.window": (asked, client) => containers.window(asked, client),
  };
}
