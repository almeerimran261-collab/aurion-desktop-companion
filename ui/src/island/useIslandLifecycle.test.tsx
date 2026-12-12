import { act, fireEvent, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  hideWindow: vi.fn(),
  resizeIsland: vi.fn(),
  chatCleared: null as null | (() => void),
  unlisten: vi.fn(),
}));

vi.mock("../tauriApi", () => ({
  hideWindow: api.hideWindow,
  resizeIsland: api.resizeIsland,
  onChatCleared: vi.fn(async (cb: () => void) => {
    api.chatCleared = cb;
    return api.unlisten;
  }),
}));

import type { AssistantState } from "../generated/AssistantState";
import type { IslandMode } from "./mode";
import { useIslandLifecycle } from "./useIslandLifecycle";

let observed: null | ((entries: { contentRect: { height: number } }[]) => void) = null;
class FakeResizeObserver {
  constructor(cb: (entries: { contentRect: { height: number } }[]) => void) {
    observed = cb;
  }
  observe() {}
  disconnect() {}
  unobserve() {}
}

const cancel = vi.fn();
const forgetAnswer = vi.fn();
const onHide = vi.fn();

function setup(initial: IslandMode, initialState: AssistantState["type"] = "Idle") {
  const rootRef = { current: document.createElement("main") };
  return renderHook(
    ({ mode, state }: { mode: IslandMode; state?: AssistantState["type"] }) =>
      useIslandLifecycle({
        mode,
        state: { type: state ?? initialState } as AssistantState,
        cancel,
        forgetAnswer,
        rootRef,
        onHide,
      }),
    { initialProps: { mode: initial } as { mode: IslandMode; state?: AssistantState["type"] } },
  );
}

const focus = () => act(() => void window.dispatchEvent(new Event("focus")));
const blur = () => act(() => void window.dispatchEvent(new Event("blur")));
const tick = (ms: number) => act(() => void vi.advanceTimersByTime(ms));

describe("useIslandLifecycle", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    api.hideWindow.mockReset().mockResolvedValue(undefined);
    api.resizeIsland.mockReset().mockResolvedValue(undefined);
    api.unlisten.mockReset();
    api.chatCleared = null;
    observed = null;
    cancel.mockReset().mockResolvedValue(undefined);
    forgetAnswer.mockReset();
    onHide.mockReset();
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("done_hides_after_four_seconds", () => {
    setup("done");
    tick(3999);
    expect(api.hideWindow).not.toHaveBeenCalled();
    tick(1);
    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(onHide).toHaveBeenCalledTimes(1);
  });

  it("done_does_not_hide_at_three_seconds", () => {
    setup("done");
    tick(3000);
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("a_new_mode_cancels_the_done_timer", () => {
    const { rerender } = setup("done");
    tick(2000);
    rerender({ mode: "working" });
    tick(10000);
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("timer_does_not_hide_a_question_even_if_done_was_pending", () => {
    const { rerender } = setup("done");
    tick(3000);
    rerender({ mode: "question" });
    tick(5000);
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("blur_hides_an_idle_island_that_had_focus", () => {
    setup("typing");
    focus();
    blur();
    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(onHide).toHaveBeenCalledTimes(1);
    // hadFocus was reset by the hide
    blur();
    expect(api.hideWindow).toHaveBeenCalledTimes(1);
  });

  it("blur_hides_an_island_that_already_had_focus_when_the_hook_started", () => {
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    try {
      setup("typing");
      blur();
      expect(api.hideWindow).toHaveBeenCalledTimes(1);
    } finally {
      hasFocus.mockRestore();
    }
  });

  it("blur_never_hides_an_island_that_never_had_focus", () => {
    vi.spyOn(document, "hasFocus").mockReturnValueOnce(false);
    setup("typing");
    blur();
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("blur_does_not_hide_during_a_question", () => {
    setup("question");
    focus();
    blur();
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("blur_does_not_hide_while_listening", () => {
    setup("listening");
    focus();
    blur();
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it.each(["working", "speaking", "answer", "failed"] as const)(
    "blur_does_not_hide_an_answer_or_a_failure (%s)",
    (mode) => {
      setup(mode);
      focus();
      blur();
      expect(api.hideWindow).not.toHaveBeenCalled();
    },
  );

  it("escape_cancels_while_working_and_hides_when_idle", () => {
    const { rerender } = setup("working", "Processing");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(api.hideWindow).not.toHaveBeenCalled();

    rerender({ mode: "typing", state: "Idle" });
    fireEvent.keyDown(document, { key: "Escape" });
    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(onHide).toHaveBeenCalledTimes(1);
  });

  it("escape_cancels_when_confirming_before_the_question_arrives", () => {
    setup("typing", "Confirming");
    fireEvent.keyDown(document, { key: "Escape" });
    expect(cancel).toHaveBeenCalledTimes(1);
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("blur_does_not_hide_while_confirming_before_the_question_arrives", () => {
    setup("typing", "Confirming");
    focus();
    blur();
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("height_changes_are_reported_once_each", () => {
    setup("typing");
    const report = (h: number) => act(() => observed?.([{ contentRect: { height: h } }]));
    report(52.2);
    report(52.4);
    report(120);
    report(120);
    expect(api.resizeIsland.mock.calls).toEqual([[53], [120]]);
  });

  it("chat_cleared_event_drops_the_answer", async () => {
    const { unmount } = setup("answer");
    await act(async () => {});
    act(() => api.chatCleared?.());
    expect(forgetAnswer).toHaveBeenCalledTimes(1);
    unmount();
    expect(api.unlisten).toHaveBeenCalledTimes(1);
  });
});
