import type { Place } from "./place";

/** A piece of a file of a place's: its bytes from `offset`, base64. */
export interface FilePiece {
  readonly offset: number;
  readonly data: string;
}

/** The file at `path` in `place` in pieces, read as they're asked for: one at least. */
export async function* pieces(
  place: Place,
  path: string,
): AsyncGenerator<FilePiece, void, undefined> {
  let offset = 0;
  for (;;) {
    const { data, end } = await place.readAt(path, offset);
    yield { offset, data };
    if (end) {
      return;
    }
    offset += Buffer.byteLength(data, "base64");
  }
}
