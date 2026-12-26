import { basename } from "node:path";

import { log } from "../log";
import type { ItemId, RunId } from "../protocol/ids";
import type { Item, Run } from "../protocol/model";
import type { ItemBody, ItemEvent } from "../providers/provider";
import { appended, newItem, type TimelinePlace } from "./records";
import type { Pictures } from "./renditions";
import { isOpen } from "./rules";

/** A provider's report that an item was seen or changed. */
type ItemReport = Extract<ItemEvent, { type: "item.started" | "item.updated" }>;

/** How long text that streamed in may wait before the store keeps it. */
const KEEP_MS = 500;

export class LiveTurn {
  readonly runId: RunId;
  readonly #ids = new Map<string, ItemId>();
  readonly #items = new Map<ItemId, Item>();
  /** The answers whose pictures were asked for, by their ids, as they said then. */
  readonly pictured = new Map<ItemId, string>();
  /** Items whose text grew since the store last had it. */
  readonly #unkept = new Set<ItemId>();
  readonly #pictures: Pictures;
  readonly #keep: (item: Item) => void;
  #keeping: Timer | undefined;
  readonly #ended = Promise.withResolvers<undefined>();

  /** A turn of `runId`, whose tools' pictures `pictures` keeps, and its texts `keep`. */
  constructor(runId: RunId, pictures: Pictures, keep: (item: Item) => void) {
    this.runId = runId;
    this.#pictures = pictures;
    this.#keep = keep;
  }

  /** Resolves once the turn has ended. */
  get ended(): Promise<undefined> {
    return this.#ended.promise;
  }

  /**
   * The row `report` writes: the item it changed, or the item first seen, placed at the
   * timeline place `place` gives (docs/chat.md 4.4) and named for the reports after it.
   */
  seen(report: ItemReport, live: Run, place: () => TimelinePlace): Item {
    const known = this.#item(report.key);
    const status = report.type === "item.updated" ? report.status : known?.status ?? "running";
    const body = this.#pictured(report, known);
    if (known !== undefined) {
      return { ...known, ...body, status };
    }
    const item = newItem(live, place(), body, status);
    this.#ids.set(report.key, item.id);
    this.#items.set(item.id, item);
    return item;
  }

  /** Follows the rows a step wrote, which the store has whole. */
  remember(items: readonly Item[]): void {
    for (const item of items) {
      if (this.#items.has(item.id)) {
        this.#items.set(item.id, item);
        this.#unkept.delete(item.id);
      }
    }
  }

  /** `key`'s item grown by `text`; `undefined` when no item that streams has that name. */
  append(key: string, text: string): Item | undefined {
    const item = this.#item(key);
    const grown = item === undefined ? undefined : appended(item, text);
    if (grown === undefined) {
      log.warn(`Text came for no item that streams (${key}).`);
      return undefined;
    }
    this.#items.set(grown.id, grown);
    this.#unkept.add(grown.id);
    this.#keeping ??= setTimeout(() => {
      this.#keepAll();
    }, KEEP_MS);
    return grown;
  }

  /** The items not yet closed, which the turn's end closes. */
  open(): Item[] {
    return [...this.#items.values()].filter(isOpen);
  }

  /**
   * `rows` with the turn's items as they are now; with `all`, its open items too, whatever
   * their change number, since a client catching up missed the text they grew by.
   */
  overlay(rows: readonly Item[], all: boolean): Item[] {
    const current = rows.map((row) => this.#items.get(row.id) ?? row);
    if (!all) {
      return current;
    }
    const shown = new Set(rows.map((row) => row.id));
    const missed = this.open().filter((item) => !shown.has(item.id));
    return [...current, ...missed].toSorted((a, b) => a.ordinal - b.ordinal);
  }

  /** Keeps what's left to keep, stops keeping, and says the turn ended. */
  end(): void {
    this.#keepAll();
    this.#ended.resolve(undefined);
  }

  /**
   * What `report` says its item is, an answer's with the pictures kept of it while it says the
   * same, and a tool's with those it gave back: those `known`, the item so far, has, then the
   * report's, each kept in the attachments folder under what the tool read or did.
   */
  #pictured(report: ItemReport, known: Item | undefined): ItemBody {
    const { item } = report;
    if (item.kind === "assistant_text" && known?.kind === "assistant_text"
      && known.payload.text === item.payload.text) {
      return { ...item, payload: known.payload };
    }
    if (item.kind !== "tool") {
      return item;
    }
    const had = known?.kind === "tool" ? known.payload.images : [];
    const { files, label } = item.payload;
    const name = basename(files[0] ?? label);
    const given = report.type === "item.updated" ? report.pictures ?? [] : [];
    const kept = given.map(({ mime, data }) => {
      return this.#pictures.keep(name, mime, Buffer.from(data, "base64"));
    });
    return { ...item, payload: { ...item.payload, images: [...had, ...kept] } };
  }

  #item(key: string): Item | undefined {
    const id = this.#ids.get(key);
    return id === undefined ? undefined : this.#items.get(id);
  }

  #keepAll(): void {
    clearTimeout(this.#keeping);
    this.#keeping = undefined;
    for (const id of this.#unkept) {
      const item = this.#items.get(id);
      if (item === undefined) {
        continue;
      }
      try {
        this.#keep(item);
      } catch (error) {
        log.error("Keeping streamed text failed", error);
      }
    }
    this.#unkept.clear();
  }
}
