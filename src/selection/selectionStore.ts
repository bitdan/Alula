import { useSyncExternalStore } from 'react';

type Listener = () => void;

let selected = '';
const listeners = new Set<Listener>();
let clearTimer: ReturnType<typeof setTimeout> | undefined;

/** What the app itself copied. The system reports that like any other copy, but nobody selected it. */
let ownCopy = '';

export function noteOwnCopy(text: string): void {
  ownCopy = text;
}

export function isOwnCopy(text: string): boolean {
  return ownCopy !== '' && text === ownCopy;
}

function set(text: string): void {
  clearTimeout(clearTimer);
  if (text === selected) return;
  selected = text;
  for (const listener of [...listeners]) listener();
}

/** Clearing waits a moment: tapping "quote" can drop the native selection before the tap arrives. */
export function reportSelection(text: string): void {
  if (text.trim()) set(text);
  else {
    clearTimeout(clearTimer);
    clearTimer = setTimeout(() => set(''), 300);
  }
}

export function clearSelection(): void {
  set('');
}

const subscribe = (listener: Listener) => {
  listeners.add(listener);
  return () => listeners.delete(listener);
};
const read = () => selected;

/** The answer text the reader has selected (or, on Android, just copied); empty when there is none. */
export function useSelectedText(): string {
  return useSyncExternalStore(subscribe, read, read);
}
