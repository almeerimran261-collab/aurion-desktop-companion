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
}));

import { SettingsView } from "./SettingsView";

const base: SettingsSnapshot = {
  settings: { shortcut: "Ctrl+Alt+A", apps: [], sites: [], push_to_talk: "Ctrl+Alt+V", speak_replies: true, start_with_windows: false },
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

  it("Back calls onClose", async () => {
    loaded(base);
    const onClose = vi.fn();
    render(<SettingsView onClose={onClose} />);
    await screen.findByLabelText("Shortcut");

    await userEvent.click(screen.getByRole("button", { name: "Back" }));

    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
