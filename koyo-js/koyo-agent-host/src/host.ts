import type { CliChats } from "./cli/chats";
import type { Containers } from "./containers";
import type { Moves } from "./move/moves";
import type { Windows } from "./pipes/window";
import type { ChatViewStatus } from "./protocol/methods";
import { eventLine, type Handlers, HOST_VERSION, PROTOCOL, RELEASE } from "./protocol/wire";
import type { ChatView, Provider, ProviderReport } from "./providers/provider";
import type { Client } from "./server/client";
import { checkMessage, readPiece, type Uploads } from "./threads/attachments";
import type { Threads } from "./threads/threads";

export interface Host {
  readonly threads: Threads;
  /** The chats that run in a provider's own CLI. */
  readonly cli: CliChats;
  /** The socket of each container, its processes' door to the host. */
  readonly containers: Containers;
  /** The window pipes of the chats, and which app window shows and acts for each chat. */
  readonly windows: Windows;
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

/** What `providers.status` says of a provider's chats in Koyo's chat view; `null` without one. */
function chatViewStatus(chatView: ChatView | null): ChatViewStatus | null {
  return chatView === null
    ? null
    : { capabilities: chatView.capabilities, instructions: chatView.instructions() };
}

/**
 * What `providers.status` says of a provider's report on this device: on a host, no command to
 * install its harness or sign in to it, as Koyo puts each harness there itself, and the person
 * signs in to none (docs/hosts.md 5.2, H14).
 */
export function reportHere(report: ProviderReport, onHost: boolean): ProviderReport {
  return onHost ? { ...report, installCommand: null, signInCommand: null } : report;
}

export function handlers(host: Host): Handlers<Client> {
  const { threads, cli, containers, windows, uploads, moves } = host;
  const { showing } = windows;
  const greeted = new Set<Client>();
  const answers: Handlers<Client> = {
    "hello": ({ client: { kind }, protocol, release }, client) => {
      client.greet(kind, protocol, release);
      greeted.add(client);
      client.onClose(() => {
        greeted.delete(client);
        threads.forget(client);
        showing.forget(client);
        uploads.drop(client);
        moves.drop(client);
      });
      return {
        protocol: PROTOCOL,
        release: RELEASE,
        version: HOST_VERSION,
        pid: process.pid,
        busy: threads.busy() || greeted.size > 1,
      };
    },
    "shutdown": () => {
      host.shutdown();
      return {};
    },
    "preferences.set": (preferences) => {
      threads.setPreferences(preferences);
      return {};
    },
    "machine.reload": () => {
      threads.reloadMachine();
      return {};
    },
    "providers.status": async ({ refresh }) =>
      await Promise.all(host.providers.map(async (provider) => {
        const [status, own] = await Promise.all([provider.status(refresh), cli.status(provider)]);
        const report = reportHere(status, host.onHost);
        return { ...report, chatView: chatViewStatus(provider.chatView), cli: own };
      })),
    "catalog": async ({ provider, cwd, commands }) => {
      const catalog = await threads.hosted(provider).chatView.catalog(cwd, commands);
      return { ...catalog, defaultMode: threads.config.defaultMode ?? catalog.defaultMode };
    },
    "threads.watch": (_params, client) => {
      const summaries = threads.watch(client);
      for (const summary of cli.summaries()) {
        client.send(eventLine("cli.summary", summary));
      }
      return summaries;
    },
    "threads.create": (params) => threads.create(params),
    "threads.open": ({ threadId, sinceSeq }, client) => {
      const snapshot = threads.actor(threadId).open(client, sinceSeq);
      showing.open({ chat: threadId }, client);
      return snapshot;
    },
    "threads.history": ({ threadId, before, runs }) =>
      threads.actor(threadId).history(before, runs),
    "threads.close": ({ threadId }, client) => {
      threads.actor(threadId).close(client);
      showing.close({ chat: threadId }, client);
      return {};
    },
    "threads.update": ({ threadId, ...change }, client) => {
      showing.acted({ chat: threadId }, client);
      return threads.actor(threadId).update(change);
    },
    "threads.tab": ({ threadId, open }, client) => {
      if (open) {
        showing.acted({ chat: threadId }, client);
      }
      threads.actor(threadId).tab(open);
      return {};
    },
    "threads.read": ({ threadId }) => {
      threads.actor(threadId).read();
      return {};
    },
    "threads.delete": ({ threadId }) => {
      threads.delete(threadId);
      return {};
    },
    "threads.filesBack": async ({ threadId, runId }, client) => {
      showing.acted({ chat: threadId }, client);
      return { filesBack: await threads.filesBack(threadId, runId) };
    },
    "threads.rewind": async ({ threadId, runId, restoreFiles }, client) => {
      showing.acted({ chat: threadId }, client);
      return { prompt: await threads.rewind(threadId, runId, restoreFiles) };
    },
    "turns.send": ({ threadId, prompt, delivery }, client) => {
      showing.acted({ chat: threadId }, client);
      const actor = threads.actor(threadId);
      checkMessage(host.attachments, prompt.text, prompt.attachments);
      return actor.send(prompt, delivery);
    },
    "turns.stop": ({ threadId, force }, client) => {
      showing.acted({ chat: threadId }, client);
      threads.actor(threadId).stop(force);
      return {};
    },
    "turns.compact": ({ threadId }, client) => {
      showing.acted({ chat: threadId }, client);
      return { runId: threads.actor(threadId).compact() };
    },
    "queue.remove": ({ threadId, runId }, client) => {
      showing.acted({ chat: threadId }, client);
      threads.actor(threadId).state.removeQueued(runId);
      return {};
    },
    "queue.edit": ({ threadId, runId, text, attachments }, client) => {
      showing.acted({ chat: threadId }, client);
      const actor = threads.actor(threadId);
      checkMessage(host.attachments, text, attachments);
      actor.state.editQueued(runId, text, attachments);
      return {};
    },
    "queue.sendNow": ({ threadId, runId }, client) => {
      showing.acted({ chat: threadId }, client);
      return { delivered: threads.actor(threadId).sendNow(runId) };
    },
    "queue.resume": ({ threadId }, client) => {
      showing.acted({ chat: threadId }, client);
      threads.actor(threadId).resume();
      return {};
    },
    "requests.respond": ({ threadId, requestId, response }, client) => {
      showing.acted({ chat: threadId }, client);
      threads.actor(threadId).respond(requestId, response);
      return {};
    },
    "attachments.write": ({ uploadId, data, end }, client) => ({
      attachment: uploads.write(client, uploadId, Buffer.from(data, "base64"), end),
    }),
    "attachments.read": ({ file, offset }) => readPiece(host.attachments, file, offset),
    "cli.launch": async (params) => {
      const launch = await cli.launch(params);
      if (launch.state === "ready") {
        containers.open(params.cwd);
      }
      return launch;
    },
    "cli.report": (params, client) => {
      containers.check(params.chat, client.container);
      return cli.report(params);
    },
    "cli.ask": (params, client) => {
      showing.acted({ cliChat: params.chat }, client);
      cli.ask(params);
      return {};
    },
    "cli.setup": async (params) => {
      await cli.setup(params);
      return {};
    },
    "cli.forget": ({ chat }) => {
      cli.forget(chat);
      return {};
    },
    "move.hold": async ({ cwd, move }, client) => ({
      held: await threads.holds.hold(cwd, move, client),
    }),
    "move.release": ({ move }) => {
      moves.release(move);
      return {};
    },
    "move.chats": ({ cwd }) => ({ chats: threads.chatsIn(cwd) }),
    "move.handOver": async ({ cwd, move }, client) => ({
      piece: await moves.handOver(cwd, move, client),
    }),
    "move.takeIn": async ({ arrival, piece }) => {
      await moves.takeIn(arrival, piece);
      return {};
    },
    "move.forget": async ({ cwd }) => {
      await moves.forget(cwd);
      return {};
    },
    "pipe.terminals": async (chat, client) => await containers.terminals(chat, client),
    "pipe.window": async (asked, client) => await containers.window(asked, client),
    "pipe.serve": ({ pipe }, client) => {
      windows.serve(pipe, client);
      return {};
    },
    "pipe.refuse": ({ pipe, error }) => {
      windows.refuse(pipe, error);
      return {};
    },
    "cli.open": ({ chat, resume }, client) => {
      showing.open({ cliChat: chat }, client);
      if (!resume) {
        showing.acted({ cliChat: chat }, client);
      }
      return {};
    },
    "cli.close": ({ chat }, client) => {
      showing.close({ cliChat: chat }, client);
      return {};
    },
  };
  return answers;
}
