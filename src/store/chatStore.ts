import { makeReply, makeToolFields } from '../data/fixtures';
import { createRandom } from '../data/random';
import type { AssistantItem, ChatItem, OutgoingMessage, Session, ToolItem } from '../data/types';

type Listener = () => void;

/** Where the reader was. `null` means following the newest message. */
export type ScrollAnchor = { key: string; offset: number } | null;

type LiveReply = { itemId: string; text: string };

type ReplyStep = { kind: 'text'; text: string } | { kind: 'tool'; fields: ReturnType<typeof makeToolFields> };

type RunningReply = {
  steps: ReplyStep[];
  stepIndex: number;
  /** Characters shown so far for a text step, ticks waited so far for a tool step. */
  progress: number;
};

export const TICK_MS = 33;
const TOOL_TICKS = 25;

/**
 * In-memory stand-in for the desktop connection.
 *
 * Growing text is published on its own channel, not through `items`: a tick then re-renders one row
 * and the 1000-row list never sees a new data array until a row is added or finished.
 */
export class ChatStore {
  private sessions: readonly Session[];
  private live = new Map<string, LiveReply>();
  private running = new Map<string, RunningReply>();
  private expanded = new Set<string>();
  private drafts = new Map<string, string>();
  private anchors = new Map<string, ScrollAnchor>();
  private sessionListeners = new Set<Listener>();
  private liveListeners = new Set<Listener>();
  private expandedListeners = new Set<Listener>();
  private timer: ReturnType<typeof setInterval> | undefined;
  private nextId = 1;

  constructor(
    sessions: readonly Session[],
    private readonly random: () => number = createRandom(42),
    /** Tests pass false and call `tick()` themselves. */
    private readonly autoTick = true,
  ) {
    this.sessions = sessions;
  }

  subscribe = (listener: Listener) => subscribeTo(this.sessionListeners, listener);
  subscribeLive = (listener: Listener) => subscribeTo(this.liveListeners, listener);
  subscribeExpanded = (listener: Listener) => subscribeTo(this.expandedListeners, listener);

  getSessions = (): readonly Session[] => this.sessions;

  getSession(id: string): Session {
    const session = this.sessions.find((candidate) => candidate.id === id);
    if (!session) throw new Error(`Unknown session ${id}`);
    return session;
  }

  getLiveText(itemId: string): string {
    for (const reply of this.live.values()) if (reply.itemId === itemId) return reply.text;
    return '';
  }

  isExpanded(itemId: string): boolean {
    return this.expanded.has(itemId);
  }

  toggleExpanded(itemId: string): void {
    if (!this.expanded.delete(itemId)) this.expanded.add(itemId);
    notify(this.expandedListeners);
  }

  // Drafts and anchors change on every keystroke or scroll and nothing renders from them,
  // so they are plain values without a subscription.
  getDraft(sessionId: string): string {
    return this.drafts.get(sessionId) ?? '';
  }

  setDraft(sessionId: string, text: string): void {
    this.drafts.set(sessionId, text);
  }

  getAnchor(sessionId: string): ScrollAnchor {
    return this.anchors.get(sessionId) ?? null;
  }

  setAnchor(sessionId: string, anchor: ScrollAnchor): void {
    this.anchors.set(sessionId, anchor);
  }

  addQuote(sessionId: string, text: string): void {
    const quote = text.trim();
    if (quote) this.update(sessionId, (session) => ({ ...session, quotes: [...session.quotes, quote] }));
  }

  removeQuote(sessionId: string, index: number): void {
    this.update(sessionId, (session) => ({ ...session, quotes: session.quotes.filter((_, at) => at !== index) }));
  }

  /** Returns false when there is nothing to send. Takes the pending quotes along and clears the draft. */
  send(sessionId: string, text: string): boolean {
    const session = this.getSession(sessionId);
    const message: OutgoingMessage = { text: text.trim(), quotes: session.quotes };
    if (!message.text && message.quotes.length === 0) return false;
    this.drafts.delete(sessionId);
    if (session.status === 'running') {
      this.update(sessionId, (current) => ({ ...current, quotes: [], queue: [...current.queue, message] }));
      return true;
    }
    this.update(sessionId, (current) => ({ ...current, quotes: [] }));
    this.deliver(sessionId, message, 5);
    return true;
  }

  /** Starts a very long reply without typing anything, for judging scrolling while text arrives. */
  startLongReply(sessionId: string): void {
    if (this.getSession(sessionId).status === 'running') return;
    this.deliver(sessionId, { text: '写一段很长的回答，用来试流式时的滚动。', quotes: [] }, 40);
  }

