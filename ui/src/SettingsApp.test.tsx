import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getSettings: vi.fn(),
  onAssistantEvent: vi.fn(async () => () => {}),
  close: vi.fn(),
}));

vi.mock("./tauriApi", () => ({
  getSettings: api.getSettings,
  saveSettings: vi.fn(),
  hasApiKey: vi.fn(async () => false),
  getVoiceStatus: vi.fn(async () => ({ engine: "natural", detail: "" })),
  previewVoice: vi.fn(),
  setApiKey: vi.fn(),
  deleteApiKey: vi.fn(),
  clearChat: vi.fn(),
  onAssistantEvent: api.onAssistantEvent,
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ label: "settings", close: api.close }),
}));

import { SettingsApp } from "./SettingsApp";

describe("SettingsApp", () => {
  beforeEach(() => {
    api.onAssistantEvent.mockClear();
    api.close.mockReset().mockResolvedValue(undefined);
    api.getSettings.mockReset().mockResolvedValue({
      settings: { shortcut: "Ctrl+Alt+A", apps: [], sites: [], push_to_talk: "Ctrl+Alt+V", speak_replies: true, start_with_windows: false, cloud_enabled: false, voice: "heart" },
      warning: null,
    });
  });

  it("settings_window_shows_the_settings_screen", async () => {
    render(<SettingsApp />);
    expect(await screen.findByText(/settings/i)).toBeTruthy();
    expect(api.getSettings).toHaveBeenCalled();
  });

  it("settings_window_does_not_subscribe_to_assistant_events", async () => {
    render(<SettingsApp />);
    await screen.findByText(/settings/i);
    expect(api.onAssistantEvent).not.toHaveBeenCalled();
  });

  it("back_closes_the_window", async () => {
    render(<SettingsApp />);
    await screen.findByRole("heading", { name: "Settings" });
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(api.close).toHaveBeenCalledTimes(1);
  });

  it("a_refused_close_is_shown_not_swallowed", async () => {
    api.close.mockRejectedValue(new Error("window.close not allowed"));
    render(<SettingsApp />);
    await screen.findByRole("heading", { name: "Settings" });
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not close this window: window.close not allowed",
    );
  });
});
