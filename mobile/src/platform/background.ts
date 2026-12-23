import { requireOptionalNativeModule, type NativeModule } from 'expo';

type Events = { onTimer: (event: { id: number }) => void; onOpen: (event: { tag: string }) => void; onRemoved: () => void };

/** See modules/background. */
declare class BackgroundModule extends NativeModule<Events> {
  takeOpened: () => string | null;
  setChannels: (connection: string, attention: string, done: string) => void;
  /** False when the system does not allow it now. */
  start: (text: string) => boolean;
  stop: () => void;
  setText: (text: string) => void;
  /** Keeps the processor running, at a cost in battery. */
  setAwake: (isAwake: boolean) => void;
  setTimer: (id: number, delay: number) => void;
  clearTimer: (id: number) => void;
  notify: (tag: string, isUrgent: boolean, title: string, body: string, summary: string) => void;
  cancel: (tag: string) => void;
  canNotify: () => boolean;
  /** The system does not cut the app off from the network to save battery. */
  isUnrestricted: () => boolean;
  askUnrestricted: () => void;
}

/** Null on iOS, which allows none of this, and in Expo Go. */
export const background = requireOptionalNativeModule<BackgroundModule>('AlulaBackground');
