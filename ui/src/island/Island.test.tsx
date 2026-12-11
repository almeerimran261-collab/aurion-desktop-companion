import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AssistantEvent } from "../generated/AssistantEvent";

const api = vi.hoisted(() => ({
  cancel: vi.fn(),
  hideWindow: vi.fn(),
  submitCommand: vi.fn(),
  answerConfirmation: vi.fn(),
  clearChat: vi.fn(),
  openSettings: vi.fn(),
  resizeIsland: vi.fn(),
  getSettings: vi.fn(),
  listener: null as null | ((e: AssistantEvent) => void),
  chatCleared: null as null | (() => void),
  focus: null as null | (() => void),
}));

vi.mock("../tauriApi", () => ({
  submitCommand: api.submitCommand,
  answerConfirmation: api.answerConfirmation,
  clearChat: api.clearChat,
  cancel: api.cancel,
  hideWindow: api.hideWindow,
  openSettings: api.openSettings,
  resizeIsland: api.resizeIsland,
  getSettings: api.getSettings,
  onFocusInput: vi.fn(async (cb: () => void) => {
    api.focus = cb;
    return () => {};
  }),
  onChatCleared: vi.fn(async (cb: () => void) => {
    api.chatCleared = cb;
    return () => {
      api.chatCleared = null;
    };
  }),
  onAssistantEvent: vi.fn(async (cb: (e: AssistantEvent) => void) => {
    api.listener = cb;
    return () => {
      api.listener = null;
    };
  }),
}));

import { Island } from "./Island";

class FakeResizeObserver {
  observe() {}
  disconnect() {}
  unobserve() {}
}

const confirmation = { id: 3, question: "Open this site?", detail: "https://example.com/" };

async function ready() {
  render(<Island />);
  await waitFor(() => expect(api.listener).not.toBeNull());
}

function emit(event: AssistantEvent) {
  act(() => api.listener?.(event));
}

function mode() {
  return screen.getByRole("main").getAttribute("data-mode");
}

