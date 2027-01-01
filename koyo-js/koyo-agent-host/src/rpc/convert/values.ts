import { fromJson, type JsonValue, toJson } from "@bufbuild/protobuf";
import { type Value, ValueSchema } from "@bufbuild/protobuf/wkt";
import type { z } from "zod";

import { HostError } from "../../protocol/errors";

/** Any JSON value, as a tool's input or a CLI's report carries it, on the wire. */
export function json(value: JsonValue): Value {
  return fromJson(ValueSchema, value);
}

/** What `value` says, as JSON; none is `null`. */
export function readJson(value: Value | undefined): JsonValue {
  return value === undefined ? null : toJson(ValueSchema, value);
}

/** Bytes the host keeps as base64, as the wire carries them. */
export function bytes(text: string): Uint8Array {
  return Buffer.from(text, "base64");
}

/** Bytes from the wire, as the host keeps them: base64. */
export function base64(data: Uint8Array): string {
  return Buffer.from(data).toString("base64");
}

/** `text` as the id `schema` makes, which it must be; else a bad request saying `what`. */
export function id<S extends z.ZodType>(schema: S, text: string, what: string): z.output<S> {
  const parsed = schema.safeParse(text);
  if (!parsed.success) {
    throw new HostError("bad_request", `${what} isn't an id: ${text}`);
  }
  return parsed.data;
}

/** The message `field`, which the wire must carry; else a bad request saying `what`. */
export function given<T>(field: T | undefined, what: string): T {
  if (field === undefined) {
    throw new HostError("bad_request", `${what} is missing.`);
  }
  return field;
}

/** An optional field as the host keeps it: `null` when left out. */
export function orNull<T>(field: T | undefined): T | null {
  return field ?? null;
}

/** A value the host keeps or `null`, as an optional field of the wire: left out for `null`. */
export function orNone<T>(value: T | null): T | undefined {
  return value ?? undefined;
}

/** A count the wire carries, as the host keeps it; none is `null`. */
export function countOrNull(count: bigint | undefined): number | null {
  return count === undefined ? null : Number(count);
}

/** A count the host keeps or `null`, as an optional `bigint` on the wire: left out for `null`. */
export function countOrNone(value: number | null): bigint | undefined {
  return value === null ? undefined : BigInt(value);
}
