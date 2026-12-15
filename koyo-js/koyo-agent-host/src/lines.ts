const NEWLINE = 0x0A;

/** What a piece of input completed: the lines, or that one grew past the bound. */
export type Lines = { readonly kind: "lines"; readonly lines: readonly string[] }
  | { readonly kind: "too_long" };

/**
 * How reading a piece went: each line it ended was read, `stopped` at one whose reader asked for
 * no more, or `too_long` at one past the bound.
 */
export type Read = "read" | "stopped" | "too_long";

export class LineReader {
  readonly #max: number;
  readonly #decoder = new TextDecoder();
  /** The start of a line whose end hasn't come yet; once stopped, the bytes past the last line. */
  #pending: Uint8Array[] = [];
  #pendingBytes = 0;

  constructor(maxLineBytes: number) {
    this.#max = maxLineBytes;
  }

  /** The lines `chunk` ends, without their newlines. */
  push(chunk: Uint8Array): Lines {
    const lines: string[] = [];
    const read = this.read(chunk, (line) => {
      lines.push(line);
      return true;
    });
    return read === "too_long" ? { kind: "too_long" } : { kind: "lines", lines };
  }

  /**
   * Hands `each` the lines `chunk` ends, without their newlines, in order, for as long as it
   * says to go on; once it says to stop, the bytes past that line are kept whole, for `rest`.
   */
  read(chunk: Uint8Array, each: (line: string) => boolean): Read {
    let start = 0;
    let end = chunk.indexOf(NEWLINE);
    while (end !== -1) {
      if (this.#pendingBytes + end - start > this.#max) {
        return "too_long";
      }
      const goOn = each(this.#take(chunk.subarray(start, end)));
      start = end + 1;
      if (!goOn) {
        this.#keep(chunk.subarray(start));
        return "stopped";
      }
      end = chunk.indexOf(NEWLINE, start);
    }
    const rest = chunk.subarray(start);
    if (this.#pendingBytes + rest.length > this.#max) {
      return "too_long";
    }
    this.#keep(rest);
    return "read";
  }

  /** The bytes kept and no line was read of, whole, which the reader then has no more of. */
  rest(): Uint8Array {
    return this.#joined(new Uint8Array(0));
  }

  #keep(bytes: Uint8Array): void {
    if (bytes.length > 0) {
      this.#pending.push(bytes.slice());
      this.#pendingBytes += bytes.length;
    }
  }

  #take(last: Uint8Array): string {
    return this.#decoder.decode(this.#pending.length === 0 ? last : this.#joined(last));
  }

  /** What's kept, then `last`, in one piece, which is then kept no more. */
  #joined(last: Uint8Array): Uint8Array {
    const line = new Uint8Array(this.#pendingBytes + last.length);
    let offset = 0;
    for (const piece of this.#pending) {
      line.set(piece, offset);
      offset += piece.length;
    }
    line.set(last, offset);
    this.#pending = [];
    this.#pendingBytes = 0;
    return line;
  }
}
