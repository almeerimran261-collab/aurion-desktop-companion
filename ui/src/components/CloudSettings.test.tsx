import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

const api = vi.hoisted(() => ({
  hasApiKey: vi.fn(),
  setApiKey: vi.fn(),
  deleteApiKey: vi.fn(),
}));

vi.mock("../tauriApi", () => api);

import { CloudSettings } from "./CloudSettings";

function show(enabled = false) {
  const onChange = vi.fn();
  render(<CloudSettings enabled={enabled} onChange={onChange} />);
  return onChange;
}

describe("CloudSettings", () => {
  beforeEach(() => {
    api.hasApiKey.mockReset().mockResolvedValue(false);
    api.setApiKey.mockReset().mockResolvedValue(undefined);
    api.deleteApiKey.mockReset().mockResolvedValue(undefined);
  });

  it("shows the switch off, with what is sent and to whom", async () => {
    const onChange = show();
    const box = screen.getByLabelText("Use cloud model (Groq)");

    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription(
      "When on, sentences AURION doesn't understand are sent to Groq, with your last few exchanges and the names of your apps and sites. No audio, files or paths are sent.",
    );
    await userEvent.click(box);
    expect(onChange).toHaveBeenCalledExactlyOnceWith(true);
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
