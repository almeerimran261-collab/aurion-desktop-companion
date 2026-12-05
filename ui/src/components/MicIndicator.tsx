import type { AssistantState } from "../generated/AssistantState";

/**
 * Privacy: the user must always see when the microphone is on. Shown only while Listening;
 * a quieter note while Speaking; nothing otherwise.
 */
export function MicIndicator({ state }: { state: AssistantState }) {
  if (state.type === "Listening") {
    const text = "Microphone is on. Release the key to send.";
    return (
      <div role="status" aria-label={text} className="mic-indicator mic-on">
        <span className="mic-dot" aria-hidden="true" />
        <span>{text}</span>
      </div>
    );
  }
  if (state.type === "Speaking") {
    return <p className="mic-indicator mic-speaking">Speaking...</p>;
  }
  return null;
}
