import { render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  getSettings: vi.fn(),
  onAssistantEvent: vi.fn(async () => () => {}),
}));

vi.mock("./tauriApi", () => ({
  getSettings: api.getSettings,
  saveSettings: vi.fn(),
  hasApiKey: vi.fn(async () => false),
  setApiKey: vi.fn(),
  deleteApiKey: vi.fn(),
  clearChat: vi.fn(),
  onAssistantEvent: api.onAssistantEvent,
}));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ label: "settings", close: vi.fn() }),
}));

import { SettingsApp } from "./SettingsApp";

describe("SettingsApp", () => {
  beforeEach(() => {
    api.onAssistantEvent.mockClear();
    api.getSettings.mockReset().mockResolvedValue({
      settings: { shortcut: "Ctrl+Alt+A", apps: [], sites: [], push_to_talk: "Ctrl+Alt+V", speak_replies: true, start_with_windows: false, cloud_enabled: false },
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
});
