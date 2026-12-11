import { useCallback, useEffect, useRef, useState } from "react";
import type { ActionResult } from "../generated/ActionResult";
import type { AssistantState } from "../generated/AssistantState";
import type { Confirmation } from "../generated/Confirmation";
import * as api from "../tauriApi";

export interface UseAssistant {
  state: AssistantState;
  lastResult: ActionResult | null;
  submit: (text: string) => Promise<void>;
  cancel: () => Promise<void>;
  /** The open question, if any. */
  pending: Confirmation | null;
  answer: (yes: boolean) => Promise<void>;
  clearChat: () => Promise<void>;
  /** Stop showing an answer, once the chat has been cleared. */
  forgetAnswer: () => void;
  /** Stop showing the last result (the island returns to the command box). */
  clearResult: () => void;
  /** Increments each time the global shortcut asks the input to take focus. */
  focusSignal: number;
}

export function useAssistant(): UseAssistant {
  const [state, setState] = useState<AssistantState>({ type: "Idle" });
  const [lastResult, setLastResult] = useState<ActionResult | null>(null);
  const [focusSignal, setFocusSignal] = useState(0);
  // The last question received. It is shown only while Confirming: events can arrive out of
  // order, and one that is too late is forgotten when the next command starts.
  const [question, setQuestion] = useState<Confirmation | null>(null);
  const pending = state.type === "Confirming" ? question : null;
  /** Moves on with every new command or cancel, so an older call's result is ignored. */
  const latest = useRef(0);
  /** The highest question id received. Ids only grow, so anything else is stale. */
  const newestQuestion = useRef(-1);

  useEffect(() => {
    let unsubscribe: (() => void) | undefined;
    let disposed = false;
    api
      .onAssistantEvent((event) => {
        if (event.type === "StateChanged") {
          setState(event.state);
          if (event.state.type !== "Confirming") setQuestion(null);
          // Push-to-talk starts a newer command than anything typed.
          if (event.state.type === "Listening") latest.current += 1;
        }
        if (
          event.type === "ConfirmRequested" &&
          event.confirmation.id > newestQuestion.current
        ) {
          newestQuestion.current = event.confirmation.id;
          setQuestion(event.confirmation);
        }
        if (event.type === "Finished") {
          setQuestion(null);
          setLastResult(event.result);
        }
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

  /** Show what a backend call returned, unless something newer has happened since. */
  const follow = useCallback(async (call: () => Promise<ActionResult>) => {
    const mine = ++latest.current;
    let result: ActionResult;
    try {
      result = await call();
    } catch (err) {
      result = failure(err);
    }
    // NeedsConfirmation is not an outcome: the question arrives as an event.
    if (mine === latest.current && result.type !== "NeedsConfirmation") setLastResult(result);
  }, []);

  const submit = useCallback(
    (text: string) => follow(() => api.submitCommand(text)),
    [follow],
  );

  const id = pending?.id;
  const answer = useCallback(
    async (yes: boolean) => {
      if (id !== undefined) await follow(() => api.answerConfirmation(id, yes));
    },
    [id, follow],
  );

  const cancel = useCallback(async () => {
    latest.current += 1;
    try {
      await api.cancel();
    } catch (err) {
      setLastResult(failure(err));
    }
  }, []);

  const forgetAnswer = useCallback(() => {
    setLastResult((shown) => (shown?.type === "Answer" ? null : shown));
  }, []);

  const clearResult = useCallback(() => setLastResult(null), []);

  const clearChat = useCallback(async () => {
    try {
      await api.clearChat();
      forgetAnswer();
    } catch (err) {
      setLastResult(failure(err));
    }
  }, [forgetAnswer]);

  return {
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
  };
}

function failure(err: unknown): ActionResult {
  return { type: "Failed", reason: err instanceof Error ? err.message : String(err) };
}
