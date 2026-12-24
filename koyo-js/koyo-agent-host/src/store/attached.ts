import type { Database } from "bun:sqlite";
import { z } from "zod";

import type { ThreadId } from "../protocol/ids";
import { Attachment } from "../protocol/model";

/** Whether an item is a tool's or an answer's that has pictures, as the index of those has it. */
const PICTURED = "json_array_length(data, '$.payload.images') > 0";

/** Indexes the items that have pictures, few among all of them, so theirs are found by it. */
export const PICTURED_INDEX =
  `CREATE INDEX items_pictured ON items (thread_id) WHERE ${PICTURED};`;

/**
 * Every file a thread names in the attachments folder: a message's, where its run started or as
 * an item when it joined one, and the pictures its tools gave back and its answers show.
 */
export const ATTACHED = `
  SELECT thread_id, json_extract(attached.value, '$.file') AS file
    FROM runs, json_each(runs.data, '$.prompt.attachments') AS attached
  UNION
  SELECT thread_id, json_extract(attached.value, '$.file') AS file
    FROM items, json_each(items.data, '$.payload.attachments') AS attached
    WHERE items.message_id IS NOT NULL
  UNION
  SELECT thread_id, json_extract(attached.value, '$.file') AS file
    FROM (SELECT thread_id, data FROM items WHERE ${PICTURED}) AS pictured,
      json_each(pictured.data, '$.payload.images') AS attached`;

/**
 * The pictures of thread `?1`, in its timeline's order: what its messages attached, its tools gave
 * back and its answers show, of the turns not gone back past, then those of the messages that wait
 * their turn.
 */
const PICTURES = `
  SELECT value FROM (
    SELECT 0 AS waits, items.ordinal AS place, '' AS run, file.key AS at, file.value AS value
      FROM items JOIN runs ON runs.id = items.run_id,
        json_each(items.data, '$.payload.attachments') AS file
      WHERE items.thread_id = ?1 AND items.message_id IS NOT NULL AND runs.status != 'removed'
    UNION ALL
    SELECT 0, pictured.ordinal, '', file.key, file.value
      FROM (SELECT run_id, ordinal, data FROM items WHERE thread_id = ?1 AND ${PICTURED})
        AS pictured JOIN runs ON runs.id = pictured.run_id,
        json_each(pictured.data, '$.payload.images') AS file
      WHERE runs.status != 'removed'
    UNION ALL
    SELECT 1, 0, runs.id, file.key, file.value
      FROM runs, json_each(runs.data, '$.prompt.attachments') AS file
      WHERE runs.thread_id = ?1 AND runs.status = 'queued'
  )
  WHERE json_extract(value, '$.mime') LIKE 'image/%'
  ORDER BY waits, place, run, at`;

const ValueRow = z.object({ value: z.string() });

/**
 * Every picture of thread `id` in `db`, in its timeline's order: one that a later message attaches
 * again, to say more of it, where it first was.
 */
export function picturesOf(db: Database, id: ThreadId): Attachment[] {
  const pictures = new Map<string, Attachment>();
  for (const row of db.query(PICTURES).all(id)) {
    const json: unknown = JSON.parse(ValueRow.parse(row).value);
    const picture = Attachment.parse(json);
    if (!pictures.has(picture.file)) {
      pictures.set(picture.file, picture);
    }
  }
  return [...pictures.values()];
}
