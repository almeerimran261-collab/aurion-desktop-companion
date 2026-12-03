import { act, fireEvent, render, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssistantEvent } from "./generated/AssistantEvent";

const api = vi.hoisted(() => ({
  cancel: vi.fn(),
  hideWindow: vi.fn(),
  listener: null as null | ((e: AssistantEvent) => void),
}));

vi.mock("./tauriApi", () => ({
  submitCommand: vi.fn(),
  cancel: api.cancel,
  hideWindow: api.hideWindow,
  getSettings: vi.fn(),
  saveSettings: vi.fn(),
  onFocusInput: vi.fn(async () => () => {}),
  onAssistantEvent: vi.fn(async (cb: (e: AssistantEvent) => void) => {
    api.listener = cb;
    return () => {
      api.listener = null;
    };
  }),
}));

import { App } from "./App";

describe("App keyboard", () => {
  beforeEach(() => {
    api.cancel.mockReset().mockResolvedValue(undefined);
    api.hideWindow.mockReset().mockResolvedValue(undefined);
    api.listener = null;
  });

  it("Escape cancels while processing", async () => {
    render(<App />);
    await waitFor(() => expect(api.listener).not.toBeNull());
    act(() =>
      api.listener?.({ type: "StateChanged", state: { type: "Processing" } }),
    );

    fireEvent.keyDown(document, { key: "Escape" });

    expect(api.cancel).toHaveBeenCalledTimes(1);
    expect(api.hideWindow).not.toHaveBeenCalled();
  });

  it("Escape hides the window when idle", async () => {
    render(<App />);
    await waitFor(() => expect(api.listener).not.toBeNull());

    fireEvent.keyDown(document, { key: "Escape" });

    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(api.cancel).not.toHaveBeenCalled();
  });

  it("other keys do nothing", async () => {
    render(<App />);
    await waitFor(() => expect(api.listener).not.toBeNull());

    fireEvent.keyDown(document, { key: "a" });

    expect(api.cancel).not.toHaveBeenCalled();
    expect(api.hideWindow).not.toHaveBeenCalled();
  });
});
