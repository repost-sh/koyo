import { type PipeChat, pipeKey } from "../protocol/pipes";
import type { Client } from "../server/client";

/**
 * Which app windows show each chat, and which of them acts for it: the window its window pipe
 * goes to. Only a client whose hello said `app` shows a chat or acts.
 *
 * A window shows a chat of the chat view from `threads.open` until `threads.close`, and a CLI
 * chat from `cli.open` until `cli.close`, or until it goes. It acts on a chat as it sends what
 * a person, or an agent through that window's tools, does to it: an act. Opening a chat, a
 * window coming back to it, is none. The window that acts is, among those that show the chat,
 * the one whose latest act on it is latest; with none of them having acted, the one that has
 * shown it longest. Acts are kept by connection, as long as the host runs.
 */
export class Showing {
  /** Runs as the window that acts for a chat, by `pipeKey`, becomes another, or none. */
  readonly #changed: (chat: string) => void;
  /** The windows that show each chat, by `pipeKey`, the one that has shown it longest first. */
  readonly #showing = new Map<string, Set<Client>>();
  /** When each window last acted on each chat it acted on, by `pipeKey`. */
  readonly #acts = new Map<Client, Map<string, number>>();
  /** What orders the acts: one more each. */
  #clock = 0;

  constructor(changed: (chat: string) => void) {
    this.#changed = changed;
  }

  /** `client` shows `chat` from now on; one that shows it already keeps its place. */
  open(chat: PipeChat, client: Client): void {
    if (client.kind !== "app") {
      return;
    }
    const key = pipeKey(chat);
    this.#changing(key, () => {
      const showing = this.#showing.get(key) ?? new Set();
      showing.add(client);
      this.#showing.set(key, showing);
    });
  }

  /** `client` shows `chat` no more. */
  close(chat: PipeChat, client: Client): void {
    const key = pipeKey(chat);
    this.#changing(key, () => {
      this.#stops(key, client);
    });
  }

  /** `client` acted on `chat`. */
  acted(chat: PipeChat, client: Client): void {
    if (client.kind !== "app") {
      return;
    }
    const key = pipeKey(chat);
    this.#changing(key, () => {
      const acts = this.#acts.get(client) ?? new Map<string, number>();
      this.#clock += 1;
      acts.set(key, this.#clock);
      this.#acts.set(client, acts);
    });
  }

  /** `client` went: it shows nothing, and its acts go with it. */
  forget(client: Client): void {
    for (const [key, showing] of this.#showing) {
      if (showing.has(client)) {
        this.#changing(key, () => {
          this.#stops(key, client);
        });
      }
    }
    this.#acts.delete(client);
  }

  /** The window that acts for `chat`; none while no app window shows it. */
  acting(chat: PipeChat): Client | undefined {
    return this.#actingFor(pipeKey(chat));
  }

  #actingFor(key: string): Client | undefined {
    const showing = [...(this.#showing.get(key) ?? [])];
    let acting = showing.at(0);
    let latest = 0;
    for (const client of showing) {
      const act = this.#acts.get(client)?.get(key) ?? 0;
      if (act > latest) {
        latest = act;
        acting = client;
      }
    }
    return acting;
  }

  #stops(key: string, client: Client): void {
    const showing = this.#showing.get(key);
    showing?.delete(client);
    if (showing?.size === 0) {
      this.#showing.delete(key);
    }
  }

  /** Makes `change` to chat `key`, telling whether the window that acts for it changed. */
  #changing(key: string, change: () => void): void {
    const before = this.#actingFor(key);
    change();
    if (this.#actingFor(key) !== before) {
      this.#changed(key);
    }
  }
}
