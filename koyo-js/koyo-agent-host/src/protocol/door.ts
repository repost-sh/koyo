import { z } from "zod";

import { CliChatId } from "./ids";
import { ProviderId } from "./model";
import { PipeChat } from "./pipes";

/** The protocol's number (docs/remote.md 5.5): a client and a door work together if it's one. */
const Protocol = z.int().nonnegative();
/** A release of Koyo, as `0.2.0`. */
const Release = z.string().min(1);

/**
 * What a container's processes ask of the host on its door, one JSON object a line
 * (`protocol/wire.ts`): a hello, its CLI chats' reports, and pipes for its chats. The host's own
 * sockets speak `koyo.chat.v1` (`rpc/`); a door goes to the gateway, speaking it too, in part D.
 */
export const methods = {
  /**
   * Always answered. A client whose protocol differs is then told which side is behind and the
   * release it needs.
   */
  "hello": {
    params: z.object({
      client: z.object({ kind: z.string().min(1) }),
      protocol: Protocol,
      /** The release the client came with. */
      release: Release,
    }),
    result: z.object({
      protocol: Protocol,
      release: Release,
      version: z.int().positive(),
      pid: z.int().positive(),
      busy: z.boolean(),
    }),
  },
  /**
   * What the CLI of chat `chat` said of itself, passed on by `koyo cli-chat report` as it came:
   * the name of the hook or command that ran, and what the CLI gave it. `output` is what the
   * reporter prints for the CLI to read.
   */
  "cli.report": {
    params: z.object({
      provider: ProviderId,
      chat: CliChatId,
      event: z.string().min(1),
      payload: z.json(),
    }),
    result: z.object({ output: z.string() }),
  },
  /**
   * Makes the connection a pipe to the terminal daemon, held by the daemon to the container's
   * worktree: after the answer, the bytes either way are the daemon's own protocol, until either
   * end closes. A new one for the chat ends the one before; one the daemon can't be reached for
   * is refused, and ends the connection, as what came after it was the daemon's.
   */
  "pipe.terminals": { params: PipeChat, result: z.object({}) },
  /**
   * Refused, `app_not_running`, ending the connection: no Mac can act for a chat on a container's
   * door until the gateway keeps the doors (part D).
   */
  "pipe.window": { params: PipeChat, result: z.object({}) },
} satisfies Record<string, { params: z.ZodType; result: z.ZodType }>;

export type Method = keyof typeof methods;
export type Params<M extends Method> = z.infer<(typeof methods)[M]["params"]>;
export type Result<M extends Method> = z.infer<(typeof methods)[M]["result"]>;
