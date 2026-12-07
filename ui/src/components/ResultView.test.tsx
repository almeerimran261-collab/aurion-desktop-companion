import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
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

  it("renders nothing while a confirmation is pending", () => {
    const { container } = render(<ResultView result={{ type: "NeedsConfirmation" }} />);

    expect(container).toBeEmptyDOMElement();
  });

  it("renders nothing before any command has run", () => {
    const { container } = render(<ResultView result={null} />);

    expect(container).toBeEmptyDOMElement();
  });
});
