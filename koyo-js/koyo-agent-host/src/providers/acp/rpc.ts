import type { z } from "zod";

import { LineReader } from "../../lines";
import { errorMessage, log } from "../../log";
import { type ExitStatus, Group, type ProcessOptions } from "../shared/spawn";
import { type JsonRpcId, JsonRpcMessage } from "./schema";

/** The longest line either side of an ACP transport takes. */
const MAX_LINE_BYTES = 8 * 1024 * 1024;

/** How many bytes of stderr tail are retained for diagnostics. */
const STDERR_TAIL = 4096;
/** Standard JSON-RPC method-not-found error code. */
export const METHOD_NOT_FOUND = -32601;
/** Standard JSON-RPC internal error code. */
const INTERNAL_ERROR = -32603;

/** Error returned by an ACP JSON-RPC peer. */
export class RpcError extends Error {
  override readonly name = "RpcError";
  readonly code: number;
  readonly data: unknown;

  constructor(code: number, message: string, data?: unknown) {
    super(message);
    this.code = code;
    this.data = data;
  }
}

/** Raw bidirectional byte transport underneath `AcpRpc`, swappable in tests. */
export interface AcpTransport {
  readonly write: (line: string) => void;
  readonly onData: (listener: (chunk: Uint8Array) => void) => void;
  readonly onStderr: (listener: (text: string) => void) => void;
  readonly exited: Promise<ExitStatus>;
  readonly kill: () => void;
  readonly close: () => Promise<void>;
}

/** Inbound notification and server-to-client request callbacks for an ACP connection. */
export interface RpcHandlers {
  readonly onNotification?: (method: string, params: unknown) => void;
  readonly onRequest?: (
    method: string,
    params: unknown,
    signal: AbortSignal,
  ) => Promise<unknown>;
  readonly onExit?: (status: ExitStatus, stderr: string) => void;
}

interface Pending {
  readonly resolve: (value: unknown) => void;
  readonly reject: (error: Error) => void;
  readonly timer: Timer | undefined;
}

/** Wraps a `Group` subprocess as an `AcpTransport` with detached PGID lifecycle. */
export function spawnTransport(options: ProcessOptions, label: string): AcpTransport {
  const stderrListeners: ((text: string) => void)[] = [];
  const group = Group.start(options, (text) => {
    log.debug(`${label} stderr: ${text.trim()}`);
    for (const listener of stderrListeners) {
      listener(text);
    }
  }, label);
  group.stdin.on("error", () => {});
  return {
    write: (line) => {
      if (!group.stdin.destroyed && group.stdin.writable) {
        group.stdin.write(line);
      }
    },
    onData: (listener) => {
      group.stdout.on("data", (chunk: Buffer | string) => {
        const bytes = typeof chunk === "string" ? Buffer.from(chunk, "utf8") : chunk;
        listener(bytes);
      });
    },
    onStderr: (listener) => {
      stderrListeners.push(listener);
    },
    exited: group.exited,
    kill: () => {
      group.kill();
    },
    close: async () => {
      group.stdin.end();
      await group.terminate();
    },
  };
}

/** Bidirectional NDJSON JSON-RPC 2.0 client over an ACP stdio transport. */
export class AcpRpc {
  readonly #transport: AcpTransport;
  readonly #handlers: RpcHandlers;
  readonly #lines = new LineReader(MAX_LINE_BYTES);
  readonly #pending = new Map<JsonRpcId, Pending>();
  readonly #inbound = new AbortController();
  #nextId = 1;
  #stderr = "";
  #closed = false;

  constructor(transport: AcpTransport, handlers: RpcHandlers = {}) {
    this.#transport = transport;
    this.#handlers = handlers;
    transport.onStderr((text) => {
      this.#stderr += text;
      if (this.#stderr.length > STDERR_TAIL * 2) {
        this.#stderr = this.#stderr.slice(-STDERR_TAIL);
      }
    });
    transport.onData((chunk) => {
      this.#onChunk(chunk);
    });
    transport.exited.then((status) => {
      this.#onExit(status);
    }, (error: unknown) => {
      this.#onExit({ code: null, signal: null, error: new Error(errorMessage(error)) });
    });
  }

  get closed(): boolean {
    return this.#closed;
  }

  get stderrTail(): string {
    return this.#stderr.slice(-STDERR_TAIL).trim();
  }

  /** Sends a JSON-RPC request and validates its result against `schema`. */
  async request<T>(
    method: string,
    params: unknown,
    schema: z.ZodType<T>,
    timeoutMs?: number,
  ): Promise<T> {
    if (this.#closed) {
      throw new Error(`ACP connection is closed (calling ${method}).`);
    }
    const id = this.#nextId;
    this.#nextId += 1;
    const deferred = Promise.withResolvers<unknown>();
    const timer = timeoutMs === undefined
      ? undefined
      : setTimeout(() => {
          this.#pending.delete(id);
          deferred.reject(new Error(`ACP ${method} timed out after ${String(timeoutMs)} ms.`));
        }, timeoutMs);
    this.#pending.set(id, { resolve: deferred.resolve, reject: deferred.reject, timer });
    try {
      this.#send({ jsonrpc: "2.0", id, method, params });
    } catch (error) {
      clearTimeout(timer);
      this.#pending.delete(id);
      throw error;
    }
    const raw = await deferred.promise;
    const parsed = schema.safeParse(raw);
    if (!parsed.success) {
      throw new Error(`Bad ACP result for ${method}: ${parsed.error.message}`);
    }
    return parsed.data;
  }

