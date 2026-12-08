import type { ActionResult } from "../generated/ActionResult";

interface Props {
  result: ActionResult | null;
  onClearChat?: () => void;
}

export function ResultView({ result, onClearChat }: Props) {
  if (!result) return null;
  if (result.type === "Failed") {
    return (
      <p role="alert" className="result result-failed">
        {result.reason}
      </p>
    );
  }
  if (result.type === "NeedsConfirmation") return null;
  if (result.type === "Answer") {
    // The model's text is untrusted: rendered as text only, and labelled so a claim to have
    // done something is not taken for AURION's own report.
    return (
      <section className="answer">
        <p className="answer-source">From the cloud model (Groq)</p>
        <p className="result result-ok answer-text">{result.text}</p>
        {onClearChat && (
          <button type="button" onClick={onClearChat}>
            Clear chat
          </button>
        )}
      </section>
    );
  }
  return <p className="result result-ok">{result.message}</p>;
}
