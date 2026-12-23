import { useEffect, useState } from 'react';
import { Keyboard } from 'react-native';

import { detectKeyboardMode, type KeyboardMode } from './keyPolicy';

/** The on-screen keyboard needs this long to appear; until then its Return key must stay a new line. */
const SETTLE_MS = 700;

/** `isExternal` stays true after switching by hand, so the way back stays visible. */
export type KeyboardModeState = { mode: KeyboardMode; isExternal: boolean; toggle: () => void };

/**
 * React Native cannot say which keyboard a key came from. A focused field without a full on-screen
 * keyboard is taken to mean an external one. A small floating keyboard fools this, so the user
 * can also set the mode by hand.
 */
export function useKeyboardMode(focused: boolean): KeyboardModeState {
  const [detected, setDetected] = useState<KeyboardMode>('soft');
  const [manual, setManual] = useState<KeyboardMode | null>(null);

  useEffect(() => {
    if (!focused) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const settle = () => {
      clearTimeout(timer);
      timer = setTimeout(() => setDetected(detectKeyboardMode(Keyboard.metrics()?.height ?? 0)), SETTLE_MS);
    };
    settle();
    const subscriptions = [
      Keyboard.addListener('keyboardDidShow', (event) => {
        clearTimeout(timer);
        setDetected(detectKeyboardMode(event.endCoordinates.height));
      }),
      Keyboard.addListener('keyboardDidHide', settle),
    ];
    return () => {
      clearTimeout(timer);
      setDetected('soft');
      subscriptions.forEach((subscription) => subscription.remove());
    };
  }, [focused]);

  const isExternal = detected === 'hardware';
  const mode = isExternal ? (manual ?? detected) : detected;
  return { mode, isExternal, toggle: () => setManual(mode === 'hardware' ? 'soft' : 'hardware') };
}
