import { useState } from 'react';

const kept = new Map<string, unknown>();

/** Like useState, but survives the row scrolling out of the list, which unmounts it. */
export function useKept<T>(key: string, initial: T): [T, (value: T) => void] {
  const [value, setValue] = useState<T>(() => (kept.has(key) ? (kept.get(key) as T) : initial));
  const change = (next: T) => {
    kept.set(key, next);
    setValue(next);
  };
  return [value, change];
}

/** Where the reader left a conversation. Absent when it was at the end. */
export type Anchor = { key: string; offset: number };

export const anchors = new Map<string, Anchor>();
