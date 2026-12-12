const MAX_NODES = 12;
const MAX_VALUE = 999;

export interface ListNode {
  id: number;
  value: number;
}

export type ListOp =
  | { op: "insertFront"; value: number }
  | { op: "insertEnd"; value: number }
  | { op: "insertAt"; position: number; value: number }
  | { op: "deleteAt"; position: number }
  | { op: "search"; value: number };

export interface ListStep {
  nodes: ListNode[];
  /** A node that is not linked into the list right now. */
  detached: ListNode | null;
  /** Id of the node being looked at. */
  current: number | null;
  message: string;
}

export interface ListRun {
  steps: ListStep[];
  result: ListNode[];
}

/** One step that explains why nothing happens. */
function refuse(nodes: ListNode[], message: string): ListRun {
  return { steps: [{ nodes: [...nodes], detached: null, current: null, message }], result: [...nodes] };
}

/** Positions run from 0 to `last`. */
function isPosition(position: number, last: number): boolean {
  return Number.isInteger(position) && position >= 0 && position <= last;
}

function insert(nodes: ListNode[], position: number, value: number): ListRun {
  if (nodes.length >= MAX_NODES) {
    return refuse(nodes, `The list is full. It can hold ${MAX_NODES} nodes.`);
  }
  if (!Number.isInteger(value) || value < 0 || value > MAX_VALUE) {
    return refuse(nodes, `A value must be a whole number from 0 to ${MAX_VALUE}.`);
  }
  if (!isPosition(position, nodes.length)) {
    return refuse(nodes, `There is no position ${position}. Use 0 to ${nodes.length}.`);
  }

  const added = { id: Math.max(0, ...nodes.map((node) => node.id)) + 1, value };
  const result = [...nodes.slice(0, position), added, ...nodes.slice(position)];
  const steps: ListStep[] = [
    { nodes: [...nodes], detached: added, current: null, message: `Make a new node with value ${value}.` },
  ];

  // Walk to the node just before the new one.
  nodes.slice(0, position).forEach((node, i) => {
    const message =
      i === position - 1
        ? `Position ${i} holds ${node.value}. The new node goes after it.`
        : `Position ${i} holds ${node.value}. Move to the next node.`;
    steps.push({ nodes: [...nodes], detached: added, current: node.id, message });
  });

  let linked: string;
  if (nodes.length === 0) linked = "The list was empty, so the new node is now the head.";
  else if (position === 0) linked = "Point the new node to the old head. The new node is now the head.";
  else if (position === nodes.length) linked = "Point the last node to the new node.";
  else linked = "Point the new node to the next node. Then point the node before it to the new node.";
  steps.push({ nodes: [...result], detached: null, current: added.id, message: linked });

  return { steps, result };
}

function deleteAt(nodes: ListNode[], position: number): ListRun {
  if (nodes.length === 0) return refuse(nodes, "The list is empty, so there is nothing to delete.");
  if (!isPosition(position, nodes.length - 1)) {
    return refuse(nodes, `There is no position ${position}. Use 0 to ${nodes.length - 1}.`);
  }

  const removed = nodes[position];
  const result = nodes.filter((_, i) => i !== position);
  const steps: ListStep[] = nodes.slice(0, position + 1).map((node, i) => ({
    nodes: [...nodes],
    detached: null,
    current: node.id,
    message:
      i === position
        ? `Position ${i} holds ${node.value}. This is the node to delete.`
        : `Position ${i} holds ${node.value}. Move to the next node.`,
  }));

  const unlinked =
    position === 0
      ? "Move the head to the next node. The old head is no longer linked."
      : "Point the node before it past this node.";
  steps.push({ nodes: [...result], detached: removed, current: null, message: unlinked });
  steps.push({
    nodes: [...result],
    detached: null,
    current: null,
    message: `The node with value ${removed.value} is deleted.`,
  });

  return { steps, result };
}

function search(nodes: ListNode[], value: number): ListRun {
  if (nodes.length === 0) return refuse(nodes, "The list is empty, so there is nothing to find.");

  const steps: ListStep[] = [];
  const look = (current: number | null, message: string) =>
    steps.push({ nodes: [...nodes], detached: null, current, message });

  for (const [i, node] of nodes.entries()) {
    if (node.value === value) {
      look(node.id, `Position ${i} holds ${node.value}. This is the value we want.`);
      look(node.id, `Found ${value} at position ${i}.`);
      return { steps, result: [...nodes] };
    }
    look(node.id, `Position ${i} holds ${node.value}. It is not ${value}.`);
  }
  look(null, `${value} is not in the list.`);
  return { steps, result: [...nodes] };
}

/** The steps for one operation, and the list after it. Positions start at 0. */
export function listSteps(nodes: ListNode[], op: ListOp): ListRun {
  switch (op.op) {
    case "insertFront":
      return insert(nodes, 0, op.value);
    case "insertEnd":
      return insert(nodes, nodes.length, op.value);
    case "insertAt":
      return insert(nodes, op.position, op.value);
    case "deleteAt":
      return deleteAt(nodes, op.position);
    case "search":
      return search(nodes, op.value);
  }
}
