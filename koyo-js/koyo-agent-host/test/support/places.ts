import { CONTAINER_HOME, INCUS, Places, WORK } from "../../src/place/place";

/**
 * The places of a host whose folders are all this machine's, as every test's are: none is under
 * the work folder.
 */
export const PLACES = new Places({
  koyo: "/koyo-is-not-run-here",
  incus: INCUS,
  work: WORK,
  home: CONTAINER_HOME,
  doors: null,
  data: "/koyo-is-not-run-here",
  folder: "/koyo-is-not-run-here",
  given: () => ({ vars: {}, account: null }),
});
