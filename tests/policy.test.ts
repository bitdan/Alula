import { describe, expect, it } from 'vitest';

import { detectKeyboardMode, submitBehaviorFor } from '../src/composer/keyPolicy';
import { layoutFor } from '../src/ui/layout';

describe('key policy', () => {
  it('treats a hidden keyboard or the iPad shortcut bar as an external keyboard', () => {
    expect(detectKeyboardMode(0)).toBe('hardware');
    expect(detectKeyboardMode(69)).toBe('hardware');
    expect(detectKeyboardMode(291)).toBe('soft');
    expect(submitBehaviorFor('hardware')).toBe('submit');
    expect(submitBehaviorFor('soft')).toBe('newline');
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
