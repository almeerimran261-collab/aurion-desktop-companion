import { useCallback, useEffect, useMemo, useState, type FormEvent } from "react";
import type { VisualizerView } from "../generated/VisualizerView";
import { getVisualizerView, onVisualizerView } from "../tauriApi";
import { parseNumbers } from "./input";
import { listSteps, type ListNode, type ListOp, type ListStep } from "./list";
import { ListView } from "./ListView";
import { Player } from "./Player";
import { sortSteps, type SortMethod } from "./sorting";
import { SortView } from "./SortView";
import { usePlayer } from "./usePlayer";

const METHOD_NAMES: Record<SortMethod, string> = {
  bubble: "Bubble sort",
  selection: "Selection sort",
  insertion: "Insertion sort",
};
const START_VALUES = [29, 10, 14, 37, 13, 5];

const START_NODES: ListNode[] = [
  { id: 1, value: 12 },
  { id: 2, value: 7 },
  { id: 3, value: 25 },
];

interface ListState {
  nodes: ListNode[];
  nextId: number;
  steps: ListStep[];
}

const START_LIST: ListState = {
  nodes: START_NODES,
  nextId: START_NODES.length + 1,
  steps: [
    { nodes: START_NODES, detached: null, current: null, message: "Choose what to do with the list." },
  ],
};

/** The visualizer window: sorting and a linked list, one step at a time. */
export function Visualizer() {
  const [view, setView] = useState<VisualizerView>("bubble");
  // The method the Sorting tab goes back to.
  const [method, setMethod] = useState<SortMethod>("bubble");
  const [error, setError] = useState<string | null>(null);

  const [numbers, setNumbers] = useState(START_VALUES.join(", "));
  const [values, setValues] = useState(START_VALUES);
  const [list, setList] = useState(START_LIST);
  const [value, setValue] = useState("8");
  const [position, setPosition] = useState("1");

  const select = useCallback((next: VisualizerView) => {
    setView(next);
    if (next !== "linkedList") setMethod(next);
    setError(null);
  }, []);

  useEffect(() => {
    let alive = true;
    // An event is newer than the answer to the request, so it wins.
    let told = false;
    const failed = (err: unknown) => {
      const reason = err instanceof Error ? err.message : String(err);
      if (alive) setError(`Could not read which view to show: ${reason}`);
    };
    const subscription = onVisualizerView((next) => {
      told = true;
      if (alive) select(next);
    });
    // Listen first, so that a change made while asking is not lost.
    subscription
      .catch(failed)
      .then(() => getVisualizerView())
      .then((next) => {
        if (alive && !told) select(next);
      })
      .catch(failed);
    return () => {
      alive = false;
      subscription.then((unlisten) => unlisten()).catch(() => {});
    };
  }, [select]);

  const sorting = view !== "linkedList";
  const sortRun = useMemo(() => sortSteps(method, values), [method, values]);
  const steps = sorting ? sortRun : list.steps;
  const player = usePlayer(steps.length, steps);
  const index = Math.min(player.index, steps.length - 1);

  const submitNumbers = (event: FormEvent) => {
    event.preventDefault();
    const parsed = parseNumbers(numbers, 2, 20);
    if (!parsed.ok) return setError(parsed.error);
    setError(null);
    setValues(parsed.values);
  };

  const randomNumbers = () => {
    const count = 5 + Math.floor(Math.random() * 6);
    const random = Array.from({ length: count }, () => Math.floor(Math.random() * 100));
    setError(null);
    setNumbers(random.join(", "));
    setValues(random);
  };

  /** Runs a list operation, or says what is wrong with the fields it needs. */
  const run = (op: ListOp["op"]) => {
    const typedValue = parseNumbers(value, 1, 1);
    const typedPosition = parseNumbers(position, 1, 1);
    const needsValue = op !== "deleteAt";
    const needsPosition = op === "insertAt" || op === "deleteAt";
    if (needsValue && !typedValue.ok) return setError(typedValue.error);
    if (needsPosition && !typedPosition.ok) {
      return setError("Type a position: a whole number, where 0 is the head.");
    }
    setError(null);
    const next = listSteps(
      list.nodes,
      {
        op,
        value: typedValue.ok ? typedValue.values[0] : 0,
        position: typedPosition.ok ? typedPosition.values[0] : 0,
      },
      list.nextId,
    );
    setList({ nodes: next.result, nextId: next.nextId, steps: next.steps });
  };

  return (
    <main className="visualizer">
      <nav className="tabs" aria-label="What to show">
        <button type="button" aria-pressed={sorting} onClick={() => select(method)}>
          Sorting
        </button>
        <button type="button" aria-pressed={!sorting} onClick={() => select("linkedList")}>
          Linked list
        </button>
      </nav>

      {sorting ? (
        <form className="inputs" onSubmit={submitNumbers}>
          <label>
            Method
            <select value={method} onChange={(e) => select(e.target.value as SortMethod)}>
              {Object.entries(METHOD_NAMES).map(([id, name]) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </label>
          <label className="inputs-wide">
            Numbers
            <input value={numbers} onChange={(e) => setNumbers(e.target.value)} />
          </label>
          <button type="submit">Use these numbers</button>
          <button type="button" onClick={randomNumbers}>
            Random
          </button>
        </form>
      ) : (
        <div className="inputs">
          <label>
            Value
            <input inputMode="numeric" value={value} onChange={(e) => setValue(e.target.value)} />
          </label>
          <label>
            Position
            <input
              inputMode="numeric"
              value={position}
              onChange={(e) => setPosition(e.target.value)}
            />
          </label>
          <button type="button" onClick={() => run("insertFront")}>
            Insert front
          </button>
          <button type="button" onClick={() => run("insertEnd")}>
            Insert end
          </button>
          <button type="button" onClick={() => run("insertAt")}>
            Insert at position
          </button>
          <button type="button" onClick={() => run("deleteAt")}>
            Delete at position
          </button>
          <button type="button" onClick={() => run("search")}>
            Search
          </button>
        </div>
      )}

      {error !== null && (
        <p role="alert" className="result result-failed">
          {error}
        </p>
      )}

      <Player player={player} length={steps.length} message={steps[index].message}>
        {sorting ? <SortView step={sortRun[index]} /> : <ListView step={list.steps[index]} />}
      </Player>
    </main>
  );
}
