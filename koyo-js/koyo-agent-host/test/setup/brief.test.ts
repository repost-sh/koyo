import { describe, expect, test } from "bun:test";

import { ENVIRONMENT_BRIEF, NIXPKGS_BRANCH } from "../../src/setup/brief";

describe("the environment setup's brief", () => {
  test("pins the flake's one input to Koyo's nixpkgs, the newest stable release", () => {
    expect(NIXPKGS_BRANCH).toBe("nixos-26.11");
    expect(ENVIRONMENT_BRIEF)
      .toContain("exactly `github:NixOS/nixpkgs/nixos-26.11` as its only input");
  });

  test("runs services from compose with Docker, never from nixpkgs, proven as Koyo runs them",
    () => {
      expect(ENVIRONMENT_BRIEF).toContain("Docker and Compose are installed and running.");
      expect(ENVIRONMENT_BRIEF).not.toContain("Docker isn't");
      expect(ENVIRONMENT_BRIEF).toContain("Services come from there, never from nixpkgs.");
      expect(ENVIRONMENT_BRIEF)
        .toContain("`bash -lc 'docker compose -f <each file> up --detach --wait'`");
      expect(ENVIRONMENT_BRIEF)
        .toContain("Leave out a key with nothing to do: no `true`, no comments.");
    });

  test("puts long-running processes in `processes`, never in `start`, and proves each answers",
    () => {
      expect(ENVIRONMENT_BRIEF)
        .toContain("with the keys `services`, `install`, `start` and `processes`, and no others");
      expect(ENVIRONMENT_BRIEF)
        .toContain("Never start a long-running process in `start`, in the background or not");
      expect(ENVIRONMENT_BRIEF).toContain("`web: npm run dev`");
      expect(ENVIRONMENT_BRIEF).toContain("in a terminal of its own named after it");
      expect(ENVIRONMENT_BRIEF).toContain("Show that each process answers");
    });
});
