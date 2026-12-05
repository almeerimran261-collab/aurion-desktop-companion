import { useEffect, useState } from "react";
import { CancelButton } from "./components/CancelButton";
import { CommandInput } from "./components/CommandInput";
import { MicIndicator } from "./components/MicIndicator";
import { ResultView } from "./components/ResultView";
import { SettingsView } from "./components/SettingsView";
import { StateBadge } from "./components/StateBadge";
import { useAssistant } from "./hooks/useAssistant";
import * as api from "./tauriApi";

export function App() {
  const { state, lastResult, submit, cancel, focusSignal } = useAssistant();
  const [showSettings, setShowSettings] = useState(false);
  const [startupWarning, setStartupWarning] = useState<string | null>(null);

  // Tell the user up front if their settings file was damaged or the shortcut is unavailable.
  useEffect(() => {
    api
      .getSettings()
      .then((snapshot) => setStartupWarning(snapshot.warning))
      .catch(() => undefined);
  }, []);

  // Escape stops whatever is running (recording, recognition, command, speech); when nothing
  // is running it hides the window.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      if (
        state.type === "Listening" ||
        state.type === "Processing" ||
        state.type === "Speaking"
      )
        void cancel();
      else void api.hideWindow().catch(() => undefined);
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [state, cancel]);
  if (showSettings) {
    return (
      <main className="panel">
        <SettingsView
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
      <ResultView result={lastResult} />
    </main>
  );
}
