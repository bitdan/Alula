import { AppState, PermissionsAndroid, Platform } from 'react-native';

import { currentStrings } from '../i18n/strings';
import { isBusy, Notifier } from '../notify/notifier';
import { textOf } from '../notify/text';
import type { PairedComputer } from '../sync/pairedComputers';
import { background } from './background';
import { paired } from './paired';

const notifier = new Notifier(
  {
    show: (notice) => {
      const { title, body, summary } = textOf(notice, currentStrings());
      background?.notify(notice.tag, notice.kind !== 'done', title, body, summary);
    },
    cancel: (tag) => background?.cancel(tag),
  },
  () => paired.getState().settings.notifiesDone,
);

const watched = new Map<PairedComputer, () => void>();
let isRunning = false;
let isAwake = false;
let isStarted = false;

/** Follows every paired computer for as long as the app lives. Not tied to a screen: those stop in the background. */
export function startNotifications(): void {
  if (isStarted) return;
  isStarted = true;
  const { connectionChannel, attentionChannel, doneChannel } = currentStrings();
  background?.setChannels(connectionChannel, attentionChannel, doneChannel);
  background?.addListener('onOpen', ({ tag }) => open(tag));
  background?.addListener('onRemoved', () => {
    isRunning = false;
    paired.setForeground(false, false);
    keepAwake();
  });
  paired.subscribe(follow);
  follow();
  // "inactive" is only passing on iOS: a notification shade, or the Face ID prompt.
  AppState.addEventListener('change', (state) => {
    if (state !== 'inactive') setForeground(state === 'active');
  });
}

/** After the computers are loaded: the session of the notification the app was started from. */
export function openFromNotification(): void {
  const tag = background?.takeOpened();
  if (tag) open(tag);
}

/** Asks the user the first time, and answers from then on. */
export async function askToNotify(): Promise<boolean> {
  if (!background) return false;
  if (Platform.OS === 'android' && Platform.Version >= 33) {
    await PermissionsAndroid.request(PermissionsAndroid.PERMISSIONS.POST_NOTIFICATIONS);
  }
  return background.canNotify();
}

function open(tag: string): void {
  const end = tag.indexOf('/');
  paired.openSession(tag.slice(0, end), tag.slice(end + 1));
}

function setForeground(isForeground: boolean): void {
  const { computers, settings } = paired.getState();
  isRunning = !isForeground && settings.staysConnected && computers.length > 0 && (background?.start(connectionText()) ?? false);
  if (isForeground) background?.stop();
  if (isForeground || isRunning) notifier.setForeground(isForeground);
  paired.setForeground(isForeground, isRunning);
  if (isForeground) computers.forEach(report);
  keepAwake();
}

function follow(): void {
  const { computers } = paired.getState();
  for (const [item, stop] of watched) {
    if (computers.includes(item)) continue;
    stop();
    watched.delete(item);
    if (!computers.some(({ id }) => id === item.id)) notifier.forget(item.id);
  }
  for (const item of computers) {
    if (watched.has(item)) continue;
    watched.set(item, item.computer.subscribe(() => changed(item)));
    report(item);
  }
}

function changed(item: PairedComputer): void {
  report(item);
  if (!isRunning) return;
  background?.setText(connectionText());
  keepAwake();
}

function report({ id, computer }: PairedComputer): void {
  const { sessions, status, isPresent } = computer.getState();
  notifier.update({ id, sessions, isOnline: status === 'online', isPresent });
}

function keepAwake(): void {
  const { computers } = paired.getState();
  const states = computers.map(({ computer }) => computer.getState());
  const isWanted = isRunning && states.some(({ status, sessions }) => status === 'online' && isBusy(sessions));
  if (isAwake === isWanted) return;
  isAwake = isWanted;
  background?.setAwake(isWanted);
}

function connectionText(): string {
  const strings = currentStrings();
  const states = paired.getState().computers.map(({ computer }) => computer.getState());
  const online = states.filter(({ status }) => status === 'online');
  if (online.length === 0) return strings.connectionLost;
  return strings.connectedTo(online.map(({ name }) => name).join(', '));
}
