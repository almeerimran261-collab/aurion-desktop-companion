import { useCallback, useEffect, useState } from "react";
import type { ActionResult } from "../generated/ActionResult";
import type { AssistantState } from "../generated/AssistantState";
import * as api from "../tauriApi";

export interface UseAssistant {
  state: AssistantState;
  lastResult: ActionResult | null;
  submit: (text: string) => Promise<void>;
  cancel: () => Promise<void>;
  /** Increments each time the global shortcut asks the input to take focus. */
  focusSignal: number;
}

export function useAssistant(): UseAssistant {
  const [state, setState] = useState<AssistantState>({ type: "Idle" });
  const [lastResult, setLastResult] = useState<ActionResult | null>(null);
  const [focusSignal, setFocusSignal] = useState(0);

  useEffect(() => {
    let unsubscribe: (() => void) | undefined;
    let disposed = false;
    api
      .onAssistantEvent((event) => {
        if (event.type === "StateChanged") setState(event.state);
        if (event.type === "Finished") setLastResult(event.result);
      })
      .then((fn) => {
        if (disposed) fn();
        else unsubscribe = fn;
      })
      .catch((err: unknown) => setLastResult(failure(err)));
    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, []);

  useEffect(() => {
    let unsubscribe: (() => void) | undefined;
    let disposed = false;
    api
      .onFocusInput(() => setFocusSignal((n) => n + 1))
      .then((fn) => {
        if (disposed) fn();
        else unsubscribe = fn;
      })
      .catch((err: unknown) => setLastResult(failure(err)));
    return () => {
      disposed = true;
      unsubscribe?.();
    };
  }, []);

  const submit = useCallback(async (text: string) => {
    try {
      setLastResult(await api.submitCommand(text));
    } catch (err) {
      setLastResult(failure(err));
    }
  }, []);

  const cancel = useCallback(async () => {
    try {
      await api.cancel();
    } catch (err) {
      setLastResult(failure(err));
    }
  }, []);

  return { state, lastResult, submit, cancel, focusSignal };
}

function failure(err: unknown): ActionResult {
  return { type: "Failed", reason: err instanceof Error ? err.message : String(err) };
}
