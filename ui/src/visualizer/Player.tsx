import { useEffect, type ReactNode } from "react";
import { SPEEDS, type Speed, type usePlayer } from "./usePlayer";

interface Props {
  player: ReturnType<typeof usePlayer>;
  length: number;
  message: string;
  /** The drawing of the current step. */
  children: ReactNode;
}

/** Keys pressed in these belong to the field, not to the player. */
const FIELDS = "input, textarea, select, [contenteditable]";

/** One step: the drawing, its sentence and the playback controls (also Space, Left, Right). */
export function Player({ player, length, message, children }: Props) {
  const { toggle, back, forward } = player;

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.ctrlKey || event.altKey || event.metaKey) return;
      const target = event.target instanceof Element ? event.target : document.body;
      if (target.closest(FIELDS)) return;
      if (event.key === " ") {
        // Other buttons keep Space. On a player button it means play or pause, because a
        // clicked button keeps the focus.
        if (target.closest("button") && !target.closest(".player-controls")) return;
        event.preventDefault();
        if (!event.repeat) toggle();
      } else if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        (event.key === "ArrowLeft" ? back : forward)();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [toggle, back, forward]);

  return (
    <section className="player">
      <div className="stage">{children}</div>
      <p className="step-message" aria-live="polite">
        {message}
      </p>
      <div className="player-controls">
        <button type="button" onClick={player.restart}>
          Restart
        </button>
        <button type="button" onClick={back}>
          Step back
        </button>
        <button type="button" onClick={toggle}>
          {player.playing ? "Pause" : "Play"}
        </button>
        <button type="button" onClick={forward}>
          Step forward
        </button>
        <button type="button" onClick={player.end}>
          Jump to end
        </button>
        <label>
          Speed
          <select
            value={player.speed}
            onChange={(e) => player.setSpeed(Number(e.target.value) as Speed)}
          >
            {SPEEDS.map((speed) => (
              <option key={speed} value={speed}>
                {speed}x
              </option>
            ))}
          </select>
        </label>
        <span className="step-count">
          Step {player.index + 1} of {length}
        </span>
      </div>
    </section>
  );
}
