import type { ServiceImpl } from "@connectrpc/connect";

import type * as pb from "../gen/koyo/chat/v1/moves_pb";
import type { Holder } from "../move/holds";
import type { ThreadId } from "../protocol/ids";
import { type Served, streaming } from "./calls";
import { readHanded, wireHanded } from "./convert/moves";
import { readArrival } from "./convert/thread";
import { given } from "./convert/values";
import { Feed } from "./feed";

/** What a hold's stream says: the chats it waits for, then whether it was taken. */
type Holding =
  | { readonly kind: "waiting"; readonly threads: readonly ThreadId[] }
  | { readonly kind: "held"; readonly held: boolean };

/** `koyo.chat.v1.MoveService`, as the host serves it. */
export function moveService(served: Served): ServiceImpl<typeof pb.MoveService> {
  const { threads, moves } = served.host;
  return {
    async* holdFolder({ cwd, move }, context) {
      const feed = new Feed<Holding>(streaming(served, context));
      const holder: Holder = {
        waiting: (waited) => {
          feed.push({ kind: "waiting", threads: waited });
        },
      };
      threads.holds.hold(cwd, move, holder).then((held) => {
        feed.push({ kind: "held", held });
        feed.end();
      }, (error: unknown) => {
        feed.end(error instanceof Error ? error : new Error(String(error)));
      });
      try {
        for await (const holding of feed) {
          yield holding.kind === "waiting"
            ? { kind: { case: "waiting", value: { threads: [...holding.threads] } } }
            : { kind: { case: "held", value: holding.held } };
        }
      } finally {
        threads.holds.drop(holder);
      }
    },
    releaseHold({ move }) {
      moves.release(move);
      return {};
    },
    listMoveChats({ cwd }) {
      return { chats: threads.chatsIn(cwd) };
    },
    async* handOver({ cwd, move }) {
      const holder: Holder = { waiting: () => {} };
      try {
        for (;;) {
          const piece = await moves.handOver(cwd, move, holder);
          if (piece === null) {
            return;
          }
          yield { piece: wireHanded(piece) };
        }
      } finally {
        moves.drop(holder);
      }
    },
    async takeIn({ arrival, piece }) {
      await moves.takeIn(readArrival(given(arrival, "The arrival")), readHanded(piece));
      return {};
    },
    async forgetChats({ cwd }) {
      await moves.forget(cwd);
      return {};
    },
  };
}