  /** Sends a JSON-RPC notification without expecting a reply. */
  notify(method: string, params: unknown): void {
    if (!this.#closed) {
      this.#send({ jsonrpc: "2.0", method, params });
    }
  }

  /** Immediately kills the underlying process and rejects in-flight requests. */
  kill(): void {
    this.#markClosed(new Error("ACP process killed."));
    this.#transport.kill();
  }

  /** Gracefully closes stdin and terminates the underlying process group. */
  async close(): Promise<void> {
    this.#markClosed(new Error("ACP connection closed."));
    await this.#transport.close();
  }

  #send(payload: Record<string, unknown>): void {
    this.#transport.write(`${JSON.stringify(payload)}\n`);
  }

  #onChunk(chunk: Uint8Array): void {
    if (this.#closed) {
      return;
    }
    const read = this.#lines.push(chunk);
    if (read.kind === "too_long") {
      const error = new Error("ACP output line exceeded maximum length.");
      log.warn(error.message);
      this.#markClosed(error);
      this.#transport.kill();
      this.#handlers.onExit?.({ code: null, signal: null, error }, this.stderrTail);
      return;
    }
    for (const line of read.lines) {
      if (this.closed) {
        return;
      }
      const trimmed = line.trim();
      if (trimmed !== "") {
        this.#onLine(trimmed);
      }
    }
  }

  #onLine(line: string): void {
    let raw: unknown;
    try {
      raw = JSON.parse(line);
    } catch {
      log.debug(`Ignoring non-JSON line from ACP stdout: ${line.slice(0, 200)}`);
      return;
    }
    const parsed = JsonRpcMessage.safeParse(raw);
    if (!parsed.success) {
      log.debug(`Ignoring malformed JSON-RPC frame: ${parsed.error.message}`);
      return;
    }
    const msg = parsed.data;
    if (msg.method !== undefined && msg.id !== undefined) {
      this.#handleRequest(msg.id, msg.method, msg.params);
      return;
    }
    if (msg.method !== undefined) {
      this.#handlers.onNotification?.(msg.method, msg.params);
      return;
    }
    if (msg.id !== undefined) {
      this.#handleResponse(msg.id, msg.result, msg.error);
    }
  }

  #handleResponse(
    id: JsonRpcId,
    result: unknown,
    error: { readonly code: number; readonly message: string; readonly data?: unknown } | undefined,
  ): void {
    const entry = this.#pending.get(id);
    if (entry === undefined) {
      return;
    }
    this.#pending.delete(id);
    clearTimeout(entry.timer);
    if (error !== undefined) {
      entry.reject(new RpcError(error.code, error.message, error.data));
      return;
    }
    entry.resolve(result);
  }

  #handleRequest(id: JsonRpcId, method: string, params: unknown): void {
    const handler = this.#handlers.onRequest;
    if (handler === undefined) {
      this.#sendError(id, METHOD_NOT_FOUND, `Method not handled: ${method}`);
      return;
    }
    handler(method, params, this.#inbound.signal).then((result) => {
      if (!this.#closed) {
        this.#send({ jsonrpc: "2.0", id, result });
      }
    }, (error: unknown) => {
      if (!this.#closed) {
        const code = error instanceof RpcError ? error.code : INTERNAL_ERROR;
        this.#sendError(id, code, errorMessage(error));
      }
    });
  }

  #sendError(id: JsonRpcId, code: number, message: string): void {
    this.#send({ jsonrpc: "2.0", id, error: { code, message } });
  }

  #onExit(status: ExitStatus): void {
    const wasClosed = this.#closed;
    const reason = exitDescription(status, this.stderrTail);
    this.#markClosed(new Error(reason));
    if (!wasClosed) {
      this.#handlers.onExit?.(status, this.stderrTail);
    }
  }

  #markClosed(error: Error): void {
    if (this.#closed) {
      return;
    }
    this.#closed = true;
    this.#inbound.abort();
    for (const [id, entry] of this.#pending) {
      clearTimeout(entry.timer);
      this.#pending.delete(id);
      entry.reject(error);
    }
  }
}

function exitDescription(status: ExitStatus, stderr: string): string {
  const base = status.error === null
    ? `ACP process exited (${String(status.code ?? status.signal ?? "unknown")}).`
    : status.error.message;
  return stderr === "" ? base : `${base}\n${stderr}`;
}
