import type { Card } from '../protocol/types';
import type { LocalSession } from '../sync/computer';

export type NoticeKind = 'asking' | 'failed' | 'done';

export type Notice = {
  /** One notification per session: a new one replaces the old one. */
  tag: string;
  computerId: string;
  sessionKey: string;
  kind: NoticeKind;
  agent: string;
  title: string;
  card: Card | null;
};

export type NoticeSink = { show: (notice: Notice) => void; cancel: (tag: string) => void };

export type ComputerView = {
  id: string;
  sessions: readonly LocalSession[];
  /** The list is what the computer says now, not a copy from before the connection broke. */
  isOnline: boolean;
  /** Someone is using Alula on that computer. */
  isPresent: boolean;
};

/**
 * Decides what to notify about, from the sessions as they are now. Only while the app is in the
 * background: in front of the user the list says it all, and what it showed is not news later.
 */
export class Notifier {
  /** What was already told, or was on the screen, by tag. */
  private readonly known = new Map<string, string>();
  private readonly shown = new Set<string>();
  private isForeground = true;

  constructor(
    private readonly sink: NoticeSink,
    private readonly wantsDone: () => boolean,
  ) {}

  setForeground(isForeground: boolean): void {
    this.isForeground = isForeground;
    if (isForeground) for (const tag of [...this.shown]) this.withdraw(tag);
  }

  update({ id, sessions, isOnline, isPresent }: ComputerView): void {
    if (!isOnline) return;
    const tags = new Set<string>();
    for (const session of sessions) {
      const tag = `${id}/${session.key}`;
      tags.add(tag);
      const kind = session.isGone || session.muted ? null : kindOf(session);
      if (!kind) {
        this.known.delete(tag);
        this.withdraw(tag);
        continue;
      }
      const news = `${kind}:${session.cards.map((card) => card.id).join()}`;
      if (this.known.get(tag) === news) continue;
      // Whatever is still shown is about something else that is over.
      this.withdraw(tag);
      // Someone at the computer sees it there. If they leave without dealing with it, it is told then.
      if (!this.isForeground && isPresent && kind !== 'done') continue;
      this.known.set(tag, news);
      if (this.isForeground || isPresent || (kind === 'done' && !this.wantsDone())) continue;
      this.shown.add(tag);
      const { key: sessionKey, agent, title, cards } = session;
      this.sink.show({ tag, computerId: id, sessionKey, kind, agent, title, card: cards[0] ?? null });
    }
    this.dropAll(id, tags);
  }

  /** The computer is no longer paired. */
  forget(computerId: string): void {
    this.dropAll(computerId, new Set());
  }

  private dropAll(computerId: string, except: ReadonlySet<string>): void {
    for (const tag of new Set([...this.known.keys(), ...this.shown])) {
      if (!tag.startsWith(`${computerId}/`) || except.has(tag)) continue;
      this.known.delete(tag);
      this.withdraw(tag);
    }
  }

  private withdraw(tag: string): void {
    if (this.shown.delete(tag)) this.sink.cancel(tag);
  }
}

function kindOf({ state }: LocalSession): NoticeKind | null {
  return state === 'asking' || state === 'failed' || state === 'done' ? state : null;
}

/** Something is going on that may need the user soon: worth keeping the device awake for. */
export function isBusy(sessions: readonly LocalSession[]): boolean {
  return sessions.some(({ state }) => state === 'running' || state === 'preparing');
}
