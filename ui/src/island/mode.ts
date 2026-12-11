import type { ActionResult } from "../generated/ActionResult";
import type { AssistantState } from "../generated/AssistantState";
import type { Confirmation } from "../generated/Confirmation";

export type IslandMode =
  | "typing"
  | "listening"
  | "working"
  | "speaking"
  | "done"
  | "failed"
  | "question"
  | "answer";

/** What the island shows right now. Priority: question, listening, working, speaking, failed, answer, done, typing. */
export function islandMode(input: {
  state: AssistantState;
  result: ActionResult | null;
  pending: Confirmation | null;
  warning: string | null;
}): IslandMode {
  const { state, result, pending, warning } = input;
  if (pending !== null) return "question";
  if (state.type === "Listening") return "listening";
  if (state.type === "Processing") return "working";
  if (state.type === "Speaking") return "speaking";
  if (result?.type === "Failed" || warning !== null) return "failed";
  if (result?.type === "Answer") return "answer";
  if (result !== null) return "done";
  return "typing";
}

/** The island is idle (nothing running, nothing to answer) when typing or showing a finished result. */
export function isIdle(mode: IslandMode): boolean {
  return mode === "typing" || mode === "done";
}
