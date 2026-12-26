// Answers worked out once per list: the store's selectors run on every change of state, each row
// asks its own, and a review can have 13,000 files. A list that changes is a new object, so an
// answer kept for the old one is never read again.

/** `build`, asked again only for an object it hasn't seen. */
export function oncePer<K extends object, V>(build: (key: K) => V): (key: K) => V {
  const kept = new WeakMap<K, V>();
  return (key) => {
    if (kept.has(key)) return kept.get(key) as V;
    const value = build(key);
    kept.set(key, value);
    return value;
  };
}

/** Each item of `list` by `keyOf`, the first where two share a key. */
export function indexBy<T, K>(list: Iterable<T>, keyOf: (item: T) => K): Map<K, T> {
  const by = new Map<K, T>();
  for (const item of list) {
    const key = keyOf(item);
    if (!by.has(key)) by.set(key, item);
  }
  return by;
}

const byPath = oncePer((list: readonly { path: string }[]) => indexBy(list, (item) => item.path));

/** The first item of `list` at `path`. */
export const itemAt = <T extends { path: string }>(list: readonly T[] | null | undefined, path: string) =>
  list ? (byPath(list).get(path) as T | undefined) : undefined;

const setOf = oncePer((list: readonly string[]): ReadonlySet<string> => new Set(list));

/** Whether `list` has `path`. */
export const isIn = (list: readonly string[] | null | undefined, path: string) => !!list && setOf(list).has(path);
