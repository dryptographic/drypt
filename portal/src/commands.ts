/**
 * The command palette's vocabulary: the screens you can jump to plus the
 * actions you can run from anywhere. Kept apart from the shell so the list
 * and each action's dispatch can be tested without booting the app.
 */

import type { PaletteItem } from "./palette.ts";

/** A screen destination, as the shell defines it. */
export type ScreenDestination = {
  id: string;
  label: string;
  group: string;
};

/** One palette action: what it reads as and what it does. */
export type PaletteAction = {
  id: string;
  label: string;
  /** Runs the action and returns the sentence to announce, if any. */
  run: () => Promise<string | null> | string | null;
};

/** The palette's items: every screen, then every action. */
export function paletteItems(
  screens: ScreenDestination[],
  actions: PaletteAction[],
): PaletteItem[] {
  return [
    ...screens.map((screen) => ({
      id: `screen:${screen.id}`,
      label: screen.label,
      group: screen.group,
    })),
    ...actions.map((action) => ({
      id: action.id,
      label: action.label,
      group: "Action",
    })),
  ];
}

export type PaletteDeps = {
  screens: ScreenDestination[];
  actions: PaletteAction[];
  navigate: (hash: string) => void;
};

/**
 * What picking an item means: a screen navigates, an action runs and its
 * sentence is returned so the caller can announce it. Unknown ids do nothing.
 */
export async function pickPaletteItem(item: PaletteItem, deps: PaletteDeps): Promise<string | null> {
  if (item.id.startsWith("screen:")) {
    const screen = deps.screens.find((candidate) => `screen:${candidate.id}` === item.id);
    if (screen) deps.navigate(`#/${screen.id}`);
    return null;
  }
  const action = deps.actions.find((candidate) => candidate.id === item.id);
  if (!action) return null;
  try {
    return (await action.run()) ?? null;
  } catch (error) {
    return error instanceof Error ? error.message : String(error);
  }
}
