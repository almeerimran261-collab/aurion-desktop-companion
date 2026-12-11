import { useEffect, useRef, type RefObject } from "react";
import * as api from "../tauriApi";
import { isIdle, type IslandMode } from "./mode";

/** How long a finished result stays before the island hides itself. */
const DONE_VISIBLE_MS = 4000;

interface Input {
  mode: IslandMode;
  cancel: () => Promise<void>;
  forgetAnswer: () => void;
  rootRef: RefObject<HTMLElement | null>;
  /** Called whenever the island hides itself (timer, blur or Escape). */
  onHide?: () => void;
}

/** The island's timers, focus rules, Escape key, size reporting and chat-cleared event. */
export function useIslandLifecycle({ mode, cancel, forgetAnswer, rootRef, onHide }: Input): void {
  const modeRef = useRef(mode);
  const cancelRef = useRef(cancel);
  const forgetRef = useRef(forgetAnswer);
  const onHideRef = useRef(onHide);
  /** The island has received focus since it was last shown. */
  const hadFocus = useRef(false);
  useEffect(() => {
    modeRef.current = mode;
    cancelRef.current = cancel;
    forgetRef.current = forgetAnswer;
    onHideRef.current = onHide;
  });

  // Every hide this hook causes goes through here.
  const hide = useRef(() => {
    hadFocus.current = false;
    void api.hideWindow().catch(() => undefined);
    onHideRef.current?.();
  }).current;

  // A finished result goes away by itself; any other mode cancels the timer.
  useEffect(() => {
    if (mode !== "done") return;
    const timer = setTimeout(hide, DONE_VISIBLE_MS);
    return () => clearTimeout(timer);
  }, [mode, hide]);

  // Losing focus hides an idle island, but only one that had focus in the first place.
  useEffect(() => {
    const onFocus = () => {
      hadFocus.current = true;
    };
    const onBlur = () => {
      if (hadFocus.current && isIdle(modeRef.current)) hide();
    };
    window.addEventListener("focus", onFocus);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("blur", onBlur);
    };
  }, [hide]);

  // Escape stops whatever is running or drops an open question; otherwise it hides.
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (event.key !== "Escape") return;
      const current = modeRef.current;
      if (
        current === "listening" ||
        current === "working" ||
        current === "speaking" ||
        current === "question"
      )
        void cancelRef.current();
      else hide();
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [hide]);

  // Tell the backend how tall the content is, once per distinct height.
  useEffect(() => {
    const root = rootRef.current;
    if (!root || typeof ResizeObserver === "undefined") return;
    let last = -1;
    const observer = new ResizeObserver((entries) => {
      const entry = entries[entries.length - 1];
      if (!entry) return;
      const height = Math.ceil(entry.borderBoxSize?.[0]?.blockSize ?? entry.contentRect.height);
      if (height === last) return;
      last = height;
      void api.resizeIsland(height).catch(() => undefined);
    });
    observer.observe(root);
    return () => observer.disconnect();
  }, [rootRef]);

  // Clearing the chat from the Settings window also removes the answer shown here.
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    api
      .onChatCleared(() => forgetRef.current())
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);
}
