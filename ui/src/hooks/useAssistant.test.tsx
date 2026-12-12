import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssistantEvent } from "../generated/AssistantEvent";

const api = vi.hoisted(() => ({
  submitCommand: vi.fn(),
  cancel: vi.fn(),
  answerConfirmation: vi.fn(),
  clearChat: vi.fn(),
  listener: null as null | ((e: AssistantEvent) => void),
}));

vi.mock("../tauriApi", () => ({
  submitCommand: api.submitCommand,
  cancel: api.cancel,
  answerConfirmation: api.answerConfirmation,
  clearChat: api.clearChat,
  onFocusInput: vi.fn(async () => () => {}),
  onAssistantEvent: vi.fn(async (cb: (e: AssistantEvent) => void) => {
    api.listener = cb;
    return () => {
      api.listener = null;
    };
  }),
}));

import { useAssistant } from "./useAssistant";
import type { ActionResult } from "../generated/ActionResult";
import type { AssistantState } from "../generated/AssistantState";

const question = { id: 7, question: "Open this site?", detail: "https://example.com/" };

function emit(...events: AssistantEvent[]) {
  act(() => events.forEach((e) => api.listener?.(e)));
}
const to = (type: AssistantState["type"]): AssistantEvent => ({
  type: "StateChanged",
  state: { type },
});
const asked: AssistantEvent = { type: "ConfirmRequested", confirmation: question };
const finished = (result: ActionResult): AssistantEvent => ({ type: "Finished", result });

async function listening() {
  const hook = renderHook(() => useAssistant());
  await waitFor(() => expect(api.listener).not.toBeNull());
  return hook.result;
}

/** A backend call that resolves only when the test says so. */
function deferred(mock: ReturnType<typeof vi.fn>) {
  let resolve: (value: ActionResult) => void = () => undefined;
  mock.mockReturnValueOnce(
    new Promise<ActionResult>((r) => {
      resolve = r;
    }),
  );
  return (value: ActionResult) => resolve(value);
}

