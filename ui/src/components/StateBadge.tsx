import type { AssistantState } from "../generated/AssistantState";

/** Shows the current state as text (never colour alone). */
export function StateBadge({ state }: { state: AssistantState }) {
  return (
    <span role="status" className={`badge badge-${state.type.toLowerCase()}`}>
      {state.type}
    </span>
  );
}