describe("Island", () => {
  beforeEach(() => {
    vi.stubGlobal("ResizeObserver", FakeResizeObserver);
    api.resizeIsland.mockReset().mockResolvedValue(undefined);
    api.getSettings.mockReset().mockResolvedValue({ settings: {}, warning: null });
    api.cancel.mockReset().mockResolvedValue(undefined);
    api.hideWindow.mockReset().mockResolvedValue(undefined);
    api.openSettings.mockReset().mockResolvedValue(undefined);
    api.clearChat.mockReset().mockResolvedValue(undefined);
    api.submitCommand.mockReset().mockResolvedValue({ type: "NeedsConfirmation" });
    api.answerConfirmation.mockReset().mockResolvedValue({ type: "Ok", message: "Cancelled." });
    api.listener = null;
    api.chatCleared = null;
    api.focus = null;
  });

  it("typing_shows_the_command_box_and_settings_button", async () => {
    await ready();

    expect(screen.getByLabelText("Command")).toBeEnabled();
    expect(screen.getByRole("button", { name: "Settings" })).toBeInTheDocument();
  });

  it("settings_button_opens_the_settings_window", async () => {
    await ready();

    await userEvent.click(screen.getByRole("button", { name: "Settings" }));

    expect(api.openSettings).toHaveBeenCalledTimes(1);
  });

  it("listening_shows_the_microphone_indicator_and_cancel", async () => {
    await ready();
    expect(screen.queryByText("Microphone is on. Release the key to send.")).toBeNull();

    emit({ type: "StateChanged", state: { type: "Listening" } });

    expect(screen.getByText("Microphone is on. Release the key to send.")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancel).toHaveBeenCalledTimes(1);

    emit({ type: "StateChanged", state: { type: "Idle" } });
    expect(screen.queryByText("Microphone is on. Release the key to send.")).toBeNull();
  });

  it("a_question_shows_full_detail_with_no_focused", async () => {
    await ready();
    const detail = "C:\\Windows\\System32\\cmd.exe " + "--very-long-argument ".repeat(40).trim();
    emit({ type: "StateChanged", state: { type: "Confirming" } });
    emit({ type: "ConfirmRequested", confirmation: { ...confirmation, detail } });

    expect(screen.getByText("Open this site?")).toBeInTheDocument();
    expect(screen.getByText(detail)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "No" })).toHaveFocus();
    expect(mode()).toBe("question");
  });

  it("clicking Yes answers with the question's id", async () => {
    await ready();
    emit({ type: "StateChanged", state: { type: "Confirming" } });
    emit({ type: "ConfirmRequested", confirmation });

    await userEvent.click(screen.getByRole("button", { name: "Yes" }));

    expect(api.answerConfirmation).toHaveBeenCalledExactlyOnceWith(3, true);
  });

  it("hides the previous result while a question is pending", async () => {
    await ready();
    emit({ type: "Finished", result: { type: "Answer", text: "Paris." } });
    expect(screen.getByText("Paris.")).toBeInTheDocument();

    emit({ type: "StateChanged", state: { type: "Confirming" } });
    emit({ type: "ConfirmRequested", confirmation });

    expect(screen.queryByText("Paris.")).toBeNull();
  });

  it("an_answer_is_labelled_and_plain_text", async () => {
    await ready();
    emit({ type: "Finished", result: { type: "Answer", text: "<b>bold</b> Paris." } });

    expect(screen.getByText("From the cloud model (Groq)")).toBeInTheDocument();
    expect(screen.getByText("<b>bold</b> Paris.")).toBeInTheDocument();
    expect(document.querySelector("b")).toBeNull();
    expect(screen.getByRole("button", { name: "Clear chat" })).toBeInTheDocument();
  });

  it("Clear chat clears the chat and removes the answer", async () => {
    await ready();
    emit({ type: "Finished", result: { type: "Answer", text: "Paris." } });

    await userEvent.click(screen.getByRole("button", { name: "Clear chat" }));

    expect(api.clearChat).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Paris.")).toBeNull();
  });

  it("an answer cleared from the Settings window disappears", async () => {
    await ready();
    await waitFor(() => expect(api.chatCleared).not.toBeNull());
    emit({ type: "Finished", result: { type: "Answer", text: "Paris." } });

    act(() => api.chatCleared?.());

    expect(screen.queryByText("Paris.")).toBeNull();
  });

  it("failed_result_is_an_alert", async () => {
    await ready();
    emit({ type: "Finished", result: { type: "Failed", reason: "Could not open it." } });

    expect(screen.getByRole("alert")).toHaveTextContent("Could not open it.");
    expect(mode()).toBe("failed");
  });

  it("a finished result is shown", async () => {
    await ready();
    emit({ type: "Finished", result: { type: "Ok", message: "Opened Notepad." } });

    expect(screen.getByText("Opened Notepad.")).toBeInTheDocument();
    expect(mode()).toBe("done");
  });

  it("speaking_and_working_offer_cancel", async () => {
    await ready();

    emit({ type: "StateChanged", state: { type: "Processing" } });
    expect(screen.getByText("Working…")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancel).toHaveBeenCalledTimes(1);

    emit({ type: "StateChanged", state: { type: "Speaking" } });
    expect(screen.getByText(/Speaking/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(api.cancel).toHaveBeenCalledTimes(2);
  });

  it("data_mode_matches_state", async () => {
    await ready();
    expect(mode()).toBe("typing");

    emit({ type: "StateChanged", state: { type: "Listening" } });
    expect(mode()).toBe("listening");
    emit({ type: "StateChanged", state: { type: "Processing" } });
    expect(mode()).toBe("working");
    emit({ type: "StateChanged", state: { type: "Speaking" } });
    expect(mode()).toBe("speaking");
    emit({ type: "StateChanged", state: { type: "Idle" } });
    emit({ type: "Finished", result: { type: "Ok", message: "Done." } });
    expect(mode()).toBe("done");
    emit({ type: "Finished", result: { type: "Failed", reason: "No." } });
    expect(mode()).toBe("failed");
    emit({ type: "Finished", result: { type: "Answer", text: "Hi." } });
    expect(mode()).toBe("answer");
    emit({ type: "StateChanged", state: { type: "Confirming" } });
    emit({ type: "ConfirmRequested", confirmation });
    expect(mode()).toBe("question");
  });

  it.each(["Listening", "Processing", "Speaking", "Confirming"] as const)(
    "Escape cancels (and does not just hide) while %s",
    async (name) => {
      await ready();
      emit({ type: "StateChanged", state: { type: name } });

      fireEvent.keyDown(document, { key: "Escape" });

      expect(api.cancel).toHaveBeenCalledTimes(1);
      expect(api.hideWindow).not.toHaveBeenCalled();
    },
  );

  it("the focus signal focuses the command box", async () => {
    await ready();
    await waitFor(() => expect(api.focus).not.toBeNull());
    screen.getByRole("button", { name: "Settings" }).focus();

    act(() => api.focus?.());

    expect(screen.getByLabelText("Command")).toHaveFocus();
  });

  it("Escape hides the window when idle", async () => {
    await ready();

    fireEvent.keyDown(document, { key: "Escape" });

    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(api.cancel).not.toHaveBeenCalled();
  });

  it("other keys do nothing", async () => {
    await ready();

    fireEvent.keyDown(document, { key: "a" });

    expect(api.cancel).not.toHaveBeenCalled();
    expect(api.hideWindow).not.toHaveBeenCalled();
  });
  it("a_startup_warning_shows_above_the_command_box_and_clears_on_escape", async () => {
    api.getSettings.mockResolvedValue({ settings: {}, warning: "Shortcut is taken." });
    await ready();

    expect(await screen.findByRole("alert")).toHaveTextContent("Shortcut is taken.");
    expect(mode()).toBe("typing");
    expect(screen.getByLabelText("Command")).toBeInTheDocument();

    fireEvent.keyDown(document, { key: "Escape" });
    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("alert")).toBeNull();

    act(() => api.focus?.());
    expect(screen.queryByRole("alert")).toBeNull();
    expect(api.getSettings).toHaveBeenCalledTimes(1);
  });

  it("a_summon_keeps_the_startup_warning_and_focuses_the_command_box", async () => {
    api.getSettings.mockResolvedValue({ settings: {}, warning: "Shortcut is taken." });
    await ready();
    await screen.findByRole("alert");
    await waitFor(() => expect(api.focus).not.toBeNull());

    act(() => api.focus?.());

    expect(mode()).toBe("typing");
    expect(screen.getByRole("alert")).toHaveTextContent("Shortcut is taken.");
    expect(screen.getByLabelText("Command")).toHaveFocus();
  });

  it("submitting_a_command_clears_the_startup_warning", async () => {
    api.getSettings.mockResolvedValue({ settings: {}, warning: "Shortcut is taken." });
    await ready();
    await screen.findByRole("alert");

    await userEvent.type(screen.getByLabelText("Command"), "open notepad{Enter}");

    expect(api.submitCommand).toHaveBeenCalledWith("open notepad");
    expect(screen.queryByText("Shortcut is taken.")).toBeNull();
  });

  it("the_startup_warning_never_shows_over_a_question_a_running_state_or_a_result", async () => {
    api.getSettings.mockResolvedValue({ settings: {}, warning: "Shortcut is taken." });
    await ready();
    await screen.findByRole("alert");

    emit({ type: "StateChanged", state: { type: "Listening" } });
    expect(screen.queryByText("Shortcut is taken.")).toBeNull();
    emit({ type: "StateChanged", state: { type: "Confirming" } });
    emit({ type: "ConfirmRequested", confirmation });
    expect(mode()).toBe("question");
    expect(screen.queryByText("Shortcut is taken.")).toBeNull();
    emit({ type: "StateChanged", state: { type: "Idle" } });
    emit({ type: "Finished", result: { type: "Answer", text: "Paris." } });
    expect(mode()).toBe("answer");
    expect(screen.queryByText("Shortcut is taken.")).toBeNull();
  });

  it("the_scroll_cap_comes_from_the_screen_height", async () => {
    const before = Object.getOwnPropertyDescriptor(window.screen, "availHeight");
    Object.defineProperty(window.screen, "availHeight", { value: 1000, configurable: true });
    try {
      await ready();
      expect(screen.getByRole("main").style.getPropertyValue("--island-max-height")).toBe("600px");
    } finally {
      if (before) Object.defineProperty(window.screen, "availHeight", before);
      else delete (window.screen as unknown as Record<string, unknown>).availHeight;
    }
  });

  it("a_result_is_cleared_when_summoned_again_so_the_command_box_returns", async () => {
    await ready();
    await waitFor(() => expect(api.focus).not.toBeNull());
    emit({ type: "Finished", result: { type: "Failed", reason: "No." } });
    expect(screen.queryByLabelText("Command")).toBeNull();

    act(() => api.focus?.());

    expect(mode()).toBe("typing");
    expect(screen.getByLabelText("Command")).toHaveFocus();
  });

  it("an_answer_is_cleared_by_escape_and_returns_to_typing", async () => {
    await ready();
    emit({ type: "Finished", result: { type: "Answer", text: "Paris." } });

    fireEvent.keyDown(document, { key: "Escape" });

    expect(api.hideWindow).toHaveBeenCalledTimes(1);
    expect(mode()).toBe("typing");
  });

  it("a_summon_does_not_clear_an_open_question_or_a_running_state", async () => {
    await ready();
    await waitFor(() => expect(api.focus).not.toBeNull());
    emit({ type: "StateChanged", state: { type: "Confirming" } });
    emit({ type: "ConfirmRequested", confirmation });
    act(() => api.focus?.());
    expect(mode()).toBe("question");

    emit({ type: "StateChanged", state: { type: "Processing" } });
    act(() => api.focus?.());
    expect(mode()).toBe("working");
  });
});
