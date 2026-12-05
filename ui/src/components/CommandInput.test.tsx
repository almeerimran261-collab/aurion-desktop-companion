import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CommandInput } from "./CommandInput";

describe("CommandInput", () => {
  it("submits trimmed text on Enter and clears the box", async () => {
    const onSubmit = vi.fn();
    render(<CommandInput state={{ type: "Idle" }} onSubmit={onSubmit} />);
    const box = screen.getByLabelText("Command");

    await userEvent.type(box, "  open notepad  {Enter}");

    expect(onSubmit).toHaveBeenCalledExactlyOnceWith("open notepad");
    expect(box).toHaveValue("");
  });

  it("ignores empty submissions", async () => {
    const onSubmit = vi.fn();
    render(<CommandInput state={{ type: "Idle" }} onSubmit={onSubmit} />);

    await userEvent.type(screen.getByLabelText("Command"), "   {Enter}");

    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("is disabled while the assistant is processing", () => {
    render(<CommandInput state={{ type: "Processing" }} onSubmit={vi.fn()} />);

    expect(screen.getByLabelText("Command")).toBeDisabled();
  });

  it("is disabled while the microphone is listening", () => {
    render(<CommandInput state={{ type: "Listening" }} onSubmit={vi.fn()} />);

    expect(screen.getByLabelText("Command")).toBeDisabled();
    expect(screen.getByRole("button", { name: "Run" })).toBeDisabled();
  });
});

describe("CommandInput focus signal", () => {
  it("focuses the command box when the focus signal changes", () => {
    const { rerender } = render(
      <CommandInput state={{ type: "Idle" }} onSubmit={vi.fn()} focusSignal={0} />,
    );
    screen.getByLabelText("Command").blur(); // it starts focused (autoFocus)
    expect(screen.getByLabelText("Command")).not.toHaveFocus();

    rerender(<CommandInput state={{ type: "Idle" }} onSubmit={vi.fn()} focusSignal={1} />);

    expect(screen.getByLabelText("Command")).toHaveFocus();
  });
});
