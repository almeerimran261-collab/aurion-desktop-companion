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
  /** Pass this to the next call, so that a deleted node's id is never used again. */
  nextId: number;
}

/** One step that explains why nothing happens. */
function refuse(nodes: ListNode[], nextId: number, message: string): ListRun {
  const steps = [{ nodes: [...nodes], detached: null, current: null, message }];
  return { steps, result: [...nodes], nextId };
}

/** Positions run from 0 to `last`. */
function isPosition(position: number, last: number): boolean {
  return Number.isInteger(position) && position >= 0 && position <= last;
}

function insert(nodes: ListNode[], nextId: number, position: number, value: number): ListRun {
  if (nodes.length >= MAX_NODES) {
    return refuse(nodes, nextId, `The list is full. It can hold ${MAX_NODES} nodes.`);
  }
  if (!Number.isInteger(value) || value < 0 || value > MAX_VALUE) {
    return refuse(nodes, nextId, `A value must be a whole number from 0 to ${MAX_VALUE}.`);
  }
  if (!isPosition(position, nodes.length)) {
    return refuse(nodes, nextId, `There is no position ${position}. Use 0 to ${nodes.length}.`);
  }

  const added = { id: nextId, value };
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

  return { steps, result, nextId: nextId + 1 };
}

function deleteAt(nodes: ListNode[], nextId: number, position: number): ListRun {
  if (nodes.length === 0) return refuse(nodes, nextId, "The list is empty, so there is nothing to delete.");
  if (!isPosition(position, nodes.length - 1)) {
    return refuse(nodes, nextId, `There is no position ${position}. Use 0 to ${nodes.length - 1}.`);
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

  let unlinked: string;
  if (nodes.length === 1) unlinked = "Remove the only node. The list is now empty.";
  else if (position === 0) unlinked = "Move the head to the next node. The old head is no longer linked.";
  else if (position === nodes.length - 1) {
    unlinked = "Cut the link to this node. The node before it is now the last node.";
  } else unlinked = "Point the node before it past this node.";
  steps.push({ nodes: [...result], detached: removed, current: null, message: unlinked });
  steps.push({
    nodes: [...result],
    detached: null,
    current: null,
    message: `The node with value ${removed.value} is deleted.`,
  });

  return { steps, result, nextId };
}

function search(nodes: ListNode[], nextId: number, value: number): ListRun {
  if (nodes.length === 0) return refuse(nodes, nextId, "The list is empty, so there is nothing to find.");

  const steps: ListStep[] = [];
  const look = (current: number | null, message: string) =>
    steps.push({ nodes: [...nodes], detached: null, current, message });

  for (const [i, node] of nodes.entries()) {
    if (node.value === value) {
      look(node.id, `Position ${i} holds ${node.value}. This is the value we want.`);
      look(node.id, `Found ${value} at position ${i}.`);
      return { steps, result: [...nodes], nextId };
    }
    look(node.id, `Position ${i} holds ${node.value}. It is not ${value}.`);
  }
  look(null, `${value} is not in the list.`);
  return { steps, result: [...nodes], nextId };
}

/**
 * The steps for one operation, and the list after it. Positions start at 0.
 * `nextId` is the value returned by the call before; leave it out for the first call.
 */
export function listSteps(nodes: ListNode[], op: ListOp, nextId = 1): ListRun {
  const id = Math.max(nextId, ...nodes.map((node) => node.id + 1));
  switch (op.op) {
    case "insertFront":
      return insert(nodes, id, 0, op.value);
    case "insertEnd":
      return insert(nodes, id, nodes.length, op.value);
    case "insertAt":
      return insert(nodes, id, op.position, op.value);
    case "deleteAt":
      return deleteAt(nodes, id, op.position);
    case "search":
      return search(nodes, id, op.value);
  }
}
