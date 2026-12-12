import { useCallback, useEffect, useState } from "react";

export type Speed = 0.5 | 1 | 2;
export const SPEEDS: Speed[] = [0.5, 1, 2];
/** Time for one step at speed 1. */
const STEP_MS = 900;

interface State {
  key: unknown;
  index: number;
  playing: boolean;
}

/**
 * Where playback is in `length` steps. A new `resetKey` stops it and goes back to the first
 * step; the speed is kept.
 */
export function usePlayer(length: number, resetKey: unknown) {
  const [state, setState] = useState<State>(() => ({ key: resetKey, index: 0, playing: false }));
  const [speed, setSpeed] = useState<Speed>(1);
  const last = length - 1;

  let current = state;
  if (!Object.is(state.key, resetKey)) {
    // Changed during render, so the old position is never drawn against the new steps.
    current = { key: resetKey, index: 0, playing: false };
    setState(current);
  }
  const { playing } = current;

  useEffect(() => {
    if (!playing) return;
    const timer = setInterval(() => {
      setState((s) => {
        const index = Math.min(s.index + 1, last);
        return { ...s, index, playing: s.playing && index < last };
      });
    }, STEP_MS / speed);
    return () => clearInterval(timer);
  }, [playing, speed, last]);

  /** Stops playback and goes to the step that `to` picks. */
  const goTo = useCallback(
    (to: (index: number) => number) =>
      setState((s) => ({ ...s, playing: false, index: Math.max(0, Math.min(to(s.index), last)) })),
    [last],
  );

  const toggle = useCallback(() => {
    setState((s) => {
      if (s.playing) return { ...s, playing: false };
      if (last === 0) return s;
      return { ...s, playing: true, index: s.index >= last ? 0 : s.index };
    });
  }, [last]);

  return {
    index: current.index,
    playing,
    speed,
    setSpeed,
    toggle,
    back: useCallback(() => goTo((i) => i - 1), [goTo]),
    forward: useCallback(() => goTo((i) => i + 1), [goTo]),
    restart: useCallback(() => goTo(() => 0), [goTo]),
    end: useCallback(() => goTo(() => last), [goTo, last]),
  };
}
