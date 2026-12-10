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
});
