import { useState, type FormEvent } from "react";
import type { AssistantState } from "../generated/AssistantState";

interface Props {
  state: AssistantState;
  onSubmit: (text: string) => void;
}

export function CommandInput({ state, onSubmit }: Props) {
  const [text, setText] = useState("");
  const busy = state.type === "Processing";

  function handleSubmit(event: FormEvent) {
    event.preventDefault();
    const trimmed = text.trim();
    if (!trimmed) return;
    onSubmit(trimmed);
    setText("");
  }

  return (
    <form onSubmit={handleSubmit} className="command-form">
      <label htmlFor="command">Command</label>
      <input
        id="command"
        value={text}
        onChange={(e) => setText(e.target.value)}
        disabled={busy}
        placeholder="e.g. open notepad"
        autoComplete="off"
        autoFocus
      />
      <button type="submit" disabled={busy}>
        Run
      </button>
    </form>
  );
}
