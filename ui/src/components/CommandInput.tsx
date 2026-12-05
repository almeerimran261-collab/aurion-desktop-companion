import { useEffect, useRef, useState, type FormEvent } from "react";
import type { AssistantState } from "../generated/AssistantState";

interface Props {
  state: AssistantState;
  onSubmit: (text: string) => void;
  /** Each change focuses and selects the input (used when summoned by the shortcut). */
  focusSignal?: number;
}

export function CommandInput({ state, onSubmit, focusSignal }: Props) {
  const [text, setText] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (focusSignal) {
      inputRef.current?.focus();
      inputRef.current?.select();
    }
  }, [focusSignal]);
  // A typed command can not run over an open microphone.
  const busy = state.type === "Processing" || state.type === "Listening";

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
        ref={inputRef}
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
