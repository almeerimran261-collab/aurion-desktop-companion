import { describe, expect, it } from "vitest";
import { parseNumbers } from "./input";

describe("parseNumbers", () => {
  it("accepts commas and spaces", () => {
    expect(parseNumbers("5, 2 9,1", 2, 20)).toEqual({ ok: true, values: [5, 2, 9, 1] });
  });

  it("accepts the edges of the limits", () => {
    expect(parseNumbers(" 0,999 ", 2, 20)).toEqual({ ok: true, values: [0, 999] });
    expect(parseNumbers(Array(20).fill("7").join(" "), 2, 20).ok).toBe(true);
  });

  it.each(["", "5", Array(21).fill("1").join(","), "1 -1", "1 1000", "1 2.5", "1 a", "1 1e2"])(
    "rejects %j with a sentence naming the limits",
    (text) => {
      const parsed = parseNumbers(text, 2, 20);
      expect(parsed).toEqual({ ok: false, error: "Type 2 to 20 whole numbers from 0 to 999." });
    },
  );

  it("names a single number when only one is allowed", () => {
    expect(parseNumbers("1 2", 1, 1)).toEqual({ ok: false, error: "Type 1 whole number from 0 to 999." });
  });
});
