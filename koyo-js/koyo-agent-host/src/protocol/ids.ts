import type { UUID } from "node:crypto";

import { randomUUIDv7 } from "bun";
import { z } from "zod";

export const ThreadId = z.uuid().brand<"ThreadId">();
export type ThreadId = z.infer<typeof ThreadId>;

export const RunId = z.uuid().brand<"RunId">();
export type RunId = z.infer<typeof RunId>;

export const ItemId = z.uuid().brand<"ItemId">();
export type ItemId = z.infer<typeof ItemId>;

export const RequestId = z.uuid().brand<"RequestId">();
export type RequestId = z.infer<typeof RequestId>;

const AnyUUID = z.uuid();

/** An id as what a provider's API wants of a UUID, which every id here is. */
export const PlainUUID = z.custom<UUID>((id) => AnyUUID.safeParse(id).success);

/** The id a client gives a message it sends, so a repeated send is recognised. */
export const MessageId = z.uuid().brand<"MessageId">();
export type MessageId = z.infer<typeof MessageId>;

/**
 * A chat that runs in a provider's own CLI, in one of Koyo's terminals: the id the app minted
 * for it, which its terminal is stamped with.
 */
export const CliChatId = z.uuid().brand<"CliChatId">();
export type CliChatId = z.infer<typeof CliChatId>;

/** A new id of the kind `schema` describes. */
export function newId<Id extends z.ZodType>(schema: Id): z.output<Id> {
  return schema.parse(randomUUIDv7());
}
