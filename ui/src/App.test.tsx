import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssistantEvent } from "./generated/AssistantEvent";

const api = vi.hoisted(() => ({
  cancel: vi.fn(),
  hideWindow: vi.fn(),
  getSettings: vi.fn(),
  listener: null as null | ((e: AssistantEvent) => void),
}));

vi.mock("./tauriApi", () => ({
  submitCommand: vi.fn(),
  cancel: api.cancel,
  hideWindow: api.hideWindow,
  getSettings: api.getSettings,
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
    api.getSettings.mockReset().mockResolvedValue({
      settings: { shortcut: "Ctrl+Alt+A", apps: [], sites: [], push_to_talk: "Ctrl+Alt+V", speak_replies: true, start_with_windows: false, cloud_enabled: false },
      warning: null,
    });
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

  it.each(["Listening", "Speaking"] as const)(
    "Escape cancels (and does not just hide) while %s",
    async (name) => {
      render(<App />);
      await waitFor(() => expect(api.listener).not.toBeNull());
      act(() => api.listener?.({ type: "StateChanged", state: { type: name } }));

      fireEvent.keyDown(document, { key: "Escape" });

      expect(api.cancel).toHaveBeenCalledTimes(1);
      expect(api.hideWindow).not.toHaveBeenCalled();
    },
  );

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

  it("shows a startup warning in the main panel without opening Settings", async () => {
    api.getSettings.mockResolvedValue({
      settings: { shortcut: "Ctrl+Alt+A", apps: [], sites: [], push_to_talk: "Ctrl+Alt+V", speak_replies: true, start_with_windows: false, cloud_enabled: false },
      warning: "Your settings file could not be used, so defaults are active.",
    });
    render(<App />);

    expect(
      await screen.findByText("Your settings file could not be used, so defaults are active."),
    ).toBeInTheDocument();
  });

  it("app_shows_the_mic_indicator_when_the_backend_reports_listening", async () => {
    render(<App />);
    await waitFor(() => expect(api.listener).not.toBeNull());
    expect(screen.queryByText("Microphone is on. Release the key to send.")).toBeNull();

    act(() => api.listener?.({ type: "StateChanged", state: { type: "Listening" } }));
    expect(screen.getByText("Microphone is on. Release the key to send.")).toBeInTheDocument();

    act(() => api.listener?.({ type: "StateChanged", state: { type: "Idle" } }));
    expect(screen.queryByText("Microphone is on. Release the key to send.")).toBeNull();
  });

  it("shows no warning banner when everything loaded fine", async () => {
    render(<App />);
    await waitFor(() => expect(api.getSettings).toHaveBeenCalled());

    expect(screen.queryByText(/settings file could not be used/)).toBeNull();
  });
});
