import { type PipeChat, pipeKey } from "../protocol/pipes";
import type { Session } from "../rpc/sessions";

/**
 * Which app windows show each chat, and which of them acts for it. A window is a session of
 * Koyo's app's (`Session`): only a session whose client said `app` shows a chat or acts.
 *
 * A window shows a chat of the chat view while it has it open (`OpenThread`), and a CLI chat
 * from `OpenCliChat` until `CloseCliChat`, or until its session ends. It acts on a chat as it
 * sends what a person, or an agent through that window's tools, does to it: an act. Opening a
 * chat, a window coming back to it, is none. The window that acts is, among those that show the
 * chat, the one whose latest act on it is latest; with none of them having acted, the one that
 * has shown it longest. Acts are kept by session, as long as the host runs.
 */
export class Showing {
  /** The windows that show each chat, by `pipeKey`, the one that has shown it longest first. */
  readonly #showing = new Map<string, Set<Session>>();
  /** When each window last acted on each chat it acted on, by `pipeKey`. */
  readonly #acts = new Map<Session, Map<string, number>>();
  /** What orders the acts: one more each. */
  #clock = 0;

  /** `client` shows `chat` from now on; one that shows it already keeps its place. */
  open(chat: PipeChat, client: Session): void {
    if (client.kind !== "app") {
      return;
    }
    const key = pipeKey(chat);
    const showing = this.#showing.get(key) ?? new Set();
    showing.add(client);
    this.#showing.set(key, showing);
  }

  /** `client` shows `chat` no more. */
  close(chat: PipeChat, client: Session): void {
    this.#stops(pipeKey(chat), client);
  }

  /** `client` acted on `chat`. */
  acted(chat: PipeChat, client: Session): void {
    if (client.kind !== "app") {
      return;
    }
    const acts = this.#acts.get(client) ?? new Map<string, number>();
    this.#clock += 1;
    acts.set(pipeKey(chat), this.#clock);
    this.#acts.set(client, acts);
  }

  /** `client` went: it shows nothing, and its acts go with it. */
  forget(client: Session): void {
    for (const key of this.#showing.keys()) {
      this.#stops(key, client);
    }
    this.#acts.delete(client);
  }

  /** The window that acts for `chat`; none while no app window shows it. */
  acting(chat: PipeChat): Session | undefined {
    return this.#actingFor(pipeKey(chat));
  }

  #actingFor(key: string): Session | undefined {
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

  #stops(key: string, client: Session): void {
    const showing = this.#showing.get(key);
    showing?.delete(client);
    if (showing?.size === 0) {
      this.#showing.delete(key);
    }
  }
}
