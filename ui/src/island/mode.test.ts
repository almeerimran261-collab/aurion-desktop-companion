import { describe, expect, it } from "vitest";
import type { ActionResult } from "../generated/ActionResult";
import type { AssistantState } from "../generated/AssistantState";
import type { Confirmation } from "../generated/Confirmation";
import { isIdle, islandMode, showsWarning } from "./mode";

const state = (type: AssistantState["type"]) => ({ type }) as AssistantState;
const failed: ActionResult = { type: "Failed", reason: "no" };
const ok: ActionResult = { type: "Ok", message: "done" };
const answer: ActionResult = { type: "Answer", text: "hi" };
const question = { id: 1 } as unknown as Confirmation;

function input(over: Partial<Parameters<typeof islandMode>[0]> = {}) {
  return { state: state("Idle"), result: null, pending: null, ...over };
}

describe("islandMode", () => {
  it("a_question_wins_over_everything", () => {
    expect(
      islandMode(input({ state: state("Confirming"), pending: question, result: failed })),
    ).toBe("question");
    expect(islandMode(input({ state: state("Listening"), pending: question }))).toBe("question");
  });

  it("listening_beats_a_failed_result", () => {
    expect(islandMode(input({ state: state("Listening"), result: failed }))).toBe("listening");
  });

  it("working_while_processing", () => {
    expect(islandMode(input({ state: state("Processing"), result: failed }))).toBe("working");
  });

  it("speaking_while_speaking", () => {
    expect(islandMode(input({ state: state("Speaking"), result: answer }))).toBe("speaking");
  });

  it("a_failed_result_is_failed", () => {
    expect(islandMode(input({ result: failed }))).toBe("failed");
  });

  it("an_answer_result_is_answer", () => {
    expect(islandMode(input({ result: answer }))).toBe("answer");
  });

  it("any_other_result_is_done", () => {
    expect(islandMode(input({ result: ok }))).toBe("done");
    expect(islandMode(input({ result: { type: "NeedsConfirmation" } }))).toBe("done");
  });

  it("nothing_going_on_is_typing", () => {
    expect(islandMode(input())).toBe("typing");
  });

  it("a_startup_warning_shows_only_above_the_command_box", () => {
    expect(showsWarning("typing")).toBe(true);
    for (const m of ["listening", "working", "speaking", "done", "failed", "question", "answer"] as const) {
      expect(showsWarning(m)).toBe(false);
    }
  });

  it("idle_means_typing_or_done_only", () => {
    expect(isIdle("typing")).toBe(true);
    expect(isIdle("done")).toBe(true);
    for (const m of ["listening", "working", "speaking", "failed", "question", "answer"] as const) {
      expect(isIdle(m)).toBe(false);
    }
  });
});
