import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { AssistantState } from "../generated/AssistantState";
import { MicIndicator } from "./MicIndicator";

const LISTENING_TEXT = "Microphone is on. Release the key to send.";

describe("MicIndicator", () => {
  it("mic_indicator_shows_only_while_listening", () => {
    render(<MicIndicator state={{ type: "Listening" }} />);
    expect(screen.getByRole("status", { name: LISTENING_TEXT })).toHaveTextContent(LISTENING_TEXT);
    expect(screen.queryByText("Speaking...")).toBeNull();
  });

  it("mic_indicator_is_hidden_when_idle_processing_and_error", () => {
    const states: AssistantState["type"][] = ["Idle", "Processing", "Error"];
    for (const type of states) {
      const { container, unmount } = render(<MicIndicator state={{ type }} />);
      expect(container).toBeEmptyDOMElement();
      unmount();
    }
  });

  it("mic_indicator_announces_speaking", () => {
    const { container } = render(<MicIndicator state={{ type: "Speaking" }} />);
    expect(screen.getByText("Speaking...")).toBeInTheDocument();
    expect(screen.queryByText(LISTENING_TEXT)).toBeNull();
    expect(container).not.toBeEmptyDOMElement();
  });
});
