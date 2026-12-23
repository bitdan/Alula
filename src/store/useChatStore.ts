import { useCallback, useSyncExternalStore } from 'react';

import { makeSessions } from '../data/fixtures';
import type { Session } from '../data/types';
import { ChatStore } from './chatStore';

export const chatStore = new ChatStore(makeSessions());

export function useSessions(): readonly Session[] {
  return useSyncExternalStore(chatStore.subscribe, chatStore.getSessions, chatStore.getSessions);
}

export function useSession(id: string): Session {
  const read = useCallback(() => chatStore.getSession(id), [id]);
  return useSyncExternalStore(chatStore.subscribe, read, read);
}

export function useLiveText(itemId: string): string {
  const read = useCallback(() => chatStore.getLiveText(itemId), [itemId]);
  return useSyncExternalStore(chatStore.subscribeLive, read, read);
}

export function useExpanded(itemId: string): boolean {
  const read = useCallback(() => chatStore.isExpanded(itemId), [itemId]);
  return useSyncExternalStore(chatStore.subscribeExpanded, read, read);
}
