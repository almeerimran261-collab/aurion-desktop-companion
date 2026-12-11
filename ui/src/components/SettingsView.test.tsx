import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { SettingsSnapshot } from "../generated/SettingsSnapshot";

const api = vi.hoisted(() => ({
  getSettings: vi.fn(),
  saveSettings: vi.fn(),
}));

vi.mock("../tauriApi", () => ({
  getSettings: api.getSettings,
  saveSettings: api.saveSettings,
  hasApiKey: vi.fn(async () => false),
  getVoiceStatus: vi.fn(async () => ({ engine: "natural", detail: "" })),
  previewVoice: vi.fn(),
  setApiKey: vi.fn(),
  deleteApiKey: vi.fn(),
}));

import { SettingsView } from "./SettingsView";

const base: SettingsSnapshot = {
  settings: { shortcut: "Ctrl+Alt+A", apps: [], sites: [], push_to_talk: "Ctrl+Alt+V", speak_replies: true, start_with_windows: false, cloud_enabled: false, voice: "heart" },
  warning: null,
};

function loaded(snapshot: SettingsSnapshot) {
  api.getSettings.mockResolvedValue(snapshot);
}

describe("SettingsView", () => {
  beforeEach(() => {
    api.getSettings.mockReset();
    api.saveSettings.mockReset().mockResolvedValue(undefined);
  });

  it("shows the loaded shortcut, apps and sites", async () => {
    loaded({
      settings: {
        shortcut: "Ctrl+Shift+K",
        apps: [{ name: "tool", path: "C:\\Tools\\tool.exe" }],
        sites: [{ name: "docs", url: "https://docs.rs" }],
        push_to_talk: "Ctrl+Alt+V",
        speak_replies: true,
        start_with_windows: false,
        cloud_enabled: false,
        voice: "heart",
      },
      warning: null,
    });
    render(<SettingsView onClose={vi.fn()} />);

    expect(await screen.findByLabelText("Shortcut")).toHaveValue("Ctrl+Shift+K");
    expect(screen.getByLabelText("App name 1")).toHaveValue("tool");
    expect(screen.getByLabelText("App path 1")).toHaveValue("C:\\Tools\\tool.exe");
    expect(screen.getByLabelText("Site name 1")).toHaveValue("docs");
    expect(screen.getByLabelText("Site address 1")).toHaveValue("https://docs.rs");
  });

  it("add app row then save sends the expected payload", async () => {
    loaded(base);
    render(<SettingsView onClose={vi.fn()} />);
    await screen.findByLabelText("Shortcut");

    await userEvent.click(screen.getByRole("button", { name: "Add app" }));
    await userEvent.type(screen.getByLabelText("App name 1"), "notepad++");
    await userEvent.type(screen.getByLabelText("App path 1"), "C:\\Tools\\npp.exe");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(api.saveSettings).toHaveBeenCalledExactlyOnceWith({
        shortcut: "Ctrl+Alt+A",
        apps: [{ name: "notepad++", path: "C:\\Tools\\npp.exe" }],
        sites: [],
        push_to_talk: "Ctrl+Alt+V",
        speak_replies: true,
        start_with_windows: false,
        cloud_enabled: false,
        voice: "heart",
      }),
    );
  });

  it("remove site row removes it from the payload", async () => {
    loaded({
      settings: {
        shortcut: "Ctrl+Alt+A",
        apps: [],
        sites: [
          { name: "docs", url: "https://docs.rs" },
          { name: "rust", url: "https://rust-lang.org" },
        ],
        push_to_talk: "Ctrl+Alt+V",
        speak_replies: true,
        start_with_windows: false,
        cloud_enabled: false,
        voice: "heart",
      },
      warning: null,
    });
    render(<SettingsView onClose={vi.fn()} />);
    await screen.findByLabelText("Site name 2");

    await userEvent.click(screen.getByRole("button", { name: "Remove site 1" }));
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(api.saveSettings).toHaveBeenCalledWith({
        shortcut: "Ctrl+Alt+A",
        apps: [],
        sites: [{ name: "rust", url: "https://rust-lang.org" }],
        push_to_talk: "Ctrl+Alt+V",
        speak_replies: true,
        start_with_windows: false,
        cloud_enabled: false,
        voice: "heart",
      }),
    );
  });

  it("shows the backend error and keeps what was typed", async () => {
    loaded(base);
    api.saveSettings.mockRejectedValue(
      "Could not use Ctrl+Alt+A; another program may already use it.",
    );
    render(<SettingsView onClose={vi.fn()} />);
    const box = await screen.findByLabelText("Shortcut");

    await userEvent.clear(box);
    await userEvent.type(box, "Ctrl+Alt+Q");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not use Ctrl+Alt+A; another program may already use it.",
    );
    expect(screen.getByLabelText("Shortcut")).toHaveValue("Ctrl+Alt+Q");
  });

  it("displays a startup warning", async () => {
    loaded({ ...base, warning: "Your settings file could not be used." });
    render(<SettingsView onClose={vi.fn()} />);

    expect(await screen.findByRole("status")).toHaveTextContent(
      "Your settings file could not be used.",
    );
  });

  it("disables Save while saving", async () => {
    loaded(base);
    let finish: () => void = () => undefined;
    api.saveSettings.mockReturnValue(
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
    );
    render(<SettingsView onClose={vi.fn()} />);
    await screen.findByLabelText("Shortcut");

    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(screen.getByRole("button", { name: "Saving..." })).toBeDisabled();

    finish();
    expect(await screen.findByRole("button", { name: "Save" })).toBeEnabled();
  });

  it("shows_voice_fields_from_loaded_settings", async () => {
    loaded({
      settings: { ...base.settings, push_to_talk: "Ctrl+Alt+B", speak_replies: false, start_with_windows: true },
      warning: null,
    });
    render(<SettingsView onClose={vi.fn()} />);

    expect(await screen.findByLabelText("Push-to-talk key")).toHaveValue("Ctrl+Alt+B");
    expect(screen.getByLabelText("Speak replies aloud")).not.toBeChecked();
    expect(screen.getByLabelText("Start Milo when I sign in to Windows")).toBeChecked();
  });

  it("toggling_speak_replies_and_start_with_windows_changes_the_payload", async () => {
    loaded(base);
    render(<SettingsView onClose={vi.fn()} />);
    await screen.findByLabelText("Shortcut");

    await userEvent.click(screen.getByLabelText("Speak replies aloud"));
    await userEvent.click(screen.getByLabelText("Start Milo when I sign in to Windows"));
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(api.saveSettings).toHaveBeenCalledExactlyOnceWith({
        shortcut: "Ctrl+Alt+A",
        apps: [],
        sites: [],
        push_to_talk: "Ctrl+Alt+V",
        speak_replies: false,
        start_with_windows: true,
        cloud_enabled: false,
        voice: "heart",
      }),
    );
  });

  it("editing_push_to_talk_changes_the_payload", async () => {
    loaded(base);
    render(<SettingsView onClose={vi.fn()} />);
    const box = await screen.findByLabelText("Push-to-talk key");

    await userEvent.clear(box);
    await userEvent.type(box, "Ctrl+Alt+B");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(api.saveSettings).toHaveBeenCalledExactlyOnceWith({
        shortcut: "Ctrl+Alt+A",
        apps: [],
        sites: [],
        push_to_talk: "Ctrl+Alt+B",
        speak_replies: true,
        start_with_windows: false,
        cloud_enabled: false,
        voice: "heart",
      }),
    );
  });

  it("the cloud switch is off by default and is saved with the settings", async () => {
    loaded(base);
    render(<SettingsView onClose={vi.fn()} />);
    const cloud = await screen.findByLabelText("Use cloud model (Groq)");
    expect(cloud).not.toBeChecked();

    await userEvent.click(cloud);
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(api.saveSettings).toHaveBeenCalledExactlyOnceWith({
        ...base.settings,
        cloud_enabled: true,
        voice: "heart",
      }),
    );
  });

  it("says to click Save until the cloud switch is saved", async () => {
    loaded(base);
    render(<SettingsView onClose={vi.fn()} />);
    const cloud = await screen.findByLabelText("Use cloud model (Groq)");
    expect(screen.queryByText("Click Save to apply.")).not.toBeInTheDocument();

    await userEvent.click(cloud);
    expect(screen.getByText("Click Save to apply.")).toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(screen.queryByText("Click Save to apply.")).not.toBeInTheDocument(),
    );
  });

  it("a failed save still turns cloud use off, but not on", async () => {
    loaded({ ...base, settings: { ...base.settings, cloud_enabled: true } });
    api.saveSettings.mockRejectedValue("Could not save.");
    render(<SettingsView onClose={vi.fn()} />);
    const cloud = await screen.findByLabelText("Use cloud model (Groq)");

    await userEvent.click(cloud);
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Could not save.");
    expect(screen.queryByText("Click Save to apply.")).not.toBeInTheDocument();

    await userEvent.click(cloud);
    await userEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.saveSettings).toHaveBeenCalledTimes(2));
    expect(screen.getByText("Click Save to apply.")).toBeInTheDocument();
  });

  it("Back calls onClose", async () => {
    loaded(base);
    const onClose = vi.fn();
    render(<SettingsView onClose={onClose} />);
    await screen.findByLabelText("Shortcut");

    await userEvent.click(screen.getByRole("button", { name: "Back" }));

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("saves the chosen voice with the other settings", async () => {
    loaded(base);
    render(<SettingsView onClose={vi.fn()} />);
    await userEvent.selectOptions(await screen.findByLabelText("Voice"), "emma");
    await userEvent.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(api.saveSettings).toHaveBeenCalledExactlyOnceWith({ ...base.settings, voice: "emma" }),
    );
    expect(screen.getByRole("button", { name: "Preview" })).toBeEnabled();
  });
});
