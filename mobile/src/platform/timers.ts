import { background } from './background';

const waiting = new Map<number, () => void>();
let lastId = 0;

background?.addListener('onTimer', ({ id }) => {
  const run = waiting.get(id);
  waiting.delete(id);
  run?.();
});

/** React Native stops its own timers in the background. */
export function after(delay: number, run: () => void): () => void {
  if (!background) {
    const timer = setTimeout(run, delay);
    return () => clearTimeout(timer);
  }
  const id = (lastId += 1);
  waiting.set(id, run);
  background.setTimer(id, delay);
  return () => {
    if (waiting.delete(id)) background?.clearTimer(id);
  };
}
