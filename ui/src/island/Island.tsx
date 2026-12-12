import { useCallback, useEffect, useRef, useState } from "react";
import { CancelButton } from "../components/CancelButton";
import { CommandInput } from "../components/CommandInput";
import { ConfirmView } from "../components/ConfirmView";
import { MicIndicator } from "../components/MicIndicator";
import { ResultView } from "../components/ResultView";
import { useAssistant } from "../hooks/useAssistant";
import * as api from "../tauriApi";
import { applyIslandMaxHeight } from "./maxHeight";
import { islandMode, showsWarning } from "./mode";
import { useIslandLifecycle } from "./useIslandLifecycle";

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
    clearResult,
    focusSignal,
  } = useAssistant();

  // A settings-file or shortcut warning found at start shows above the command box until the
  // next command, Escape or a hide. A summon does not clear it: that is when it is first seen.
  const [warning, setWarning] = useState<string | null>(null);
  useEffect(() => {
    let disposed = false;
    api
      .getSettings()
      .then((snapshot) => {
        if (!disposed) setWarning(snapshot.warning);
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
    };
  }, []);

  const mode = islandMode({ state, result: lastResult, pending });
  const rootRef = useRef<HTMLElement>(null);

  // Whenever the island hides, what it showed is forgotten so it comes back to the command box.
  const onHide = useCallback(() => {
    setWarning(null);
    clearResult();
  }, [clearResult]);

  useIslandLifecycle({ mode, state, cancel, forgetAnswer, rootRef, onHide });

  // The scroll cap comes from the screen, not from the island window (see `maxHeight.ts`).
  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    const apply = () => applyIslandMaxHeight(root);
    apply();
    window.addEventListener("resize", apply);
    return () => window.removeEventListener("resize", apply);
  }, []);

  // Summoned again: drop the old result, but never an open question or a running state, and
  // keep a start-up warning (the first summon after an autostart is when it is seen).
  const modeNow = useRef(mode);
  modeNow.current = mode;
  useEffect(() => {
    if (focusSignal === 0) return;
    const current = modeNow.current;
    if (current === "typing" || current === "done" || current === "failed" || current === "answer")
    {
      clearResult();
    }
  }, [focusSignal, clearResult]);

  const submitCommand = useCallback(
    (text: string) => {
      setWarning(null);
      return submit(text);
    },
    [submit],
  );

  return (
    <main ref={rootRef} className="island-root" data-mode={mode}>
      {showsWarning(mode) && warning !== null && (
        <p role="alert" className="island-warning">
          {warning}
        </p>
      )}
      {mode === "typing" && (
        <div className="island-row">
          <CommandInput state={state} onSubmit={submitCommand} focusSignal={focusSignal} />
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
