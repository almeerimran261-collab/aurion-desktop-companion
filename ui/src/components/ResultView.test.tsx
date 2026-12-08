import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { ResultView } from "./ResultView";

describe("ResultView", () => {
  it("shows the failure reason as an alert", () => {
    render(
      <ResultView result={{ type: "Failed", reason: "Couldn't open x: not found" }} />,
    );

    expect(screen.getByRole("alert")).toHaveTextContent("Couldn't open x: not found");
  });

  it("shows the success message without an alert", () => {
    render(<ResultView result={{ type: "Ok", message: "Launched notepad.exe" }} />);

    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("Launched notepad.exe")).toBeInTheDocument();
  });

  it("shows an answer as plain text without an alert", () => {
    render(<ResultView result={{ type: "Answer", text: "Paris." }} />);

    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByText("Paris.")).toHaveClass("result", "result-ok");
  });

  it("labels an answer as coming from the cloud model", () => {
    render(<ResultView result={{ type: "Answer", text: "Paris." }} />);

    expect(screen.getByText("From the cloud model (Groq)")).toBeInTheDocument();
  });

  it("does not label AURION's own messages as the cloud model's", () => {
    render(<ResultView result={{ type: "Ok", message: "Done" }} onClearChat={vi.fn()} />);

    expect(screen.queryByText("From the cloud model (Groq)")).toBeNull();
    expect(screen.queryByRole("button", { name: "Clear chat" })).toBeNull();
  });

  it("renders markup in an answer literally, with no link", () => {
    const text = '<a href="x">y</a> https://example.com';
    const { container } = render(<ResultView result={{ type: "Answer", text }} />);

    expect(screen.getByText(text)).toBeInTheDocument();
    expect(container.querySelector("a")).toBeNull();
  });

  it("offers Clear chat under an answer", async () => {
    const onClearChat = vi.fn();
    render(<ResultView result={{ type: "Answer", text: "Paris." }} onClearChat={onClearChat} />);

    await userEvent.click(screen.getByRole("button", { name: "Clear chat" }));

    expect(onClearChat).toHaveBeenCalledTimes(1);
  });

  it("renders nothing while a confirmation is pending", () => {
    const { container } = render(<ResultView result={{ type: "NeedsConfirmation" }} />);

    expect(container).toBeEmptyDOMElement();
  });

  it("renders nothing before any command has run", () => {
    const { container } = render(<ResultView result={null} />);

    expect(container).toBeEmptyDOMElement();
  });
});
