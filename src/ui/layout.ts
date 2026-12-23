export const TWO_PANE_MIN_WIDTH = 600;

export type Layout = { twoPane: boolean; sidebarWidth: number };

/** Depends on the window's width only, never on the device: an iPad in a narrow split is one pane. */
export function layoutFor(width: number): Layout {
  if (width < TWO_PANE_MIN_WIDTH) return { twoPane: false, sidebarWidth: width };
  return { twoPane: true, sidebarWidth: Math.round(Math.min(340, Math.max(220, width * 0.34))) };
}
