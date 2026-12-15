import { fromBinary, toBinary } from "@bufbuild/protobuf";

import { HandedSchema } from "../../src/gen/koyo/chat/v1/moves_pb";
import type { Handed } from "../../src/protocol/moves";
import { readHanded, wireHanded } from "../../src/rpc/convert/moves";

/** `piece` as another host takes it in: written to the wire's bytes, and read back. */
export function overTheWire(piece: Handed): Handed {
  return readHanded(fromBinary(HandedSchema, toBinary(HandedSchema, wireHanded(piece))));
}
