import { describe, expect, it } from "vitest";
import { sortSteps, type SortMethod, type SortStep } from "./sorting";

const methods: SortMethod[] = ["bubble", "selection", "insertion"];
const inputs = [
  [5, 2, 9, 1],
  [1, 2, 3],
  [3, 2, 1],
  [2, 2, 1],
  [4, 4, 4],
  [999, 0],
  [7, 3, 7, 1, 3, 0, 999, 12, 5, 5],
];

/** Positions whose value differs between two steps. */
function changed(a: SortStep, b: SortStep): number[] {
  return a.values.flatMap((value, i) => (value === b.values[i] ? [] : [i]));
}

describe.each(methods)("%s sort", (method) => {
  it.each(inputs.map((input) => [input]))("sorts %j one swap at a time", (input) => {
    const original = [...input];
    const steps = sortSteps(method, input);
    const expected = [...original].sort((a, b) => a - b);

    expect(input).toEqual(original);
    expect(steps[0]).toMatchObject({ kind: "start", values: original, active: [] });
    const last = steps[steps.length - 1];
    expect(last).toMatchObject({ kind: "done", values: expected, active: [] });
    expect(last.sorted).toEqual(original.map((_, i) => i));

    for (let i = 1; i < steps.length; i++) {
      const diff = changed(steps[i - 1], steps[i]);
      if (steps[i].kind === "swap") {
        const [x, y] = steps[i].active;
        expect(diff).toEqual([x, y]);
        expect(steps[i].values[x]).toBe(steps[i - 1].values[y]);
        expect(steps[i].values[y]).toBe(steps[i - 1].values[x]);
      } else {
        expect(diff).toEqual([]);
      }
      expect(steps[i].message).not.toBe("");
    }
    // A position marked sorted already holds its final value.
    for (const step of steps) {
      for (const i of step.sorted) expect(step.values[i]).toBe(expected[i]);
    }
  });

  it("gives equal steps for the same input", () => {
    expect(sortSteps(method, [5, 2, 9, 1])).toEqual(sortSteps(method, [5, 2, 9, 1]));
  });

  it("does not swap sorted or equal values", () => {
    for (const input of [[1, 2, 3], [4, 4, 4]]) {
      expect(sortSteps(method, input).filter((s) => s.kind === "swap")).toEqual([]);
    }
  });
});

describe("step details", () => {
  it("compares then swaps in bubble sort", () => {
    const steps = sortSteps("bubble", [5, 2]);
    expect(steps.map((s) => s.kind)).toEqual(["start", "compare", "swap", "done"]);
    expect(steps[1]).toMatchObject({ active: [0, 1], message: "Is 5 bigger than 2? Yes." });
    expect(steps[2]).toMatchObject({ active: [0, 1], message: "Swap 5 and 2." });
  });

  it("stops bubble sort after a pass with no swaps", () => {
    expect(sortSteps("bubble", [1, 2, 3, 4]).filter((s) => s.kind === "compare")).toHaveLength(3);
  });
});

describe("full traces on [3, 2, 1]", () => {
  const trace = (method: SortMethod) => sortSteps(method, [3, 2, 1]).map((s) => [s.kind, s.active]);

  it("selection sort", () => {
    expect(trace("selection")).toEqual([
      ["start", []],
      ["compare", [0, 1]],
      ["compare", [1, 2]],
      ["swap", [0, 2]],
      ["compare", [1, 2]],
      ["done", []],
    ]);
  });

  it("insertion sort", () => {
    expect(trace("insertion")).toEqual([
      ["start", []],
      ["compare", [0, 1]],
      ["swap", [0, 1]],
      ["compare", [1, 2]],
      ["swap", [1, 2]],
      ["compare", [0, 1]],
      ["swap", [0, 1]],
      ["done", []],
    ]);
  });
});
