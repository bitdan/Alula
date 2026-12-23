import { useState } from 'react';

const kept = new Map<string, unknown>();

/** What the user typed or chose in a card and did not send yet. */
const INPUTS = ['answers/', 'feedback/'];

export function keptInputs(): Record<string, unknown> {
  return Object.fromEntries([...kept].filter(([key]) => INPUTS.some((prefix) => key.startsWith(prefix))));
}

/** Before anything is shown. */
export function restoreInputs(inputs: Record<string, unknown>): void {
  for (const [key, value] of Object.entries(inputs)) kept.set(key, value);
}

/** For what a list decides about many rows at once. */
export function useKeptMap<T>(key: string): [ReadonlyMap<string, T>, (entry: string, value: T) => void] {
  const [map, setMap] = useKept<ReadonlyMap<string, T>>(key, new Map());
  return [map, (entry, value) => setMap(new Map(map).set(entry, value))];
}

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
