/**
 * Whose copy of a harness this device runs (docs/hosts.md 5.2): on a host, Koyo's own alone,
 * which Koyo puts there, or doesn't where it can't keep the harness at a version, and which the
 * person installs and signs in to none of (H14); on any other device, the person's own.
 */
export type Whose = "person" | "copy";

/** What a provider says, by whose copy runs. */
export type ByWhose<T> = Readonly<Record<Whose, T>>;

/** Whose copy runs on this device, a host if `onHost`. */
export function whose(onHost: boolean): Whose {
  return onHost ? "copy" : "person";
}
