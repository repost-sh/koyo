import type { Database } from "bun:sqlite";

import { PICTURED_INDEX } from "./attached";
import { placeCliChats } from "./cli-folders";

/** A step that brings the store's schema, and what it holds, one version on. */
export type Migration = (db: Database) => void;

/** The step that runs `text`. */
function sql(text: string): Migration {
  return (db) => {
    db.run(text);
  };
}

/**
 * Keeps the folder each CLI chat's CLI last started in, which a worktree's chats are moved by,
 * and gives the chats kept before it the folders their agents' files say.
 */
function cliChatFolders(db: Database): void {
  db.run(`
  ALTER TABLE cli_chats ADD COLUMN cwd TEXT;
  CREATE INDEX cli_chats_by_cwd ON cli_chats (cwd);
  `);
  placeCliChats(db);
}

/**
 * When each message and answer kept before items had a time was said, as far as its run tells: the
 * message that started a run, and the answer that ended it.
 */
const SAID_AT = `
  UPDATE items SET data = json_set(data, '$.at', runs_at.at) FROM (
    SELECT id, json_extract(data, '$.requestedAt') AS at FROM runs
  ) AS runs_at
  WHERE runs_at.id = items.run_id
    AND items.message_id IS NOT NULL
    AND json_extract(items.data, '$.payload.delivered') = 'turn';

  UPDATE items SET data = json_set(data, '$.at', ended.at) FROM (
    SELECT items.thread_id, items.run_id, MAX(items.ordinal) AS ordinal,
      json_extract(runs.data, '$.endedAt') AS at
    FROM items JOIN runs ON runs.id = items.run_id
    WHERE json_extract(items.data, '$.kind') = 'assistant_text'
    GROUP BY items.thread_id, items.run_id
  ) AS ended
  WHERE ended.at IS NOT NULL AND ended.thread_id = items.thread_id
    AND ended.run_id = items.run_id AND ended.ordinal = items.ordinal;
`;

export const MIGRATIONS: readonly Migration[] = [
  sql(`
  CREATE TABLE threads (
    id TEXT PRIMARY KEY,
    cwd TEXT NOT NULL,
    head INTEGER NOT NULL,
    updated_at TEXT NOT NULL,
    data TEXT NOT NULL
  ) STRICT;
  CREATE INDEX threads_by_cwd ON threads (cwd, updated_at);

  CREATE TABLE runs (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    status TEXT NOT NULL,
    message_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    data TEXT NOT NULL
  ) STRICT;
  CREATE INDEX runs_by_order ON runs (thread_id, id);
  CREATE INDEX runs_by_message ON runs (thread_id, message_id);
  CREATE INDEX runs_by_change ON runs (thread_id, seq);
  CREATE INDEX runs_unsettled ON runs (status) WHERE status IN
    ('queued', 'starting', 'running', 'stopping');

  CREATE TABLE items (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    message_id TEXT,
    seq INTEGER NOT NULL,
    data TEXT NOT NULL
  ) STRICT;
  CREATE INDEX items_by_run ON items (thread_id, run_id, ordinal);
  CREATE INDEX items_by_message ON items (thread_id, message_id) WHERE message_id IS NOT NULL;
  CREATE INDEX items_by_change ON items (thread_id, seq);

  CREATE TABLE requests (
    id TEXT PRIMARY KEY,
    thread_id TEXT NOT NULL REFERENCES threads (id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    status TEXT NOT NULL,
    seq INTEGER NOT NULL,
    data TEXT NOT NULL
  ) STRICT;
  CREATE INDEX requests_pending ON requests (thread_id) WHERE status = 'pending';
  CREATE INDEX requests_by_run ON requests (thread_id, run_id);
  CREATE INDEX requests_by_change ON requests (thread_id, seq);
  `),
  sql(`
  CREATE INDEX threads_by_parent ON threads (json_extract(data, '$.parent.threadId'))
    WHERE json_extract(data, '$.parent.threadId') IS NOT NULL;
  `),
  sql(`
  CREATE INDEX items_by_ordinal ON items (thread_id, ordinal);
  `),
  sql(`
  CREATE TABLE config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    data TEXT NOT NULL
  ) STRICT;

  CREATE TABLE cli_chats (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    conversation TEXT
  ) STRICT;
  `),
  cliChatFolders,
  sql(`
  CREATE TABLE move_holds (
    cwd TEXT PRIMARY KEY,
    move TEXT NOT NULL,
    held INTEGER NOT NULL
  ) STRICT;
  `),
  sql(PICTURED_INDEX),
  sql(SAID_AT),
];
