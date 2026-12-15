import { Code, ConnectError } from "@connectrpc/connect";

/**
 * The socket a call's connection came on, which alone decides who the call is from
 * (`callerOf`): the host's own, this machine's user's; or the one only the gateway reaches,
 * which passes calls on from the devices of the pool and the containers' doors, each naming
 * its caller.
 */
export type Origin = "here" | "forwarded";

/**
 * The metadata a forwarded call names its caller in: `device <id>`, the device's key in hex, or
 * `container <name>`. It's read only on the forwarded socket, where the gateway writes it over
 * whatever the call came with (`koyo-rs/koyo-rpc/src/caller.rs`).
 */
export const CALLER_HEADER = "koyo-caller";

/** Who a call is from. */
export type Caller =
  /** A process of this machine's user, on the host's own socket. */
  | { readonly kind: "here" }
  /** A device of the pool, whose key the gateway's TLS proved: the key in hex. */
  | { readonly kind: "device"; readonly key: string }
  /** A process in a Cloud worktree's container, by its door: the container's name. */
  | { readonly kind: "container"; readonly name: string };

const HEX = /^[0-9a-fA-F]+$/u;
const NAME = /^[0-9A-Za-z-]+$/u;

/**
 * Who a call with `headers` is from, on a connection that came on the socket `origin` names: on
 * the forwarded socket, the caller it names, which it must; else `UNAUTHENTICATED`, so a call the
 * gateway passed on is never taken for one of this machine's.
 */
export function callerOf(origin: Origin, headers: Headers): Caller {
  if (origin === "here") {
    return { kind: "here" };
  }
  const named = headers.get(CALLER_HEADER) ?? "";
  const space = named.indexOf(" ");
  const [kind, who] = space < 0 ? [named, ""] : [named.slice(0, space), named.slice(space + 1)];
  if (kind === "device" && HEX.test(who)) {
    return { kind: "device", key: who };
  }
  if (kind === "container" && NAME.test(who)) {
    return { kind: "container", name: who };
  }
  throw new ConnectError(
    `A call passed on by the gateway must name its caller in ${CALLER_HEADER}.`,
    Code.Unauthenticated,
  );
}

/** Whether `a` and `b` are the same caller. */
export function sameCaller(a: Caller, b: Caller): boolean {
  switch (a.kind) {
    case "here": {
      return b.kind === "here";
    }
    case "device": {
      return b.kind === "device" && b.key === a.key;
    }
    case "container": {
      return b.kind === "container" && b.name === a.name;
    }
  }
}
