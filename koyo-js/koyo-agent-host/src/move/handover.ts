import { join } from "node:path";

import { here } from "../place/here";
import type { Place, Places } from "../place/place";
import type { ThreadId } from "../protocol/ids";
import { ATTACHMENT_PIECE_BYTES, type Item, type Request, type Run } from "../protocol/model";
import type { Handed } from "../protocol/moves";
import type { Conversations } from "../providers/provider";
import type { Store, Stored } from "../store/store";

/** How many rows a page of the store reads at once. */
const PAGE = 256;

/** Where a host's chats are kept, which it hands over from. */
export interface Kept {
  readonly store: Store;
  /** The folder the messages' attachments are in. */
  readonly attachments: string;
  /** The conversations' files of provider `id`, if it has files that travel. */
  readonly conversations: (id: string) => Conversations | undefined;
  /** The place of each folder, where its chats' conversations are kept. */
  readonly places: Places;
}

/**
 * The chats of folder `cwd` as pieces, in the order the taking host writes them as they come
 * (`Handed`): each thread, oldest first, so a subagent's comes after the thread that started it,
 * with its rows; each chat in a provider's own CLI; the files their messages attach, from this
 * machine; and the files of their conversations, from the folder's place. Read as they're asked
 * for, from the chats as they are then.
 */
export async function* handOver(kept: Kept, cwd: string): AsyncGenerator<Handed, void, undefined> {
  const { store } = kept;
  const threads = store.threadsIn(cwd);
  for (const thread of threads) {
    yield { kind: "thread", thread, head: store.head(thread.id) };
    yield* rows(store, thread.id);
  }
  const chats = store.cliChatsIn(cwd);
  for (const { id, provider, conversation } of chats) {
    yield { kind: "cli", chat: id, provider, conversation };
  }
  for (const file of store.attachmentsIn(cwd)) {
    yield* pieces(here(kept.attachments), join(kept.attachments, file), (offset, data) => ({
      kind: "attachment",
      file,
      offset,
      data,
    }));
  }
  const said = [
    ...threads.map(({ provider, sessionId }) => ({ provider, id: sessionId })),
    ...chats.map(({ provider, conversation }) => ({ provider, id: conversation })),
  ];
  const place = kept.places.of(cwd);
  for (const { provider, id } of said) {
    const conversations = kept.conversations(provider);
    if (id !== null && conversations !== undefined) {
      yield* conversationFiles(conversations, place, { provider, id });
    }
  }
}

/** The files of conversation `id` of `provider` in `place`, as pieces. */
async function* conversationFiles(
  conversations: Conversations,
  place: Place,
  { provider, id }: { readonly provider: string; readonly id: string },
): AsyncGenerator<Handed, void, undefined> {
  const folder = await conversations.folder(place);
  for (const path of await conversations.files(place, id)) {
    yield* pieces(place, join(folder, path), (offset, data) => ({
      kind: "conversation",
      provider,
      id,
      path,
      offset,
      data,
    }));
  }
}

/**
 * The file at `path` in `place` as pieces, each made by `piece` of its bytes from an offset: one
 * at least.
 */
async function* pieces(
  place: Place,
  path: string,
  piece: (offset: number, data: string) => Handed,
): AsyncGenerator<Handed, void, undefined> {
  let offset = 0;
  for (;;) {
    const read = await place.readAt(path, offset);
    yield piece(offset, read.data);
    if (read.end) {
      return;
    }
    offset += Buffer.byteLength(read.data, "base64");
  }
}

/** Rows of a thread, gathered into a piece. */
interface Batch {
  readonly runs: Run[];
  readonly items: Item[];
  readonly requests: Request[];
}

/** A row of a thread as stored, by the table it's in. */
type Row =
  | { readonly table: "runs"; readonly stored: Stored<Run> }
  | { readonly table: "items"; readonly stored: Stored<Item> }
  | { readonly table: "requests"; readonly stored: Stored<Request> };

/**
 * Thread `id`'s rows as pieces of `ATTACHMENT_PIECE_BYTES` as stored at most, each piece a row
 * at least: its runs, then its items, then its requests, each by id.
 */
function* rows(store: Store, id: ThreadId): Generator<Handed, void, undefined> {
  let batch = empty();
  let bytes = 0;
  for (const row of tables(store, id)) {
    if (bytes > 0 && bytes + row.stored.bytes > ATTACHMENT_PIECE_BYTES) {
      yield { kind: "rows", threadId: id, ...batch };
      batch = empty();
      bytes = 0;
    }
    add(batch, row);
    bytes += row.stored.bytes;
  }
  if (bytes > 0) {
    yield { kind: "rows", threadId: id, ...batch };
  }
}

function* tables(store: Store, id: ThreadId): Generator<Row, void, undefined> {
  for (const stored of paged((after) => store.runsAfter(id, after, PAGE))) {
    yield { table: "runs", stored };
  }
  for (const stored of paged((after) => store.itemsAfter(id, after, PAGE))) {
    yield { table: "items", stored };
  }
  for (const stored of paged((after) => store.requestsAfter(id, after, PAGE))) {
    yield { table: "requests", stored };
  }
}

/** Every row `page` reads, a page at a time, each after the last of the page before. */
function* paged<T extends { readonly id: string }>(
  page: (after: string | null) => Stored<T>[],
): Generator<Stored<T>, void, undefined> {
  let after: string | null = null;
  for (;;) {
    const read = page(after);
    yield* read;
    const last = read.at(-1);
    if (last === undefined || read.length < PAGE) {
      return;
    }
    after = last.row.id;
  }
}

function empty(): Batch {
  return { runs: [], items: [], requests: [] };
}

function add(batch: Batch, row: Row): void {
  switch (row.table) {
    case "runs": {
      batch.runs.push(row.stored.row);
      break;
    }
    case "items": {
      batch.items.push(row.stored.row);
      break;
    }
    case "requests": {
      batch.requests.push(row.stored.row);
      break;
    }
  }
}
