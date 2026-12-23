export type KeyboardMode = 'soft' | 'hardware';

/**
 * A full on-screen keyboard is far taller than this; the shortcut bar iPadOS shows with an
 * external keyboard is far shorter.
 */
const SOFT_KEYBOARD_MIN_HEIGHT = 120;

/** `height` is what the system reports as covered by the keyboard, 0 when hidden. */
export function detectKeyboardMode(height: number): KeyboardMode {
  return height >= SOFT_KEYBOARD_MIN_HEIGHT ? 'soft' : 'hardware';
}

/**
 * What Return does natively. With "submit" the platform reports a submit and inserts nothing.
 * Android only does so for Enter without modifiers, which is what keeps Shift+Enter a new line.
 */
export function submitBehaviorFor(mode: KeyboardMode): 'submit' | 'newline' {
  return mode === 'hardware' ? 'submit' : 'newline';
}

export type WebKey = { key: string; shiftKey: boolean; isComposing: boolean; keyCode: number };

/** Browsers report every key with its modifiers, so the web version needs no guessing. */
export function webKeyAction(event: WebKey, touchOnly: boolean): 'send' | 'stop' | null {
  // 229 is what Safari and older Chrome send for the key that ends a composition.
  if (event.isComposing || event.keyCode === 229) return null;
  if (event.key === 'Escape') return 'stop';
  if (event.key === 'Enter' && !event.shiftKey && !touchOnly) return 'send';
  return null;
}
