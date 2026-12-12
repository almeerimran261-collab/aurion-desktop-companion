import type { SortStep } from "./sorting";

/** A word for each marked bar, so that colour is never the only sign. */
function markOf(step: SortStep, position: number): { name: string; label: string } | null {
  if (step.active.includes(position)) {
    return step.kind === "swap"
      ? { name: "swap", label: "Swap" }
      : { name: "compare", label: "Compare" };
  }
  return step.sorted.includes(position) ? { name: "sorted", label: "Sorted" } : null;
}

export function SortView({ step }: { step: SortStep }) {
  const largest = Math.max(1, ...step.values);
  // With many bars the words are written downwards, so that neighbours do not overlap.
  const crowded = step.values.length > 10;
  return (
    <ol className={crowded ? "bars bars-crowded" : "bars"} aria-label="Numbers being sorted">
      {step.values.map((value, position) => {
        const mark = markOf(step, position);
        return (
          <li key={position} className={mark ? `bar bar-${mark.name}` : "bar"}>
            <span className="bar-value">{value}</span>
            <span className="bar-track">
              <span className="bar-fill" style={{ height: `${(value / largest) * 100}%` }} />
            </span>
            <span className="bar-mark">{mark?.label}</span>
          </li>
        );
      })}
    </ol>
  );
}
