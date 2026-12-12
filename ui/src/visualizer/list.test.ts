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
    expect(listSteps(nodes, op)).toMatchObject({ steps, result });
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

describe("sentences", () => {
  const trace = (op: ListOp) => listSteps(nodes, op).steps.map((s) => [s.current, s.message]);

  it("walks to the node before the new one in insertAt", () => {
    expect(trace({ op: "insertAt", position: 2, value: 5 })).toEqual([
      [null, "Make a new node with value 5."],
      [1, "Position 0 holds 10. Move to the next node."],
      [2, "Position 1 holds 20. The new node goes after it."],
      [4, "Point the new node to the next node. Then point the node before it to the new node."],
    ]);
  });

  it("walks to the last node in insertEnd", () => {
    expect(trace({ op: "insertEnd", value: 5 })).toEqual([
      [null, "Make a new node with value 5."],
      [1, "Position 0 holds 10. Move to the next node."],
      [2, "Position 1 holds 20. Move to the next node."],
      [3, "Position 2 holds 30. The new node goes after it."],
      [4, "Point the last node to the new node."],
    ]);
  });

  it("says how a node is linked at the front", () => {
    expect(last(trace({ op: "insertFront", value: 5 }))[1]).toBe(
      "Point the new node to the old head. The new node is now the head.",
    );
  });

  const unlinked = (list: ListNode[], position: number) =>
    listSteps(list, { op: "deleteAt", position }).steps.find((s) => s.detached !== null)?.message;

  it.each([
    [0, "Move the head to the next node. The old head is no longer linked."],
    [1, "Point the node before it past this node."],
    [2, "Cut the link to this node. The node before it is now the last node."],
  ])("says how position %i is unlinked", (position, message) => {
    expect(unlinked(nodes, position)).toBe(message);
  });

  it("says the list is empty after deleting the only node", () => {
    expect(unlinked([{ id: 1, value: 10 }], 0)).toBe("Remove the only node. The list is now empty.");
  });
});

describe("ids across operations", () => {
  it("does not reuse the id of a deleted node", () => {
    const added = listSteps(nodes, { op: "insertEnd", value: 40 });
    expect(added.nextId).toBe(5);
    const deleted = listSteps(added.result, { op: "deleteAt", position: 3 }, added.nextId);
    expect(deleted.nextId).toBe(5);
    const again = listSteps(deleted.result, { op: "insertEnd", value: 50 }, deleted.nextId);
    expect(last(again.result)).toEqual({ id: 5, value: 50 });
    expect(again.nextId).toBe(6);
  });

  it("never gives an id that is already in the list", () => {
    expect(last(listSteps(nodes, { op: "insertEnd", value: 40 }, 1).result).id).toBe(4);
  });

  it("keeps the next id when nothing changes", () => {
    expect(listSteps(nodes, { op: "deleteAt", position: 9 }, 8).nextId).toBe(8);
  });
});
