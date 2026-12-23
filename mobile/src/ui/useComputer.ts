import { useSyncExternalStore } from 'react';

import { paired } from '../platform/paired';
import type { Computer, ComputerState } from '../sync/computer';
import type { PairedState } from '../sync/pairedComputers';

/** `select` must return the same object as long as nothing changed. */
export function useComputer<T>(computer: Computer, select: (state: ComputerState) => T): T {
  return useSyncExternalStore(computer.subscribe, () => select(computer.getState()));
}

export function usePaired(): PairedState {
  return useSyncExternalStore(paired.subscribe, paired.getState);
}
