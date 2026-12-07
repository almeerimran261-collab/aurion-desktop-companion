import type { ActionResult } from "../generated/ActionResult";

export function ResultView({ result }: { result: ActionResult | null }) {
  if (!result) return null;
  if (result.type === "Failed") {
    return (
      <p role="alert" className="result result-failed">
        {result.reason}
      </p>
    );
  }
  if (result.type === "NeedsConfirmation") return null;
  return (
    <p className="result result-ok">
      {result.type === "Answer" ? result.text : result.message}
    </p>
  );
}
