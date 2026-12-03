import { useEffect } from "react";
import { CancelButton } from "./components/CancelButton";
import { CommandInput } from "./components/CommandInput";
import { ResultView } from "./components/ResultView";
import { StateBadge } from "./components/StateBadge";
import { useAssistant } from "./hooks/useAssistant";
import * as api from "./tauriApi";

export function App() {
  const { state, lastResult, submit, cancel, focusSignal } = useAssistant();

  // Escape stops a running command; when nothing is running it hides the window.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      if (state.type === "Processing") void cancel();
      else void api.hideWindow().catch(() => undefined);
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [state, cancel]);
  return (
    <main className="panel">
      <header>
        <h1>AURION</h1>
        <StateBadge state={state} />
      </header>
      <CommandInput state={state} onSubmit={submit} focusSignal={focusSignal} />
      <CancelButton state={state} onCancel={cancel} />
      <ResultView result={lastResult} />
    </main>
  );
}
