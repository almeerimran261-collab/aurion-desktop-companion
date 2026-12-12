export type SortMethod = "bubble" | "selection" | "insertion";

export interface SortStep {
  values: number[];
  /** Positions being compared or swapped. */
  active: number[];
  /** Positions that hold their final value. */
  sorted: number[];
  kind: "start" | "compare" | "swap" | "done";
  message: string;
}

/** The list being sorted and the steps recorded so far. */
class Recorder {
  readonly values: number[];
  readonly steps: SortStep[] = [];
  sorted: number[] = [];

  constructor(input: number[]) {
    this.values = [...input];
    this.add("start", [], "Start with these numbers.");
  }

  add(kind: SortStep["kind"], active: number[], message: string): void {
    this.steps.push({ kind, active, message, values: [...this.values], sorted: [...this.sorted] });
  }

  /** Records the question "is the left one bigger?" and returns the answer. */
  isBigger(left: number, right: number): boolean {
    const a = this.values[left];
    const b = this.values[right];
    this.add("compare", [left, right], `Is ${a} bigger than ${b}? ${a > b ? "Yes" : "No"}.`);
    return a > b;
  }

  swap(left: number, right: number): void {
    const a = this.values[left];
    const b = this.values[right];
    this.values[left] = b;
    this.values[right] = a;
    this.add("swap", [left, right], `Swap ${a} and ${b}.`);
  }
}

function bubble(run: Recorder): void {
  for (let end = run.values.length - 1; end > 0; end--) {
    let swapped = false;
    for (let i = 0; i < end; i++) {
      if (run.isBigger(i, i + 1)) {
        run.swap(i, i + 1);
        swapped = true;
      }
    }
    // A pass with no swaps means everything is already in order.
    if (!swapped) return;
    run.sorted = [end, ...run.sorted];
  }
}

function selection(run: Recorder): void {
  for (let i = 0; i < run.values.length - 1; i++) {
    let smallest = i;
    for (let j = i + 1; j < run.values.length; j++) {
      if (run.isBigger(smallest, j)) smallest = j;
    }
    if (smallest !== i) run.swap(i, smallest);
    run.sorted = [...run.sorted, i];
  }
}

function insertion(run: Recorder): void {
  for (let i = 1; i < run.values.length; i++) {
    for (let j = i; j > 0 && run.isBigger(j - 1, j); j--) run.swap(j - 1, j);
  }
}

const methods = { bubble, selection, insertion };

export function sortSteps(method: SortMethod, input: number[]): SortStep[] {
  const run = new Recorder(input);
  methods[method](run);
  run.sorted = run.values.map((_, i) => i);
  run.add("done", [], "Done. The numbers are sorted.");
  return run.steps;
}
