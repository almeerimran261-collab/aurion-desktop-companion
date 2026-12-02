import type { AssistantState } from "../generated/AssistantState";

interface Props {
  state: AssistantState;
  onCancel: () => void;
}

/** Visible whenever the assistant is doing something, so it can always be stopped. */
export function CancelButton({ state, onCancel }: Props) {
  if (state.type === "Idle") return null;
  return (
    <button type="button" className="cancel" onClick={onCancel}>
      Cancel
    </button>
  );
}
