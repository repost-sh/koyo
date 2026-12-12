import { describe, expect, test } from "bun:test";

import { type Appearance, colorTheme, PALETTES } from "../src/themes";

describe("colorTheme", () => {
  test("gives the editor the palette's card made opaque", () => {
    expect(PALETTES.dark.card).toBe("#1a1a1a99");
    expect(colorTheme("dark").colors["editor.background"]).toBe("#1a1a1a");
    expect(PALETTES.light.card).toBe("#ffffffa6");
    expect(colorTheme("light").colors["editor.background"]).toBe("#ffffff");
  });

  test("lays the palette's translucent colours over that background", () => {
    expect(PALETTES.dark.text).toBe("#ffffffe6");
    expect(colorTheme("dark").colors["editor.foreground"]).toBe("#e9e9e9");
  });

  test("draws code in the colour Koyo's highlighter gives its TextMate scope", () => {
    const keyword = colorTheme("dark").tokenColors.find((rule) => rule.scope.includes("keyword"));
    expect(keyword?.settings.foreground).toBe(PALETTES.dark.code.keyword.slice(0, 7));
    const comment = colorTheme("light").tokenColors.find((rule) => rule.scope.includes("comment"));
    expect(comment?.settings.foreground).toBe("#8c8c8c");
  });

  test("spells every colour #rrggbb or #rrggbbaa", () => {
    const appearances: Appearance[] = ["dark", "light"];
    for (const appearance of appearances) {
      for (const colour of Object.values(colorTheme(appearance).colors)) {
        expect(colour).toMatch(/^#[\da-f]{6}([\da-f]{2})?$/);
      }
    }
  });
});