describe("useAssistant", () => {
  beforeEach(() => {
    api.submitCommand.mockReset();
    api.cancel.mockReset();
    api.answerConfirmation.mockReset();
    api.clearChat.mockReset().mockResolvedValue(undefined);
    api.listener = null;
  });

  it("starts Idle and follows state events from the backend", async () => {
    const { result } = renderHook(() => useAssistant());
    expect(result.current.state).toEqual({ type: "Idle" });
    await waitFor(() => expect(api.listener).not.toBeNull());

    act(() =>
      api.listener?.({ type: "StateChanged", state: { type: "Processing" } }),
    );

    expect(result.current.state).toEqual({ type: "Processing" });
  });

  it("stores the result returned by submit", async () => {
    api.submitCommand.mockResolvedValue({ type: "Ok", message: "Launched notepad.exe" });
    const { result } = renderHook(() => useAssistant());

    await act(() => result.current.submit("open notepad"));

    expect(api.submitCommand).toHaveBeenCalledWith("open notepad");
    expect(result.current.lastResult).toEqual({ type: "Ok", message: "Launched notepad.exe" });
  });

  it("reports a failure instead of success when the backend call throws", async () => {
    api.submitCommand.mockRejectedValue(new Error("backend unavailable"));
    const { result } = renderHook(() => useAssistant());

    await act(() => result.current.submit("open notepad"));

    expect(result.current.lastResult).toEqual({
      type: "Failed",
      reason: "backend unavailable",
    });
  });

  it("sets pending from ConfirmRequested while Confirming", async () => {
    const result = await listening();

    emit(to("Processing"), to("Confirming"), asked);

    expect(result.current.pending).toEqual(question);
  });

  it.each(["Idle", "Processing", "Listening", "Speaking", "Error"] as const)(
    "clears pending when the state becomes %s",
    async (name) => {
      const result = await listening();
      emit(to("Confirming"), asked);

      emit(to(name));
      expect(result.current.pending).toBeNull();
      emit(to("Confirming"));
      expect(result.current.pending).toBeNull();
    },
  );

  it("clears pending on any Finished", async () => {
    const result = await listening();
    emit(to("Confirming"), asked);

    emit(finished({ type: "Failed", reason: "gone" }));

    expect(result.current.pending).toBeNull();
  });

  it("never shows a question that arrives after the state went Idle", async () => {
    const result = await listening();

    emit(to("Processing"), to("Confirming"), to("Idle"), asked);
    expect(result.current.pending).toBeNull();

    // Nor does it come back when a later command reaches its own question.
    emit(to("Processing"), to("Confirming"));
    expect(result.current.pending).toBeNull();
  });

  it("shows a question that overtook its Confirming state only once Confirming", async () => {
    const result = await listening();

    emit(to("Processing"), asked);
    expect(result.current.pending).toBeNull();
    emit(to("Confirming"));

    expect(result.current.pending).toEqual(question);
  });

  it.each([7, 6])("ignores a stale question (id %i after 7) that would flash", async (id) => {
    const result = await listening();
    emit(to("Confirming"), asked, to("Processing"), to("Confirming"));

    emit({ type: "ConfirmRequested", confirmation: { ...question, id } });
    expect(result.current.pending).toBeNull();

    emit({ type: "ConfirmRequested", confirmation: { ...question, id: 8 } });
    expect(result.current.pending?.id).toBe(8);
  });

  it("keeps the newer question when an older one arrives late", async () => {
    const result = await listening();
    emit(to("Confirming"), asked);

    emit({ type: "ConfirmRequested", confirmation: { ...question, id: 6 } });

    expect(result.current.pending).toEqual(question);
  });

  it("accepts the backend's first id, zero", async () => {
    const result = await listening();

    emit(to("Confirming"), { type: "ConfirmRequested", confirmation: { ...question, id: 0 } });

    expect(result.current.pending?.id).toBe(0);
  });

  it("answers the pending question by id and shows the outcome", async () => {
    api.answerConfirmation.mockResolvedValue({ type: "Ok", message: "Opened" });
    const result = await listening();
    emit(to("Confirming"), asked);

    await act(() => result.current.answer(true));

    expect(api.answerConfirmation).toHaveBeenCalledExactlyOnceWith(7, true);
    expect(result.current.lastResult).toEqual({ type: "Ok", message: "Opened" });
  });

  it("answers nothing when no question is pending", async () => {
    const result = await listening();

    await act(() => result.current.answer(true));

    expect(api.answerConfirmation).not.toHaveBeenCalled();
  });

  it("ignores the late result of a cancelled submit", async () => {
    api.cancel.mockResolvedValue(undefined);
    const resolve = deferred(api.submitCommand);
    const result = await listening();
    let first: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.submit("slow");
    });

    await act(() => result.current.cancel());
    await act(async () => {
      resolve({ type: "Failed", reason: "dropped" });
      await first;
    });

    expect(result.current.lastResult).toBeNull();
  });

  it("does not let an older submit overwrite a newer result", async () => {
    const resolve = deferred(api.submitCommand);
    api.submitCommand.mockResolvedValueOnce({ type: "Ok", message: "newer" });
    const result = await listening();
    let first: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.submit("slow");
    });

    await act(() => result.current.submit("fast"));
    await act(async () => {
      resolve({ type: "Failed", reason: "older" });
      await first;
    });

    expect(result.current.lastResult).toEqual({ type: "Ok", message: "newer" });
  });

  it("does not let a submit overtaken by push-to-talk overwrite the voice result", async () => {
    const resolve = deferred(api.submitCommand);
    const result = await listening();
    let first: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.submit("slow");
    });

    emit(to("Listening"), to("Processing"), finished({ type: "Ok", message: "voice" }));
    await act(async () => {
      resolve({ type: "Failed", reason: "older" });
      await first;
    });

    expect(result.current.lastResult).toEqual({ type: "Ok", message: "voice" });
  });

  it("does not let NeedsConfirmation replace a Finished that arrived first", async () => {
    const resolve = deferred(api.submitCommand);
    const result = await listening();
    let first: Promise<void> = Promise.resolve();
    act(() => {
      first = result.current.submit("open the thing");
    });

    emit(finished({ type: "Failed", reason: "The suggestion timed out." }));
    await act(async () => {
      resolve({ type: "NeedsConfirmation" });
      await first;
    });

    expect(result.current.lastResult).toEqual({
      type: "Failed",
      reason: "The suggestion timed out.",
    });
  });

  it("clearChat calls the backend and removes the answer", async () => {
    const result = await listening();
    emit(finished({ type: "Answer", text: "Paris." }));

    await act(() => result.current.clearChat());

    expect(api.clearChat).toHaveBeenCalledTimes(1);
    expect(result.current.lastResult).toBeNull();
  });

  it("clearChat keeps the answer and reports a failure", async () => {
    api.clearChat.mockRejectedValue("no backend");
    const result = await listening();
    emit(finished({ type: "Answer", text: "Paris." }));

    await act(() => result.current.clearChat());

    expect(result.current.lastResult).toEqual({ type: "Failed", reason: "no backend" });
  });
  it("clearResult_drops_the_shown_result", async () => {
    const { result } = renderHook(() => useAssistant());
    await waitFor(() => expect(api.listener).not.toBeNull());
    emit({ type: "Finished", result: { type: "Failed", reason: "No." } });
    expect(result.current.lastResult).not.toBeNull();

    act(() => result.current.clearResult());

    expect(result.current.lastResult).toBeNull();
  });
});
