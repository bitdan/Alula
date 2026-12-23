import { describe, expect, it } from 'vitest';

import { detectKeyboardMode, submitBehaviorFor, webKeyAction } from '../src/composer/keyPolicy';
import { layoutFor } from '../src/ui/layout';

const enter = { key: 'Enter', shiftKey: false, isComposing: false, keyCode: 13 };

describe('key policy', () => {
  it('treats a hidden keyboard or the iPad shortcut bar as an external keyboard', () => {
    expect(detectKeyboardMode(0)).toBe('hardware');
    expect(detectKeyboardMode(69)).toBe('hardware');
    expect(detectKeyboardMode(291)).toBe('soft');
    expect(submitBehaviorFor('hardware')).toBe('submit');
    expect(submitBehaviorFor('soft')).toBe('newline');
  });

  it('sends on Enter, breaks the line on Shift+Enter, stops on Esc', () => {
    expect(webKeyAction(enter, false)).toBe('send');
    expect(webKeyAction({ ...enter, shiftKey: true }, false)).toBeNull();
    expect(webKeyAction({ ...enter, key: 'Escape', keyCode: 27 }, false)).toBe('stop');
    expect(webKeyAction(enter, true)).toBeNull();
  });

  it('leaves every key alone while an input method is composing', () => {
    expect(webKeyAction({ ...enter, isComposing: true }, false)).toBeNull();
    expect(webKeyAction({ ...enter, keyCode: 229 }, false)).toBeNull();
    expect(webKeyAction({ ...enter, key: 'Escape', isComposing: true }, false)).toBeNull();
  });
});

describe('layoutFor', () => {
  it('switches at 600 by width alone', () => {
    expect(layoutFor(599).twoPane).toBe(false);
    expect(layoutFor(600).twoPane).toBe(true);
    expect(layoutFor(600).sidebarWidth).toBeGreaterThanOrEqual(200);
    expect(layoutFor(1366).sidebarWidth).toBe(340);
  });
});
