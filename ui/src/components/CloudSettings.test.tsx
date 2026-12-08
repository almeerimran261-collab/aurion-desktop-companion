import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  hasApiKey: vi.fn(),
  setApiKey: vi.fn(),
  deleteApiKey: vi.fn(),
  clearChat: vi.fn(),
}));

vi.mock("../tauriApi", () => api);

import { CloudSettings } from "./CloudSettings";

function show(enabled = false, savedEnabled = enabled) {
  const onChange = vi.fn();
  render(<CloudSettings enabled={enabled} savedEnabled={savedEnabled} onChange={onChange} />);
  return onChange;
}

const NO_KEY_ON = "Cloud use is on but no key is saved, so nothing is sent.";
const UNSAVED = "Click Save to apply.";

describe("CloudSettings", () => {
  beforeEach(() => {
    api.hasApiKey.mockReset().mockResolvedValue(false);
    api.setApiKey.mockReset().mockResolvedValue(undefined);
    api.deleteApiKey.mockReset().mockResolvedValue(undefined);
    api.clearChat.mockReset().mockResolvedValue(undefined);
  });

  it("Clear chat acts at once and leaves the typed key alone", async () => {
    const onChatCleared = vi.fn();
    render(<CloudSettings enabled={false} onChange={vi.fn()} onChatCleared={onChatCleared} />);
    await userEvent.type(screen.getByLabelText("Groq API key"), "test-key");

    await userEvent.click(screen.getByRole("button", { name: "Clear chat" }));

    expect(api.clearChat).toHaveBeenCalledTimes(1);
    expect(onChatCleared).toHaveBeenCalledTimes(1);
    expect(screen.getByLabelText("Groq API key")).toHaveValue("test-key");
    expect(api.setApiKey).not.toHaveBeenCalled();
  });

  it("shows why the chat could not be cleared", async () => {
    api.clearChat.mockRejectedValue("Could not clear the chat.");
    const onChatCleared = vi.fn();
    render(<CloudSettings enabled={false} onChange={vi.fn()} onChatCleared={onChatCleared} />);

    await userEvent.click(screen.getByRole("button", { name: "Clear chat" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Could not clear the chat.");
    expect(onChatCleared).not.toHaveBeenCalled();
  });

  it("shows the switch off, with what is sent and to whom", async () => {
    const onChange = show();
    const box = screen.getByLabelText("Use cloud model (Groq)");

    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription(
      "When on, sentences Milo doesn't understand are sent to Groq, with your last few exchanges and the names of the built-in apps and sites and those added here (not your installed apps). No audio or file contents are sent. Your sentence is sent exactly as written. What Groq suggests opens at once, even if it guessed wrong; Milo asks first only for installed apps it recognises as system tools, command windows or installers.",
    );
    await userEvent.click(box);
    expect(onChange).toHaveBeenCalledExactlyOnceWith(true);
  });

  it("says nothing is sent when the switch is on without a key", async () => {
    show(true);

    expect(await screen.findByText(NO_KEY_ON)).toBeInTheDocument();
    expect(screen.queryByText(UNSAVED)).not.toBeInTheDocument();
  });

  it("does not warn about a missing key when one is saved or the switch is off", async () => {
    api.hasApiKey.mockResolvedValue(true);
    show(true);
    await screen.findByText("A key is saved.");
    expect(screen.queryByText(NO_KEY_ON)).not.toBeInTheDocument();
  });

  it("does not warn about a missing key while the switch is off", async () => {
    show(false);
    await screen.findByText("No key saved.");
    expect(screen.queryByText(NO_KEY_ON)).not.toBeInTheDocument();
  });

  it("says to click Save while the switch differs from the saved setting", async () => {
    show(true, false);
    expect(await screen.findByText(UNSAVED)).toBeInTheDocument();
  });

  it("says to click Save after the switch is turned off but not saved", async () => {
    show(false, true);
    expect(await screen.findByText(UNSAVED)).toBeInTheDocument();
  });

  it("has an empty password field even when a key is saved", async () => {
    api.hasApiKey.mockResolvedValue(true);
    show();

    expect(await screen.findByText("A key is saved.")).toBeInTheDocument();
    expect(screen.getByLabelText("Groq API key")).toHaveAttribute("type", "password");
    expect(screen.getByLabelText("Groq API key")).toHaveValue("");
  });

  it("saves the key at once and empties the field", async () => {
    show();
    expect(await screen.findByText("No key saved.")).toBeInTheDocument();

    await userEvent.type(screen.getByLabelText("Groq API key"), "test-key");
    await userEvent.click(screen.getByRole("button", { name: "Save key" }));

    expect(api.setApiKey).toHaveBeenCalledExactlyOnceWith("test-key");
    expect(await screen.findByText("A key is saved.")).toBeInTheDocument();
    expect(screen.getByLabelText("Groq API key")).toHaveValue("");
  });

  it("shows the backend's error and does not claim a key was saved", async () => {
    api.setApiKey.mockRejectedValue("That does not look like an API key.");
    show();
    await screen.findByText("No key saved.");

    await userEvent.type(screen.getByLabelText("Groq API key"), "bad key");
    await userEvent.click(screen.getByRole("button", { name: "Save key" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "That does not look like an API key.",
    );
    expect(screen.getByText("No key saved.")).toBeInTheDocument();
  });

  it("deletes the key at once and flips the status", async () => {
    api.hasApiKey.mockResolvedValue(true);
    show();
    await screen.findByText("A key is saved.");

    await userEvent.click(screen.getByRole("button", { name: "Delete key" }));

    await waitFor(() => expect(api.deleteApiKey).toHaveBeenCalledTimes(1));
    expect(await screen.findByText("No key saved.")).toBeInTheDocument();
  });

  it("keeps the status when deleting fails", async () => {
    api.hasApiKey.mockResolvedValue(true);
    api.deleteApiKey.mockRejectedValue("Could not delete the key.");
    show();
    await screen.findByText("A key is saved.");

    await userEvent.click(screen.getByRole("button", { name: "Delete key" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Could not delete the key.");
    expect(screen.getByText("A key is saved.")).toBeInTheDocument();
  });
});
