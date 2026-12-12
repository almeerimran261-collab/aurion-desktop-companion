import { describe, expect, it } from "vitest";
import { listSteps, type ListNode, type ListOp } from "./list";

const nodes: ListNode[] = Object.freeze([
  Object.freeze({ id: 1, value: 10 }),
  Object.freeze({ id: 2, value: 20 }),
  Object.freeze({ id: 3, value: 30 }),
]) as ListNode[];

const values = (list: ListNode[]) => list.map((n) => n.value);
const last = <T>(items: T[]) => items[items.length - 1];

describe("results", () => {
  it.each<[ListOp, number[]]>([
    [{ op: "insertFront", value: 5 }, [5, 10, 20, 30]],
    [{ op: "insertEnd", value: 5 }, [10, 20, 30, 5]],
    [{ op: "insertAt", position: 0, value: 5 }, [5, 10, 20, 30]],
    [{ op: "insertAt", position: 2, value: 5 }, [10, 20, 5, 30]],
    [{ op: "insertAt", position: 3, value: 5 }, [10, 20, 30, 5]],
    [{ op: "deleteAt", position: 0 }, [20, 30]],
    [{ op: "deleteAt", position: 2 }, [10, 20]],
    [{ op: "search", value: 20 }, [10, 20, 30]],
  ])("%j", (op, expected) => {
    const { steps, result } = listSteps(nodes, op);
    expect(values(result)).toEqual(expected);
    expect(values(last(steps).nodes)).toEqual(expected);
    expect(last(steps).detached).toBeNull();
    expect(new Set(result.map((n) => n.id)).size).toBe(result.length);
    expect(values(nodes)).toEqual([10, 20, 30]);
    expect(listSteps(nodes, op)).toEqual({ steps, result });
  });

  it("works on an empty list", () => {
    for (const op of [
      { op: "insertFront", value: 5 },
      { op: "insertEnd", value: 5 },
      { op: "insertAt", position: 0, value: 5 },
    ] as ListOp[]) {
      expect(listSteps([], op).result).toEqual([{ id: 1, value: 5 }]);
    }
  });
});

describe("steps", () => {
  it("visits ids in order, one step each", () => {
    const visited = listSteps(nodes, { op: "deleteAt", position: 2 })
      .steps.filter((s) => s.detached === null && s.current !== null)
      .map((s) => s.current);
    expect(visited).toEqual([1, 2, 3]);
  });

  it.each<ListOp>([
    { op: "insertFront", value: 5 },
    { op: "insertEnd", value: 5 },
    { op: "insertAt", position: 2, value: 5 },
  ])("shows the new node detached before linking it: %j", (op) => {
    const { steps, result } = listSteps(nodes, op);
    const added = { id: 4, value: 5 };
    expect(steps[0]).toMatchObject({ detached: added, nodes });
    expect(steps.slice(0, -1).every((s) => s.detached?.id === 4)).toBe(true);
    expect(result).toContainEqual(added);
  });

  it("shows the removed node detached", () => {
    const { steps } = listSteps(nodes, { op: "deleteAt", position: 1 });
    const unlinked = steps.find((s) => s.detached !== null);
    expect(unlinked?.detached).toEqual({ id: 2, value: 20 });
    expect(values(unlinked!.nodes)).toEqual([10, 30]);
  });

  it("says where a value was found", () => {
    const { steps } = listSteps(nodes, { op: "search", value: 20 });
    expect(last(steps)).toMatchObject({ current: 2, message: "Found 20 at position 1." });
    expect(steps.some((s) => s.current === 3)).toBe(false);
  });

  it("says when a value is not there", () => {
    const { steps } = listSteps(nodes, { op: "search", value: 99 });
    expect(steps.map((s) => s.current)).toEqual([1, 2, 3, null]);
    expect(last(steps).message).toBe("99 is not in the list.");
  });
});

describe("requests that change nothing", () => {
  const full = Array.from({ length: 12 }, (_, i) => ({ id: i + 1, value: i }));

  it.each<[string, ListNode[], ListOp]>([
    ["delete on empty", [], { op: "deleteAt", position: 0 }],
    ["search on empty", [], { op: "search", value: 1 }],
    ["delete past the end", nodes, { op: "deleteAt", position: 3 }],
    ["insert past the end", nodes, { op: "insertAt", position: 4, value: 1 }],
    ["negative position", nodes, { op: "deleteAt", position: -1 }],
    ["fractional position", nodes, { op: "insertAt", position: 1.5, value: 1 }],
    ["value too big", nodes, { op: "insertEnd", value: 1000 }],
    ["front insert when full", full, { op: "insertFront", value: 1 }],
    ["end insert when full", full, { op: "insertEnd", value: 1 }],
    ["position insert when full", full, { op: "insertAt", position: 2, value: 1 }],
  ])("%s", (_name, input, op) => {
    const { steps, result } = listSteps(input, op);
    expect(result).toEqual(input);
    expect(steps).toHaveLength(1);
    expect(steps[0]).toMatchObject({ nodes: input, detached: null, current: null });
    expect(steps[0].message).toMatch(/\.$/);
  });
});