  /** Ends the current reply. Queued messages stay queued and go out next, as on the desktop. */
  stop(sessionId: string): void {
    if (!this.running.has(sessionId)) return;
    this.finishCurrentItem(sessionId, 'stopped');
    this.endReply(sessionId);
  }

  /** Advances every running reply by one step. */
  tick(): void {
    let liveChanged = false;
    for (const [sessionId, reply] of [...this.running]) {
      const step = reply.steps[reply.stepIndex];
      if (!step) {
        this.endReply(sessionId);
        continue;
      }
      if (step.kind === 'tool') {
        reply.progress += 1;
        if (reply.progress >= TOOL_TICKS) this.nextStep(sessionId, reply);
        continue;
      }
      // Uneven bursts, because that is how model output arrives.
      const burst = this.random() < 0.2 ? 0 : 1 + Math.floor(this.random() * 8);
      reply.progress = Math.min(step.text.length, reply.progress + burst);
      const live = this.live.get(sessionId);
      if (live && burst > 0) {
        this.live.set(sessionId, { ...live, text: step.text.slice(0, reply.progress) });
        liveChanged = true;
      }
      if (reply.progress >= step.text.length) this.nextStep(sessionId, reply);
    }
    if (liveChanged) notify(this.liveListeners);
  }

  private deliver(sessionId: string, message: OutgoingMessage, sections: number): void {
    const user: ChatItem = { id: this.createId(sessionId), kind: 'user', ...message };
    this.update(sessionId, (session) => ({ ...session, status: 'running', items: [...session.items, user] }));
    const reply: RunningReply = {
      steps: [
        { kind: 'text', text: '我先看一下相关的代码。' },
        { kind: 'tool', fields: makeToolFields(this.random) },
        { kind: 'text', text: makeReply(this.random, sections) },
      ],
      stepIndex: 0,
      progress: 0,
    };
    this.running.set(sessionId, reply);
    this.beginStep(sessionId, reply);
    if (this.autoTick) this.timer ??= setInterval(() => this.tick(), TICK_MS);
  }

  private beginStep(sessionId: string, reply: RunningReply): void {
    const step = reply.steps[reply.stepIndex];
    if (!step) return;
    reply.progress = 0;
    const id = this.createId(sessionId);
    const item: AssistantItem | ToolItem =
      step.kind === 'text'
        ? { id, kind: 'assistant', text: '', status: 'streaming' }
        : { id, kind: 'tool', ...step.fields, output: '', status: 'running' };
    if (step.kind === 'text') this.live.set(sessionId, { itemId: id, text: '' });
    this.update(sessionId, (session) => ({ ...session, items: [...session.items, item] }));
  }

  private nextStep(sessionId: string, reply: RunningReply): void {
    this.finishCurrentItem(sessionId, 'done');
    reply.stepIndex += 1;
    if (reply.stepIndex >= reply.steps.length) this.endReply(sessionId);
    else this.beginStep(sessionId, reply);
  }

  private finishCurrentItem(sessionId: string, how: 'done' | 'stopped'): void {
    const reply = this.running.get(sessionId);
    const step = reply?.steps[reply.stepIndex];
    if (!step) return;
    const text = this.live.get(sessionId)?.text ?? '';
    this.update(sessionId, (session) => {
      const items = session.items.slice();
      const last = items.at(-1);
      if (last?.kind === 'assistant') items[items.length - 1] = { ...last, text, status: how };
      if (last?.kind === 'tool' && step.kind === 'tool') {
        items[items.length - 1] =
          how === 'done' ? { ...last, output: step.fields.output, status: 'ok' } : { ...last, status: 'stopped' };
      }
      return { ...session, items };
    });
    this.live.delete(sessionId);
  }

  private endReply(sessionId: string): void {
    this.running.delete(sessionId);
    const [next, ...queue] = this.getSession(sessionId).queue;
    this.update(sessionId, (session) => ({ ...session, status: 'idle', queue }));
    if (next) this.deliver(sessionId, next, 3);
    if (this.running.size === 0 && this.timer !== undefined) {
      clearInterval(this.timer);
      this.timer = undefined;
    }
  }

  private createId(sessionId: string): string {
    return `${sessionId}:n${this.nextId++}`;
  }

  private update(sessionId: string, change: (session: Session) => Session): void {
    this.sessions = this.sessions.map((session) => (session.id === sessionId ? change(session) : session));
    notify(this.sessionListeners);
  }
}

function subscribeTo(listeners: Set<Listener>, listener: Listener): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

function notify(listeners: Set<Listener>): void {
  for (const listener of [...listeners]) listener();
}
