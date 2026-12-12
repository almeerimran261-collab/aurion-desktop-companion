/** CSS variable holding the tallest the island's scroll area may be, from the screen. */
export const MAX_HEIGHT_VAR = "--island-max-height";

/** Share of the screen the island may use; matches `MAX_HEIGHT_PERCENT` in `island.rs`. */
const MAX_HEIGHT_SHARE = 0.6;

/**
 * The island's height cap in CSS pixels, from the SCREEN's available height. Inside the island
 * `vh` is the island window's own height, which is only as tall as its content, so a `vh`
 * cap would shrink to nothing. `null` when the screen height is unknown.
 */
export function islandMaxHeight(availHeight: number): number | null {
  if (!Number.isFinite(availHeight) || availHeight <= 0) return null;
  return Math.floor(availHeight * MAX_HEIGHT_SHARE);
}

/** Set `MAX_HEIGHT_VAR` on `root` from `screen`; leaves the CSS fallback when unknown. */
export function applyIslandMaxHeight(
  root: HTMLElement,
  screen: Pick<Screen, "availHeight"> = window.screen,
): void {
  const height = islandMaxHeight(screen.availHeight);
  if (height === null) root.style.removeProperty(MAX_HEIGHT_VAR);
  else root.style.setProperty(MAX_HEIGHT_VAR, `${height}px`);
}
