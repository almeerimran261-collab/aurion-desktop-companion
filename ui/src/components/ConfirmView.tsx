import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { Confirmation } from "../generated/Confirmation";

interface Props {
  confirmation: Confirmation;
  onAnswer: (yes: boolean) => void;
}

/**
 * The question before an installed system tool or installer is opened, however it was asked
 * for. Give it `key={confirmation.id}` so a new question starts unanswered with No focused.
 */
export function ConfirmView({ confirmation, onAnswer }: Props) {
  const [answered, setAnswered] = useState(false);
  const noRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    noRef.current?.focus();
  }, []);

  function answer(yes: boolean) {
    setAnswered(true);
    onAnswer(yes);
  }

  // A held Enter must not click a button that happens to get the focus.
  function ignoreRepeat(event: KeyboardEvent) {
    if (event.repeat) event.preventDefault();
  }

  return (
    <section className="confirm" aria-labelledby="confirm-question">
      <p id="confirm-question" className="confirm-question">
        {confirmation.question}
      </p>
      <p className="confirm-detail">{confirmation.detail}</p>
      <div className="confirm-buttons">
        <button type="button" disabled={answered} onClick={() => answer(true)} onKeyDown={ignoreRepeat}>
          Yes
        </button>
        <button
          ref={noRef}
          type="button"
          disabled={answered}
          onClick={() => answer(false)}
          onKeyDown={ignoreRepeat}
        >
          No
        </button>
      </div>
    </section>
  );
}
