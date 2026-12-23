import { useSyncExternalStore } from 'react';

import type { Updater, UpdateState } from '../update/updater';

export function useUpdate(updater: Updater): UpdateState {
  return useSyncExternalStore(updater.subscribe, updater.getState);
}
