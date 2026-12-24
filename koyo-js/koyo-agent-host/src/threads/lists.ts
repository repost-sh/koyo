import type { Said } from "../store/store";
import { opening } from "./records";

/** `list` with `rows` in place of the rows of the same ids, kept where `keep` says so. */
export function kept<Row extends { readonly id: string }>(
  list: readonly Row[],
  rows: readonly Row[],
  keep: (row: Row) => boolean,
): readonly Row[] {
  if (rows.length === 0) {
    return list;
  }
  const changed = new Set(rows.map((row) => row.id));
  const rest = list.filter((row) => !changed.has(row.id));
  return [...rest, ...rows.filter(keep)].toSorted(byId);
}

/** Ids are UUIDv7, so their order is the order they were made in. */
function byId(a: { readonly id: string }, b: { readonly id: string }): number {
  if (a.id === b.id) {
    return 0;
  }
  return a.id < b.id ? -1 : 1;
}

/** What was said last, as a thread's state keeps it: where, and as lists show it. */
export function spoken(said: Said | null): { ordinal: number; opening: string | null } | null {
  return said === null ? null : { ordinal: said.ordinal, opening: opening(said.text) };
}
