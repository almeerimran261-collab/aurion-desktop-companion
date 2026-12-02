import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { CancelButton } from "./CancelButton";

describe("CancelButton", () => {
  it("calls cancel when clicked while the assistant is busy", async () => {
    const onCancel = vi.fn();
    render(<CancelButton state={{ type: "Processing" }} onCancel={onCancel} />);

    await userEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalledOnce();
  });

  it("is not shown while Idle", () => {
    render(<CancelButton state={{ type: "Idle" }} onCancel={vi.fn()} />);

    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
  });
});
