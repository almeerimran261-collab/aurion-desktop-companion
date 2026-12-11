import { useEffect } from "react";
import { CancelButton } from "../components/CancelButton";
import { CommandInput } from "../components/CommandInput";
import { ConfirmView } from "../components/ConfirmView";
import { MicIndicator } from "../components/MicIndicator";
import { ResultView } from "../components/ResultView";
import { useAssistant } from "../hooks/useAssistant";
import * as api from "../tauriApi";
import { islandMode } from "./mode";

/** The small always-on-top island: one view per mode (see `islandMode`). */
export function Island() {
  const {
    state,
    lastResult,
    submit,
    cancel,
    pending,
    answer,
    clearChat,
    forgetAnswer,
    focusSignal,
  } = useAssistant();
  const mode = islandMode({ state, result: lastResult, pending, warning: null });

  // Clearing the chat from the Settings window also removes the answer shown here.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    api
      .onChatCleared(forgetAnswer)
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [forgetAnswer]);

  // Escape stops whatever is running (recording, recognition, command, speech) or drops an
  // open question; when nothing is running it hides the window. (Task 6 moves this into the
  // island's lifecycle hook.)
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      if (
        state.type === "Listening" ||
        state.type === "Processing" ||
        state.type === "Speaking" ||
        state.type === "Confirming"
      )
        void cancel();
      else void api.hideWindow().catch(() => undefined);
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [state, cancel]);

  return (
    <main className="island-root" data-mode={mode}>
      {mode === "typing" && (
        <div className="island-row">
          <CommandInput state={state} onSubmit={submit} focusSignal={focusSignal} />
          <button
            type="button"
            className="island-settings"
            aria-label="Settings"
            title="Settings"
            onClick={() => void api.openSettings().catch(() => undefined)}
          >
            ⚙
          </button>
        </div>
      )}
      {mode === "listening" && (
        <div className="island-row">
          <MicIndicator state={state} />
          <CancelButton state={state} onCancel={cancel} />
        </div>
      )}
      {mode === "working" && (
        <div className="island-row">
          <p className="island-note">Working…</p>
          <CancelButton state={state} onCancel={cancel} />
        </div>
      )}
      {mode === "speaking" && (
        <div className="island-row">
          <MicIndicator state={state} />
          <CancelButton state={state} onCancel={cancel} />
        </div>
      )}
      {(mode === "done" || mode === "failed" || mode === "answer") && (
        <div className="island-scroll">
          <ResultView result={lastResult} onClearChat={() => void clearChat()} />
        </div>
      )}
      {mode === "question" && pending && (
        <ConfirmView key={pending.id} confirmation={pending} onAnswer={(yes) => void answer(yes)} />
      )}
    </main>
  );
}
