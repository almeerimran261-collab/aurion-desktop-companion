import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ConfirmView } from "./ConfirmView";

const confirmation = { id: 1, question: "Open this site?", detail: "https://example.com/" };

describe("ConfirmView", () => {
  it("focuses No when the question appears", () => {
    render(<ConfirmView confirmation={confirmation} onAnswer={vi.fn()} />);

    expect(screen.getByRole("button", { name: "No" })).toHaveFocus();
  });

  it.each([
    ["Yes", true],
    ["No", false],
  ] as const)("%s answers once and disables both buttons", async (name, yes) => {
    const onAnswer = vi.fn();
    render(<ConfirmView confirmation={confirmation} onAnswer={onAnswer} />);

    await userEvent.dblClick(screen.getByRole("button", { name }));

    expect(onAnswer).toHaveBeenCalledExactlyOnceWith(yes);
    expect(screen.getByRole("button", { name: "Yes" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "No" })).toBeDisabled();
  });

  it("shows the question and detail as text, not markup", () => {
    const { container } = render(
      <ConfirmView
        confirmation={{ id: 2, question: "<b>Open?</b>", detail: '<a href="x">y</a>' }}
        onAnswer={vi.fn()}
      />,
    );

    expect(screen.getByText("<b>Open?</b>")).toBeInTheDocument();
    expect(screen.getByText('<a href="x">y</a>')).toBeInTheDocument();
    expect(container.querySelector("a, b")).toBeNull();
  });

  it.each(["Yes", "No"])("ignores a held (repeating) Enter on %s", (name) => {
    render(<ConfirmView confirmation={confirmation} onAnswer={vi.fn()} />);
    const button = screen.getByRole("button", { name });

    // `false` means the default action, which is what clicks a button, was prevented.
    expect(fireEvent.keyDown(button, { key: "Enter", repeat: true })).toBe(false);
    expect(fireEvent.keyDown(button, { key: "Enter" })).toBe(true);
  });

  it("Enter on the focused default answers No", async () => {
    const onAnswer = vi.fn();
    render(<ConfirmView confirmation={confirmation} onAnswer={onAnswer} />);

    await userEvent.keyboard("{Enter}");

    expect(onAnswer).toHaveBeenCalledExactlyOnceWith(false);
  });
});
