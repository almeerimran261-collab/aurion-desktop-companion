import { CancelButton } from "./components/CancelButton";
import { CommandInput } from "./components/CommandInput";
import { ResultView } from "./components/ResultView";
import { StateBadge } from "./components/StateBadge";
import { useAssistant } from "./hooks/useAssistant";

export function App() {
  const { state, lastResult, submit, cancel } = useAssistant();
  return (
    <main className="panel">
      <header>
        <h1>AURION</h1>
        <StateBadge state={state} />
      </header>
      <CommandInput state={state} onSubmit={submit} />
      <CancelButton state={state} onCancel={cancel} />
      <ResultView result={lastResult} />
    </main>
  );
}
