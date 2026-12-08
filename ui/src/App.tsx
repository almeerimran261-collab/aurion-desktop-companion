import { useEffect, useState } from "react";
import { CancelButton } from "./components/CancelButton";
import { CommandInput } from "./components/CommandInput";
import { ConfirmView } from "./components/ConfirmView";
import { MicIndicator } from "./components/MicIndicator";
import { ResultView } from "./components/ResultView";
import { SettingsView } from "./components/SettingsView";
import { StateBadge } from "./components/StateBadge";
import { useAssistant } from "./hooks/useAssistant";
import * as api from "./tauriApi";

export function App() {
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
  const [showSettings, setShowSettings] = useState(false);
  const [startupWarning, setStartupWarning] = useState<string | null>(null);

  // Tell the user up front if their settings file was damaged or the shortcut is unavailable.
  useEffect(() => {
    api
      .getSettings()
      .then((snapshot) => setStartupWarning(snapshot.warning))
      .catch(() => undefined);
  }, []);

  // Escape stops whatever is running (recording, recognition, command, speech) or drops an
  // open question; when nothing is running it hides the window.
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

  const question = pending && (
    <ConfirmView key={pending.id} confirmation={pending} onAnswer={(yes) => void answer(yes)} />
  );

  if (showSettings) {
    return (
      <main className="panel">
        {question}
        <SettingsView
          onChatCleared={forgetAnswer}
          onClose={() => {
            setShowSettings(false);
            setStartupWarning(null);
          }}
        />
      </main>
    );
  }

  return (
    <main className="panel">
      <header>
        <h1>AURION</h1>
        <StateBadge state={state} />
        <button type="button" onClick={() => setShowSettings(true)}>
          Settings
        </button>
      </header>
      <MicIndicator state={state} />
      {startupWarning && (
        <p role="status" className="result result-failed">
          {startupWarning}
        </p>
      )}
      <CommandInput state={state} onSubmit={submit} focusSignal={focusSignal} />
      <CancelButton state={state} onCancel={cancel} />
      {question}
      {!pending && <ResultView result={lastResult} onClearChat={() => void clearChat()} />}
    </main>
  );
}
