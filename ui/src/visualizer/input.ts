const MAX_VALUE = 999;

export type ParsedNumbers = { ok: true; values: number[] } | { ok: false; error: string };

/** Reads numbers split by commas or spaces. `min` and `max` limit how many there are. */
export function parseNumbers(text: string, min: number, max: number): ParsedNumbers {
  const words = text.split(/[\s,]+/).filter((word) => word !== "");
  const valid = words.every((word) => /^\d+$/.test(word) && Number(word) <= MAX_VALUE);
  if (!valid || words.length < min || words.length > max) {
    const count = min === max ? `${min}` : `${min} to ${max}`;
    const noun = max === 1 ? "number" : "numbers";
    return { ok: false, error: `Type ${count} whole ${noun} from 0 to ${MAX_VALUE}.` };
  }
  return { ok: true, values: words.map(Number) };
}
