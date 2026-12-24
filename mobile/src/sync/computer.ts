import type { ConnectionTools, Channel } from '../connection/channel';
import { ConnectionLostError, Link, type LinkStatus, type Reply } from '../connection/link';
import { decodeEntries, decodeEntry, decodeFolders, decodeModelOptions, decodeStartOptions } from '../protocol/decode';
import { MessageTooLongError } from '../protocol/framing';
import type { KeyPair } from '../protocol/noise';
import type { Access, CardAnswer, ComputerMessage, Entry, ErrorCode, Folders, Hello, ImageLimits, ModelOptions, NewChat, Session, StartOptions } from '../protocol/types';
import type { Vault } from '../storage/vault';
import { applyOlder, applyOpened, applyUpdate, trimConversation, type Conversation } from './conversation';
import { ImageStore, uploadImage, type LocalImage, type PreparedImage } from './images';
import { afterReconnect, changeMessage, needsUpload, nextToSend, withoutConfirmed, type OutgoingMessage } from './outbox';

/** `key` stays the same when the computer restarts and gives the session a new `id`. */
export type LocalSession = Session & {
  key: string;
  /** No longer on the computer. Listed only while something typed here was not sent. */
  isGone?: true;
};

export type ConversationView = {
  conversation: Conversation | null;
  /** `current` once the computer has confirmed the copy on this connection. */
  state: 'cached' | 'opening' | 'current' | 'missing';
  isLoadingOlder: boolean;
};

/** What was typed but not sent. Quotes are kept apart from the text, so adding one never moves the cursor. */
export type Draft = { text: string; quotes: readonly string[]; images: readonly LocalImage[] };

const EMPTY_DRAFT: Draft = { text: '', quotes: [], images: [] };

export type ComputerState = {
  status: LinkStatus;
  name: string;
  access: Access;
  /** Someone is using Alula on the computer, so this device need not call for attention. */
  isPresent: boolean;
  /** Null when the computer is too old to take images. */
  imageLimits: ImageLimits | null;
  sessions: readonly LocalSession[];
  conversations: ReadonlyMap<string, ConversationView>;
  outbox: readonly OutgoingMessage[];
  /** The message whose images are on their way, and how far they are, from 0 to 1. */
  upload: { message: string; progress: number } | null;
  /** Cards with an answer on its way, and answered ones the computer has not taken away yet. */
  answeredCards: ReadonlySet<string>;
};

/** `offline`: nothing was sent. `lost`: sent, but nobody knows whether it was carried out. */
export type ActionResult = 'ok' | 'offline' | 'lost' | ErrorCode;

/** `key` is the new session, listed and ready to be opened. */
export type StartResult = { result: 'ok'; key: string } | { result: Exclude<ActionResult, 'ok'> };

export type ComputerOptions = {
  addresses: readonly string[];
  computerKey: Uint8Array;
  device: KeyPair;
  name: string;
  vault: Vault;
  tools: ConnectionTools;
  appVersion: string;
  /** The computer has removed this device. Everything about it must be deleted. */
  onRevoked: () => void;
};

type PendingAction = {
  id: string;
  op: string;
  /** Null for what does not belong to a session. */
  sessionKey: string | null;
  args: object;
  epoch: string;
  startedAt: number;
  finish: (result: ActionResult, data: unknown) => void;
};

type CachedConversation = { conversation: Conversation };

const CACHED_ENTRIES = 50;
const SAVE_DELAY_MS = 1500;
/** Resending an old "stop" could stop a later answer, so an action is given up after this long. */
const ACTION_RESENT_WITHIN_MS = 30000;
/** A new session may be listed a moment after the answer that names it. */
const LISTED_WITHIN_MS = 5000;
/** The computer keeps images for a while only. Sending them again must end some time. */
const MAX_IMAGE_LOSSES = 3;

const ADDED_LATER = { project: null, model: null, effort: '', carry: [] } satisfies Partial<LocalSession>;

const NO_CONVERSATION: ConversationView = { conversation: null, state: 'cached', isLoadingOlder: false };

