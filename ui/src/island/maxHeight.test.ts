import { describe, expect, it } from "vitest";
import { applyIslandMaxHeight, islandMaxHeight, MAX_HEIGHT_VAR } from "./maxHeight";

describe("islandMaxHeight", () => {
  it("is_sixty_percent_of_the_screen_not_of_the_window", () => {
    expect(islandMaxHeight(1000)).toBe(600);
    expect(islandMaxHeight(1041)).toBe(624);
  });

  it("is_unknown_for_a_screen_with_no_height", () => {
    expect(islandMaxHeight(0)).toBeNull();
    expect(islandMaxHeight(Number.NaN)).toBeNull();
  });

  it("sets_the_css_variable_from_the_screen", () => {
    const root = document.createElement("main");
    applyIslandMaxHeight(root, { availHeight: 1000 });
    expect(root.style.getPropertyValue(MAX_HEIGHT_VAR)).toBe("600px");
  });

  it("leaves_the_css_fallback_when_the_screen_height_is_unknown", () => {
    const root = document.createElement("main");
    applyIslandMaxHeight(root, { availHeight: 0 });
    expect(root.style.getPropertyValue(MAX_HEIGHT_VAR)).toBe("");
  });
});
