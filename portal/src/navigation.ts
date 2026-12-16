/**
 * Back and forward between screens, the way a native app remembers them.
 *
 * A link click is a new destination: it opens at the top and discards the
 * forward branch. Going back (swipe, keys, or the browser's own button)
 * restores the scroll position you left, and forward returns you to it.
 * The stacks are in memory and capped, so a long session cannot grow them
 * without bound.
 */

export type NavEntry = { hash: string; scrollY: number };

/** Where to go, and where to scroll: null means open at the top. */
export type NavResult = { hash: string; scroll: number | null };

export type NavDirection = "back" | "forward";

export type Navigation = {
  current(): NavEntry;
  can(direction: NavDirection): boolean;
  /** A hashchange: a link click, or the browser's own back/forward button. */
  arrive(hash: string, scrollY: number): NavResult;
  /** An in-app move (swipe, keys): the stacks move, browser history does not. */
  go(direction: NavDirection, scrollY: number): NavResult | null;
};

export const STACK_CAP = 50;

export function createNavigation(initial: string, cap = STACK_CAP): Navigation {
  const back: NavEntry[] = [];
  const forward: NavEntry[] = [];
  let current: NavEntry = { hash: initial, scrollY: 0 };

  const trim = (stack: NavEntry[]): void => {
    while (stack.length > cap) stack.shift();
  };

  return {
    current: () => ({ ...current }),
    can: (direction) => (direction === "back" ? back : forward).length > 0,
    arrive(hash, scrollY) {
      const previous = current;
      // The browser's own button lands on a hash the stacks already know:
      // treat it as the move it is instead of a fresh destination.
      if (forward.length > 0 && forward[forward.length - 1].hash === hash) {
        const entry = forward.pop()!;
        back.push({ hash: previous.hash, scrollY });
        trim(back);
        current = entry;
        return { hash, scroll: entry.scrollY };
      }
      if (back.length > 0 && back[back.length - 1].hash === hash) {
        const entry = back.pop()!;
        forward.push({ hash: previous.hash, scrollY });
        trim(forward);
        current = entry;
        return { hash, scroll: entry.scrollY };
      }
      back.push({ hash: previous.hash, scrollY });
      trim(back);
      forward.length = 0;
      current = { hash, scrollY: 0 };
      return { hash, scroll: null };
    },
    go(direction, scrollY) {
      const from = direction === "back" ? back : forward;
      const to = direction === "back" ? forward : back;
      const entry = from.pop();
      if (!entry) return null;
      to.push({ hash: current.hash, scrollY });
      trim(to);
      current = entry;
      return { hash: entry.hash, scroll: entry.scrollY };
    },
  };
}
