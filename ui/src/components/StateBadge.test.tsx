import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import type { AssistantState } from "../generated/AssistantState";
import { StateBadge } from "./StateBadge";

describe("StateBadge", () => {
  it("shows a text label for each of the five states", () => {
    const states: AssistantState["type"][] = [
      "Idle",
      "Listening",
      "Processing",
      "Speaking",
      "Error",
    ];
    for (const type of states) {
      const { unmount } = render(<StateBadge state={{ type }} />);
      expect(screen.getByRole("status")).toHaveTextContent(type);
      unmount();
    }
  });
});
