import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssistantEvent } from "../generated/AssistantEvent";

const api = vi.hoisted(() => ({
  submitCommand: vi.fn(),
  cancel: vi.fn(),
  listener: null as null | ((e: AssistantEvent) => void),
}));

vi.mock("../tauriApi", () => ({
  submitCommand: api.submitCommand,
  cancel: api.cancel,
  onFocusInput: vi.fn(async () => () => {}),
  onAssistantEvent: vi.fn(async (cb: (e: AssistantEvent) => void) => {
    api.listener = cb;
    return () => {
      api.listener = null;
    };
  }),
}));

import { useAssistant } from "./useAssistant";

describe("useAssistant", () => {
  beforeEach(() => {
    api.submitCommand.mockReset();
    api.cancel.mockReset();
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
});