/** Everything this app knows about one paired computer, kept in step with it. */
export class Computer {
  private state: ComputerState;
  private readonly link: Link;
  private readonly listeners = new Set<() => void>();
  private epoch = '';
  private openSessions = new Set<string>();
  private drafts = new Map<string, Draft>();
  private actions = new Map<string, PendingAction>();
  private saveTimers = new Map<string, ReturnType<typeof setTimeout>>();
  private isFlushing = false;
  private readonly images: ImageStore;
  /** How often the computer had lost the images of a message by the time it was sent. */
  private lostImages = new Map<string, number>();
  /** Images being stored, not in a draft yet. */
  private incomingImages = new Set<string>();

  constructor(private readonly options: ComputerOptions) {
    this.images = new ImageStore(options.vault);
    this.state = {
      status: 'connecting',
      name: options.name,
      access: 'read',
      isPresent: false,
      imageLimits: null,
      sessions: [],
      conversations: new Map(),
      outbox: [],
      upload: null,
      answeredCards: new Set(),
    };
    this.link = new Link({
      ...options,
      onOnline: (hello) => this.greeted(hello),
      onMessage: (message) => this.receive(message),
      onStatus: (status) => {
        this.update({ status });
        if (status === 'revoked') options.onRevoked();
      },
    });
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getState = (): ComputerState => this.state;

  /** Shows what this device remembers. Call before `start`. */
  async restore(): Promise<void> {
    const { vault } = this.options;
    const [saved, outbox, drafts] = await Promise.all([vault.get('computer'), vault.get('outbox'), vault.get('drafts'), this.images.restore()]);
    if (saved) {
      const { epoch, access, name, sessions, imageLimits = null } = saved as { epoch: string } & Pick<ComputerState, 'access' | 'name' | 'sessions'> & Partial<Pick<ComputerState, 'imageLimits'>>;
      this.epoch = epoch;
      // Saved by an earlier version, a session may lack what was added since.
      this.update({ access, name, imageLimits, sessions: sessions.map((session) => ({ ...ADDED_LATER, ...session })) });
    }
    if (outbox) this.update({ outbox: (outbox as OutgoingMessage[]).filter((message) => message.state !== 'delivered') });
    if (drafts) this.drafts = new Map(Object.entries(drafts as Record<string, Draft>).map(([key, draft]) => [key, { ...EMPTY_DRAFT, ...draft }]));
    this.dropUnusedImages();
  }

  start(channel?: Channel): void {
    this.link.start(channel);
  }

  stop(): void {
    this.link.stop();
    for (const name of [...this.saveTimers.keys()]) this.saveNow(name);
  }

  /** Stops for good and deletes the local copy. */
  async destroy(): Promise<void> {
    this.link.stop();
    this.saveTimers.forEach((timer) => clearTimeout(timer));
    this.saveTimers.clear();
    this.finishActions('lost');
    this.drafts.clear();
    this.update({ sessions: [], conversations: new Map(), outbox: [] });
    await this.options.vault.destroy();
  }

  retryNow = (): void => this.link.retryNow();
  setForeground = (isForeground: boolean, keepAlive = false): void => this.link.setForeground(isForeground, keepAlive);
  setNetwork = (hasNetwork: boolean): void => this.link.setNetwork(hasNetwork);

  // --- Conversations

  /** Keeps a conversation in step until `closeSession`. Works offline, from the local copy. */
  async openSession(key: string): Promise<void> {
    this.openSessions.add(key);
    if (!this.view(key).conversation) {
      const cached = (await this.options.vault.get(conversationName(key))) as CachedConversation | null;
      if (cached && !this.view(key).conversation) this.changeView(key, { conversation: cached.conversation });
    }
    if (this.openSessions.has(key)) await this.requestOpen(key);
  }

  closeSession(key: string): void {
    if (!this.openSessions.delete(key)) return;
    const session = this.session(key);
    if (this.isOnline() && session) this.link.request('session.close', { session: session.id }).catch(() => undefined);
    if (this.view(key).state !== 'missing') this.changeView(key, { state: 'cached', isLoadingOlder: false });
    this.dropEmptyGone();
  }

  async loadOlder(key: string): Promise<void> {
    const { conversation, state, isLoadingOlder } = this.view(key);
    const session = this.session(key);
    const before = conversation?.entries[0]?.id;
    if (!conversation?.more || !before || state !== 'current' || isLoadingOlder || !session) return;
    this.changeView(key, { isLoadingOlder: true });
    const { gen } = conversation;
    const reply = await this.ask('session.before', { session: session.id, gen, before });
    const current = this.view(key).conversation;
    if (reply?.ok && current) this.changeView(key, { conversation: applyOlder(current, gen, decodeEntries(reply.data)) });
    this.changeView(key, { isLoadingOlder: false });
    if (reply && !reply.ok && reply.error.code === 'not_found') await this.requestOpen(key);
  }

  /** The whole of an entry that was cut. Kept apart: later additions continue the cut one. */
  async fetchEntry(key: string, entry: string): Promise<Entry | null> {
    const { conversation } = this.view(key);
    const session = this.session(key);
    if (!conversation || !session) return null;
    const reply = await this.ask('entry.get', { session: session.id, gen: conversation.gen, entry });
    if (reply && !reply.ok && reply.error.code === 'not_found') void this.requestOpen(key);
    return reply?.ok ? decodeEntry((reply.data as { entry?: unknown } | null)?.entry) : null;
  }

  // --- Messages

  getDraft = (key: string): Draft => this.drafts.get(key) ?? EMPTY_DRAFT;

  setDraft(key: string, change: Partial<Draft>): void {
    const draft = { ...this.getDraft(key), ...change };
    if (draft.text || draft.quotes.length > 0 || draft.images.length > 0) this.drafts.set(key, draft);
    else this.drafts.delete(key);
    this.saveSoon('drafts');
    if (!change.images) return;
    // Unlike the text, nobody else remembers these: the picker's copies are deleted.
    void this.saveNow('drafts');
    this.dropUnusedImages();
    this.update({});
  }

  /** Adds pictures to the draft, as many as one message may have. False when one could not be kept. */
  async addImages(key: string, prepared: readonly PreparedImage[]): Promise<boolean> {
    let isKept = true;
    for (const { data, ...image } of prepared) {
      const id = this.options.tools.createId();
      this.incomingImages.add(id);
      try {
        await this.images.add(id, data);
        const { images } = this.getDraft(key);
        if (images.length < (this.state.imageLimits?.count ?? 0)) this.setDraft(key, { images: [...images, { id, ...image }] });
      } catch {
        isKept = false;
      }
      this.incomingImages.delete(id);
    }
    this.dropUnusedImages();
    return isKept;
  }

  sendMessage(sessionKey: string, text: string, when: OutgoingMessage['when'] = 'queue', images: readonly LocalImage[] = []): void {
    const message: OutgoingMessage = {
      id: this.options.tools.createId(),
      sessionKey,
      text,
      images,
      when,
      createdAt: Date.now(),
      state: 'waiting',
      epoch: null,
      failure: null,
    };
    this.update({ outbox: [...this.state.outbox, message] });
    this.saveNow('outbox');
    void this.flushOutbox();
  }

  /** Trying again is a new message with a new id: the old one was answered, or may have arrived. */
  retryMessage(id: string): void {
    const message = this.state.outbox.find((candidate) => candidate.id === id);
    if (message?.state !== 'failed' && message?.state !== 'unsure') return;
    // The new one first: its images are the same.
    this.sendMessage(message.sessionKey, message.text, message.when, message.images);
    this.discardMessage(id);
  }

  discardMessage(id: string): void {
    this.update({ outbox: this.state.outbox.filter((message) => message.id !== id) });
    this.saveNow('outbox');
    this.dropUnusedImages();
    this.dropEmptyGone();
  }

  // --- Actions. Not kept while offline: a stop or an approval is meant for now, not for later.

  /** Nothing runs any more in a session that is gone. */
  stopTurn = async (key: string): Promise<ActionResult> => {
    const result = await this.act('turn.stop', key);
    return result === 'not_found' ? 'ok' : result;
  };
  sendNextQueued = (key: string): Promise<ActionResult> => this.act('queue.next', key);
  setMode = (key: string, mode: string): Promise<ActionResult> => this.act('mode.set', key, { mode });
  setMuted = (key: string, muted: boolean): Promise<ActionResult> => this.act('session.mute', key, { muted });
  markSeen = (key: string): Promise<ActionResult> => this.act('session.seen', key);

  setModel = (key: string, change: { model?: string; effort?: string }): Promise<ActionResult> => this.act('model.set', key, change);

  /** Null when the computer did not say. */
  async getModelOptions(key: string): Promise<ModelOptions | null> {
    const session = this.session(key);
    const reply = session && (await this.ask('session.options', { session: session.id }));
    return reply?.ok ? decodeModelOptions(reply.data) : null;
  }

  async getStartOptions(): Promise<StartOptions | null> {
    const reply = await this.ask('start.options', {});
    return reply?.ok ? decodeStartOptions(reply.data) : null;
  }

  /** Without a path, the top: the home folder and the drives. */
  async getFolders(path: string | null): Promise<Folders | Exclude<ActionResult, 'ok'>> {
    const reply = await this.ask('folder.list', path === null ? {} : { path });
    if (!reply) return this.isOnline() ? 'lost' : 'offline';
    return reply.ok ? decodeFolders(reply.data) : reply.error.code;
  }

  startSession = (chat: NewChat): Promise<StartResult> => this.actForSession('session.start', null, chat);
  /** Goes on with another agent, in a new session that has the history. */
  carrySession = (key: string, agent: string): Promise<StartResult> => this.actForSession('session.carry', key, { agent });

  async answerCard(key: string, card: string, answer: CardAnswer): Promise<ActionResult> {
    if (this.state.answeredCards.has(card)) return 'ok';
    const isSetup = this.session(key)?.cards.some((open) => open.id === card && open.kind === 'setup');
    this.update({ answeredCards: new Set(this.state.answeredCards).add(card) });
    const result = await this.act('card.answer', key, { card, answer });
    // Refusing a setup command takes the session away, whoever did it.
    const isDone = result === 'ok' || result === 'already_handled' || (isSetup && result === 'not_found');
    // Some agents keep a plan open when it is refused without a comment, so it stays answerable.
    const mayStay = isPlainRefusal(answer) && this.session(key)?.cards.some((open) => open.id === card && open.kind === 'plan');
    // Someone answered it on the computer first. That is as good as done.
    if (isDone && !mayStay) return 'ok';
    const answeredCards = new Set(this.state.answeredCards);
    answeredCards.delete(card);
    this.update({ answeredCards });
    return isDone ? 'ok' : result;
  }

  // --- Internals

  private isOnline(): boolean {
    return this.state.status === 'online';
  }

  private session(key: string): LocalSession | undefined {
    return this.state.sessions.find((session) => session.key === key && !session.isGone);
  }

  private view(key: string): ConversationView {
    return this.state.conversations.get(key) ?? NO_CONVERSATION;
  }

  private changeView(key: string, change: Partial<ConversationView>): void {
    this.update({ conversations: new Map(this.state.conversations).set(key, { ...this.view(key), ...change }) });
  }

  private update(change: Partial<ComputerState>): void {
    this.state = { ...this.state, ...change };
    for (const listener of [...this.listeners]) listener();
  }

  private ask(op: string, args: object): Promise<Reply | null> {
    return this.link.request(op, args).catch(() => null);
  }

  private greeted(hello: Hello): void {
    const isSameRun = hello.epoch === this.epoch;
    const previous = this.state.sessions;
    const sessions = hello.sessions.map((session): LocalSession => {
      const known = previous.find((candidate) =>
        isSameRun && !candidate.isGone && candidate.id === session.id ? true : isSameRecord(candidate, session),
      );
      return { ...session, key: known?.key ?? newKey(session, hello.epoch) };
    });
    this.epoch = hello.epoch;
    const conversations = new Map(this.state.conversations);
    conversations.forEach((view, key) => conversations.set(key, { ...view, state: 'cached', isLoadingOlder: false }));
    const kept = new Set(sessions.map((session) => session.key));
    const left = previous.filter((session) => !kept.has(session.key));
    // Online first: opening and sending below depend on it.
    this.update({
      status: 'online',
      access: hello.access,
      isPresent: hello.present,
      imageLimits: hello.images,
      name: hello.computer.name || this.state.name,
      sessions: [...sessions, ...this.withUnsent(left)],
      conversations,
      answeredCards: new Set(),
      outbox: afterReconnect(this.state.outbox, hello.epoch, Date.now()),
    });
    this.forget(left);
    this.confirmQueued(sessions);
    this.saveNow('computer');
    this.saveNow('outbox');
    for (const key of this.openSessions) void this.requestOpen(key);
    this.resendActions();
    void this.flushOutbox();
  }

  private receive(message: ComputerMessage): void {
    switch (message.type) {
      case 'sessions':
        this.sessionsChanged(message.changed, message.removed);
        break;
      case 'entries': {
        const key = this.state.sessions.find((session) => session.id === message.session && !session.isGone)?.key;
        if (!key || !this.openSessions.has(key)) break;
        const next = applyUpdate(this.view(key).conversation, message.update);
        if (next) this.conversationChanged(key, next, message.update.entries);
        else if (this.view(key).state === 'current') void this.requestOpen(key);
        break;
      }
      case 'present':
        this.update({ isPresent: message.present });
        break;
      case 'access':
        this.update({ access: message.access });
        this.saveSoon('computer');
        break;
    }
  }

  private sessionsChanged(changed: readonly Session[], removed: readonly string[]): void {
    const incoming = new Map(changed.map((session) => [session.id, session]));
    const left: LocalSession[] = [];
    const renumbered: string[] = [];
    const sessions = this.state.sessions.flatMap((session): LocalSession[] => {
      if (session.isGone || removed.includes(session.id)) {
        // Opened on the computer, a session out of its history comes back under another id.
        const same = [...incoming.values()].find((candidate) => isSameRecord(session, candidate));
        if (!same) {
          left.push(session);
          return [];
        }
        incoming.delete(same.id);
        renumbered.push(session.key);
        return [{ ...same, key: session.key }];
      }
      const next = incoming.get(session.id);
      incoming.delete(session.id);
      return [next ? { ...next, key: session.key } : session];
    });
    for (const session of incoming.values()) sessions.push({ ...session, key: newKey(session, this.epoch) });
    const cards = new Set(sessions.flatMap((session) => session.cards.map((card) => card.id)));
    const answeredCards = new Set([...this.state.answeredCards].filter((card) => cards.has(card)));
    this.update({ sessions: [...sessions, ...this.withUnsent(left)], answeredCards });
    this.confirmQueued(sessions);
    this.forget(left);
    for (const key of renumbered) if (this.openSessions.has(key)) void this.requestOpen(key);
    this.saveSoon('computer');
  }

  private hasUnsent(key: string): boolean {
    return this.drafts.has(key) || this.state.outbox.some((message) => message.sessionKey === key && message.state !== 'delivered');
  }

  /** What stays listed of sessions that left the computer: the ones with something unsent. */
  private withUnsent(left: readonly LocalSession[]): LocalSession[] {
    return left
      .filter((session) => this.hasUnsent(session.key))
      .map((session) => ({ ...session, isGone: true, state: 'idle', since: null, cards: [], queue: [], held: false }));
  }

  private dropEmptyGone(): void {
    const empty = this.state.sessions.filter(
      (session) => session.isGone && !this.hasUnsent(session.key) && !this.openSessions.has(session.key),
    );
    if (empty.length === 0) return;
    this.update({ sessions: this.state.sessions.filter((session) => !empty.includes(session)) });
    this.forget(empty);
    this.saveSoon('computer');
  }

  /** Deletes the local copy of sessions that left the computer, except where something is unsent. */
  private forget(left: readonly LocalSession[]): void {
    const keys = left.map((session) => session.key).filter((key) => !this.hasUnsent(key));
    if (keys.length === 0) return;
    // One that never started leaves nothing to look at, so it does not even stay open.
    for (const { key, record } of left) {
      if (record === null && keys.includes(key) && !this.view(key).conversation?.entries.length) this.openSessions.delete(key);
    }
    const conversations = new Map(this.state.conversations);
    for (const key of keys) {
      if (this.openSessions.has(key)) conversations.set(key, { ...this.view(key), state: 'missing' });
      else conversations.delete(key);
      this.drafts.delete(key);
      clearTimeout(this.saveTimers.get(conversationName(key)));
      this.saveTimers.delete(conversationName(key));
      void this.options.vault.remove(conversationName(key)).catch(() => undefined);
    }
    const isGone = (message: OutgoingMessage) => keys.includes(message.sessionKey) && !this.openSessions.has(message.sessionKey);
    this.update({ conversations, outbox: this.state.outbox.filter((message) => !isGone(message)) });
    this.saveSoon('drafts');
    this.saveSoon('outbox');
    this.dropUnusedImages();
  }

  private async requestOpen(key: string): Promise<void> {
    const session = this.session(key);
    if (!this.isOnline() || !session) return;
    const askedAt = Date.now();
    const { conversation } = this.view(key);
    this.changeView(key, { state: 'opening' });
    const known = conversation ? { gen: conversation.gen, rev: conversation.rev } : {};
    const reply = await this.ask('session.open', { session: session.id, ...known });
    if (!reply || !this.openSessions.has(key)) return;
    if (!reply.ok) {
      this.changeView(key, { state: reply.error.code === 'not_found' ? 'missing' : 'cached' });
      return;
    }
    const update = decodeEntries(reply.data);
    const opened = applyOpened(this.view(key).conversation, update);
    if (!opened) {
      const hadCopy = this.view(key).conversation !== null;
      this.changeView(key, { conversation: null, state: 'cached' });
      if (hadCopy) await this.requestOpen(key);
      return;
    }
    this.changeView(key, { state: 'current' });
    // The computer's copy now covers every message that was delivered before this was asked for.
    const covered = this.state.outbox.filter(
      (message) => message.sessionKey === key && message.state === 'delivered' && message.createdAt < askedAt,
    );
    this.confirm(new Set(covered.map((message) => message.id)));
    this.conversationChanged(key, opened, update.entries);
  }

  private conversationChanged(key: string, conversation: Conversation, changed: readonly Entry[]): void {
    this.changeView(key, { conversation });
    this.confirm(new Set(changed.flatMap((entry) => (entry.sent ? [entry.sent] : []))));
    this.saveSoon(conversationName(key));
  }

  private confirmQueued(sessions: readonly Session[]): void {
    this.confirm(new Set(sessions.flatMap((session) => session.queue.flatMap((queued) => (queued.sent ? [queued.sent] : [])))));
  }

  private confirm(ids: ReadonlySet<string>): void {
    const outbox = withoutConfirmed(this.state.outbox, ids);
    if (outbox === this.state.outbox) return;
    this.update({ outbox });
    this.saveNow('outbox');
    this.dropUnusedImages();
  }

  /** The computer has those of delivered messages. */
  private dropUnusedImages(): void {
    const unsent = this.state.outbox.filter(({ state }) => state !== 'delivered');
    const lists = [...[...this.drafts.values()].map(({ images }) => images), ...unsent.map(({ images = [] }) => images)];
    this.images.keepOnly(new Set([...this.incomingImages, ...lists.flatMap((images) => images.map(({ id }) => id))]));
  }

  private async flushOutbox(): Promise<void> {
    if (this.isFlushing) return;
    this.isFlushing = true;
    try {
      for (;;) {
        const message = nextToSend(this.state.outbox, this.state.upload?.message ?? null, this.epoch);
        if (!message || !this.isOnline()) return;
        const session = this.session(message.sessionKey);
        if (!session) {
          this.changeOutgoing(message.id, { state: 'failed', failure: 'session_gone' });
          continue;
        }
        if (needsUpload(message, this.epoch)) {
          void this.uploadFor(message);
          continue;
        }
        // Saved as sent before it is sent: if the app dies in between, it must not go out twice.
        this.changeOutgoing(message.id, { state: 'sent', epoch: this.epoch });
        await this.saveNow('outbox');
        this.deliver(message, session.id);
      }
    } finally {
      this.isFlushing = false;
    }
  }

  /** The message stays `waiting` meanwhile: a lost connection or a closed app only means starting over. */
  private async uploadFor(message: OutgoingMessage): Promise<void> {
    const { epoch } = this;
    this.update({ upload: { message: message.id, progress: 0 } });
    const failure = await this.uploadImages(message).catch(() => 'interrupted' as const);
    this.update({ upload: null });
    const isWaiting = this.state.outbox.some(({ id, state }) => id === message.id && state === 'waiting');
    if (isWaiting && failure !== 'interrupted') {
      if (failure) this.changeOutgoing(message.id, { state: 'failed', failure });
      // Now it needs no upload any more, and is next in line.
      else this.changeOutgoing(message.id, { epoch });
      void this.saveNow('outbox');
    }
    // Interrupted, this does nothing until the next `hello`.
    void this.flushOutbox();
  }

  /** What went wrong, or null. */
  private async uploadImages(message: OutgoingMessage): Promise<OutgoingMessage['failure']> {
    const { images = [] } = message;
    const total = images.reduce((sum, { size }) => sum + size, 0);
    let done = 0;
    for (const image of images) {
      const data = await this.images.read(image.id);
      if (data === null) return 'image_lost';
      const result = await uploadImage(image, data, {
        put: (args) => this.link.request('image.put', args),
        isCancelled: () => !this.state.outbox.some(({ id }) => id === message.id),
        onProgress: (progress) => this.update({ upload: { message: message.id, progress: (done + progress * image.size) / total } }),
      });
      if (result === 'cancelled') return null;
      if (result !== 'ok') return result === 'bad_request' ? 'image_refused' : result;
      done += image.size;
    }
    return null;
  }

  private deliver(message: OutgoingMessage, session: string): void {
    const images = message.images?.map(({ id }) => id) ?? [];
    const args = { session, text: message.text, when: message.when, ...(images.length > 0 && { images }) };
    this.link.request('message.send', args, message.id).then(
      (reply) => {
        const losses = this.lostImages.get(message.id) ?? 0;
        if (!reply.ok && reply.error.code === 'image_missing' && losses < MAX_IMAGE_LOSSES) {
          this.lostImages.set(message.id, losses + 1);
          // Not carried out, so the same id may be used again once the images are back.
          this.changeOutgoing(message.id, { state: 'waiting', epoch: null });
          this.saveNow('outbox');
          void this.flushOutbox();
          return;
        }
        this.changeOutgoing(message.id, reply.ok ? { state: 'delivered' } : { state: 'failed', failure: reply.error.code });
        this.saveNow('outbox');
        this.dropUnusedImages();
      },
      (error: unknown) => {
        // A lost connection leaves it as sent; the next `hello` decides what to do with it.
        if (error instanceof MessageTooLongError) this.changeOutgoing(message.id, { state: 'failed', failure: 'too_long' });
        this.saveNow('outbox');
      },
    );
  }

  private changeOutgoing(id: string, change: Partial<OutgoingMessage>): void {
    this.update({ outbox: changeMessage(this.state.outbox, id, change) });
  }

  private act(op: string, sessionKey: string, args: object = {}): Promise<ActionResult> {
    return this.perform(op, sessionKey, args).then(({ result }) => result);
  }

  private async actForSession(op: string, sessionKey: string | null, args: object): Promise<StartResult> {
    const { result, data } = await this.perform(op, sessionKey, args);
    if (result !== 'ok') return { result };
    const key = await this.whenListed((data as { session?: unknown } | null)?.session);
    return key === null ? { result: 'lost' } : { result, key };
  }

  private whenListed(id: unknown): Promise<string | null> {
    const find = () => this.state.sessions.find((session) => session.id === id && !session.isGone)?.key ?? null;
    return new Promise((resolve) => {
      const finish = () => {
        clearTimeout(timer);
        stop();
        resolve(find());
      };
      const stop = this.subscribe(() => find() !== null && finish());
      const timer = setTimeout(finish, LISTED_WITHIN_MS);
      if (find() !== null) finish();
    });
  }

  private perform(op: string, sessionKey: string | null, args: object): Promise<{ result: ActionResult; data: unknown }> {
    if (!this.isOnline()) return Promise.resolve({ result: 'offline', data: null });
    return new Promise((resolve) => {
      const finish = (result: ActionResult, data: unknown) => resolve({ result, data });
      const id = this.options.tools.createId();
      const action: PendingAction = { id, op, sessionKey, args, epoch: this.epoch, startedAt: Date.now(), finish };
      this.actions.set(id, action);
      this.sendAction(action);
    });
  }

  private sendAction(action: PendingAction): void {
    const session = action.sessionKey === null ? null : this.session(action.sessionKey);
    if (session === undefined) {
      this.finishAction(action, 'not_found');
      return;
    }
    const args = session ? { session: session.id, ...action.args } : action.args;
    this.link.request(action.op, args, action.id).then(
      (reply) => (reply.ok ? this.finishAction(action, 'ok', reply.data) : this.finishAction(action, reply.error.code)),
      (error: unknown) => {
        if (!(error instanceof ConnectionLostError)) this.finishAction(action, 'bad_request');
        else setTimeout(() => this.finishAction(action, 'lost'), ACTION_RESENT_WITHIN_MS);
      },
    );
  }

  private resendActions(): void {
    for (const action of [...this.actions.values()]) {
      const isRecent = Date.now() - action.startedAt < ACTION_RESENT_WITHIN_MS;
      if (action.epoch === this.epoch && isRecent) this.sendAction(action);
      else this.finishAction(action, 'lost');
    }
  }

  private finishAction(action: PendingAction, result: ActionResult, data: unknown = null): void {
    if (this.actions.delete(action.id)) action.finish(result, data);
  }

  private finishActions(result: ActionResult): void {
    for (const action of [...this.actions.values()]) this.finishAction(action, result);
  }

  // --- Saving

  async saveAll(): Promise<void> {
    await Promise.all([...this.saveTimers.keys()].map((name) => this.saveNow(name)));
  }

  private saveSoon(name: string): void {
    if (this.saveTimers.has(name)) return;
    this.saveTimers.set(name, setTimeout(() => void this.saveNow(name), SAVE_DELAY_MS));
  }

  private saveNow(name: string): Promise<void> {
    clearTimeout(this.saveTimers.get(name));
    this.saveTimers.delete(name);
    const value = this.valueToSave(name);
    // Failing to save must not get in the way of using the app; the computer has the real copy.
    return value === undefined ? Promise.resolve() : this.options.vault.set(name, value).catch(() => undefined);
  }

  private valueToSave(name: string): unknown {
    if (name === 'outbox') return this.state.outbox;
    if (name === 'drafts') return Object.fromEntries(this.drafts);
    if (name === 'computer') {
      const { access, name: computerName, sessions, imageLimits } = this.state;
      // Cards may be answered elsewhere while this device is away, so they are never shown from the cache.
      return { epoch: this.epoch, access, name: computerName, imageLimits, sessions: sessions.map((session) => ({ ...session, cards: [] })) };
    }
    const key = name.slice(CONVERSATION_PREFIX.length);
    const { conversation } = this.view(key);
    return conversation ? ({ conversation: trimConversation(conversation, CACHED_ENTRIES) } satisfies CachedConversation) : undefined;
  }
}

export function isPlainRefusal(answer: CardAnswer): boolean {
  return 'decision' in answer && answer.decision === 'deny' && !answer.feedback;
}

const CONVERSATION_PREFIX = 'conversation/';

function conversationName(key: string): string {
  return CONVERSATION_PREFIX + key;
}

function isSameRecord(a: Session, b: Session): boolean {
  return a.record !== null && a.record === b.record;
}

function newKey(session: Session, epoch: string): string {
  return session.record ?? `${epoch}/${session.id}`;
}
