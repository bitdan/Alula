import { MessageJoiner, splitMessage } from '../protocol/framing';
import { keyPairFrom, respond, type KeyPair, type Transport } from '../protocol/noise';
import { toBase64Url } from '../protocol/bytes';
import { describeBrief, type FakeQuota } from './brief';
import { answerFiles, FILING, type FakeFiles } from './files';
import { finish, FINISHING, FINISHING_ONCE, finishesOf, type FakeTree } from './finishing';
import { answerIssues, ISSUING, startFrom } from './issues';
import { abilitiesOf, describeArchive, isManaging, manage, MANAGING, type FakeArchived } from './managing';
import { FakePictures, type FakeImage } from './pictures';
import { CONTENT, FakeTransfers, HAVE, type FileConnection } from './transfers';
import { answerProgress, describeProgress, describePulls, PROGRESSING, type FakeProgress, type FakePull, type FakeTask } from './progress';

/** Stands in for Alula on the desktop, written from crates/alula-remote/protocol/README.md. For tests and for trying the app. */

export type FakeEntry = {
  id: string;
  at: number;
  rev: number;
  kind: string;
  text: string;
  sent?: string;
  took?: number;
  ended?: number;
  cut?: number;
  /** The conversation can go back to before this question. */
  revert?: boolean;
  /** Those of a question. */
  images?: FakeImage[];
  tokens?: { input: number; output: number };
  tool?: { title: string; result: string; state: string; detail: string; format: string; file?: string; cut?: number };
};

export type FakeCard = { id: string; kind: string; decisions?: string[]; [field: string]: unknown };

export type FakeSession = {
  id: string;
  record?: string;
  title: string;
  agent: string;
  folder: string;
  project?: { path: string; name: string };
  branch?: string;
  state: string;
  since?: number;
  touched: number;
  mode: string;
  /** Set only to differ from what follows from `mode`. */
  modes?: typeof MODES;
  full_auto?: boolean;
  model: string;
  effort: string;
  carry: string[];
  can: string[];
  pinned?: boolean;
  unread?: boolean;
  background?: boolean;
  queue: { text: string; sent?: string; images?: FakeImage[] }[];
  held: boolean;
  cards: FakeCard[];
  gen: string;
  rev: number;
  entries: FakeEntry[];
  /** Full details of tools whose `detail` was cut, by entry. */
  full: Map<string, string>;
  files?: FakeFiles;
  progress?: FakeProgress;
  /** The latest first. */
  pulls?: FakePull[];
  /** Its own worktree, when it has one. */
  tree?: FakeTree;
};

/** What a `setup` card asks about. */
export type FakeSetup = { command: string; folder: string; repo: string; env: string[] };

type Access = 'read' | 'operate' | 'full_auto';
type Device = { key: string; access: Access; results: Map<string, object>; muted: Set<string>; images: Map<string, { size: number; data: string }> };
type Connection = {
  close: () => void;
  send: (message: object) => void;
  device: Device | null;
  hasGreeted: boolean;
  /** The app said that it knows how to send and take files. */
  canTransfer: boolean;
  /** Only on a connection for files. */
  files: FileConnection | null;
  /** What this connection was last told about each open session. */
  open: Map<string, { gen: string; rev: number; lengths: Map<string, [text: number, detail: number]> }>;
  /** Open sessions that also asked for progress. */
  watching: Set<string>;
};
type Request = { id: string; op: string; args: Record<string, unknown> };
export type Outcome = { ok: true; data: object } | { ok: false; error: { code: string; message: string; [field: string]: unknown } };

const MODES = [
  { id: 'plan', name: '规划', full_auto: false },
  { id: 'default', name: '默认', full_auto: false },
  { id: 'bypassPermissions', name: '全自动', full_auto: true },
];
const EFFORTS = [
  { id: 'low', name: '低' },
  { id: 'medium', name: '中' },
  { id: 'high', name: '高' },
];
/** Names double as ids here. */
const MODELS = [
  { id: 'Opus', name: 'Opus', detail: '适合复杂的工作和日常任务', efforts: EFFORTS },
  { id: 'Sonnet', name: 'Sonnet', detail: '简单任务更省', efforts: EFFORTS },
  { id: 'Haiku', name: 'Haiku', detail: '回答最快', efforts: [] },
];
const PROJECTS = [
  { path: 'F:\\project\\Winc', name: 'Winc' },
  { path: 'F:\\project\\alula-mobile', name: 'alula-mobile' },
];
/** What is in each folder; the empty one is the top. */
const FOLDERS: Record<string, string[]> = {
  '': ['C:\\Users\\me', 'F:\\'],
  'C:\\Users\\me': [],
  'F:\\': ['F:\\project'],
  'F:\\project': ['F:\\project\\alula-mobile', 'F:\\project\\unused', 'F:\\project\\Winc'],
  'F:\\project\\unused': [],
};
const projectAt = (path: string) => ({ path, name: path.split('\\').filter(Boolean).at(-1) ?? path });
const usual = { models: MODELS, model: 'Opus', effort: 'medium', modes: MODES, mode: 'default', missing: false };
const AGENTS = [
  { ...usual, id: 'claude' },
  { ...usual, id: 'codex' },
  { id: 'antigravity', missing: true, models: [], modes: [], mode: '' },
];
const CHANGING = ['model.set', 'session.start', 'session.carry', 'session.fork', 'pair', 'message.send', 'turn.stop', 'queue.next', 'card.answer', 'mode.set', 'session.seen', 'session.mute', 'task.stop', ...MANAGING, ...FINISHING_ONCE];
const PAGE = 50;

export const done = (data: object = {}): Outcome => ({ ok: true, data });
export const refuse = (code: string, extra: object = {}): Outcome => ({ ok: false, error: { code, message: code, ...extra } });

type FakeQuestion = { options: unknown[]; multi: boolean; other: boolean };

function areValid(answers: { options: number[]; text: string }[], card: FakeCard): boolean {
  const questions = card.questions as FakeQuestion[];
  return (
    answers.length === questions.length &&
    questions.every(({ options, multi, other }, index) => {
      const answer = answers[index];
      if (!answer) return false;
      const given = answer.options.length + (answer.text ? 1 : 0);
      const isInRange = answer.options.every((option) => option >= 0 && option < options.length);
      const mayWrite = other || options.length === 0;
      return isInRange && new Set(answer.options).size === answer.options.length && (mayWrite || !answer.text) && given > 0 && (multi || given === 1);
    })
  );
}

const asksForSetup = (session: FakeSession) => session.cards.some((card) => card.kind === 'setup');

/** Bytes that base64 stands for. */
const sizeOf = (data: string) => (data.length / 4) * 3 - (/=*$/.exec(data)?.[0].length ?? 0);

export class FakeComputer {
  readonly keys: KeyPair;
  secret: string;
  isSecretUsed = false;
  isPaused = false;
  isPresent = false;
  epoch = 'epoch-1';
  sessions: FakeSession[] = [];
  /** Put away, the latest first. */
  archive: FakeArchived[] = [];
  /** Whether it can pin, rename, archive and delete. An older computer can not. */
  canManage = true;
  /** Whether it shows changes and files. An older computer does not. */
  canShowFiles = true;
  /** Whether it shows plans, background tasks and pull requests. An older computer does not. */
  canShowProgress = true;
  /** Whether it can open pull requests, go back and remove worktrees. An older computer can not. */
  canFinish = true;
  /** How long finishing takes, in milliseconds. */
  finishDelay = 0;
  /** Why the next step of finishing fails: a `why` of the protocol, or `failed`. */
  failure: string | null = null;
  /** How often checks were asked for. */
  rounds = 0;
  /** What was looked at, by session and request: a later request names it by its mark. */
  private readonly looked = new Map<string, { mark: string; value: string }>();
  /** Requests being carried out, and who waits for them. */
  private readonly waiting = new Map<string, ((outcome: Outcome) => void)[]>();
  /** What is left of each account. */
  quotas: FakeQuota[] = [];
  readonly devices = new Map<string, Device>();
  readonly transfers = new FakeTransfers((key, message) => {
    for (const connection of this.connections) if (connection.hasGreeted && connection.device?.key === key && connection.canTransfer) connection.send(message);
  });
  readonly pictures = new FakePictures();
  readonly connections = new Set<Connection>();
  /** Every state-changing request that was really carried out, for counting. */
  readonly executed: Request[] = [];
  readonly pings: Record<string, unknown>[] = [];
  /** Requests whose answer gets lost together with the connection. */
  readonly loseAnswerTo = new Set<string>();
  minProtocol = 2;
  /** Cannot store who switched to full auto. */
  failsFullAuto = false;
  /** What it takes with one message. Null for a computer too old for images. */
  imageLimits: { count: number; bytes: number } | null = { count: 6, bytes: 2 * 1024 * 1024 };
  /** What came with messages, in base64. */
  readonly received: string[][] = [];
  /** Runs after each chunk of an image. */
  onChunk: () => void = () => undefined;
  onMessage: (session: FakeSession, text: string) => void = () => undefined;
  /** Finishes the worktree that was asked for last, instead of after a while. */
  finishWorktree: () => void = () => undefined;
  onAnswer: (session: FakeSession, card: FakeCard, answer: Record<string, unknown>) => void = () => undefined;
  /** The command that prepares a new worktree. Null when there is none. */
  setup: FakeSetup | null = null;
  private readonly approvedSetups = new Set<string>();
  /** What goes on once the setup command is allowed, by session. */
  private readonly preparations = new Map<string, () => void>();
  private counter = 0;

  constructor(private readonly randomBytes: (length: number) => Uint8Array) {
    this.keys = keyPairFrom(randomBytes(32));
    this.secret = toBase64Url(randomBytes(16));
  }

  pairingLink(addresses: readonly string[]): string {
    const list = encodeURIComponent(addresses.join(','));
    return `alula://pair?v=2&k=${toBase64Url(this.keys.publicKey)}&s=${this.secret}&a=${list}`;
  }

  /** A new socket. Returns what to call with its data and when it closes. [isForFiles]: it asked for `/v2/files`. */
  accept(sendBytes: (data: Uint8Array) => void, closeSocket: () => void, isForFiles = false) {
    let transport: Transport | null = null;
    let deviceKey = '';
    const joiner = new MessageJoiner(1024 * 1024);
    const connection: Connection = {
      close: () => {
        this.connections.delete(connection);
        connection.files?.close();
        closeSocket();
      },
      send: (message) => {
        if (!transport || !this.connections.has(connection)) return;
        for (const segment of splitMessage(message, 4 * 1024 * 1024)) sendBytes(transport.sending.encrypt(segment));
      },
      device: null,
      hasGreeted: false,
      canTransfer: false,
      files: null,
      open: new Map(),
      watching: new Set(),
    };
    this.connections.add(connection);
    return {
      closed: () => {
        this.connections.delete(connection);
        connection.files?.close();
      },
      data: (data: Uint8Array) => {
        try {
          if (!transport) {
            const handshake = respond(this.keys, keyPairFrom(this.randomBytes(32)), data);
            transport = handshake.transport;
            deviceKey = toBase64Url(handshake.remotePublicKey);
            connection.device = this.devices.get(deviceKey) ?? null;
            sendBytes(handshake.answer);
            return;
          }
          const segment = transport.receiving.decrypt(data);
          const flag = segment[0] ?? 0;
          if (connection.files && (flag === CONTENT || flag === HAVE)) return connection.files.segment(flag, segment.subarray(1));
          const joined = joiner.add(segment);
          if (joined && isForFiles) this.handleFiles(connection, sendBytes, transport, joined.message as Request);
          else if (joined) this.handle(connection, deviceKey, joined.message as Request & { t: string });
        } catch {
          connection.close();
        }
      },
    };
  }

  // --- What happens on the computer

  addSession(session: Partial<FakeSession> & { id: string }): FakeSession {
    const complete: FakeSession = {
      title: session.id,
      agent: 'claude',
      folder: 'Winc',
      project: PROJECTS[0],
      state: 'idle',
      touched: Date.now(),
      mode: 'default',
      model: 'Opus',
      effort: '中',
      carry: ['codex'],
      can: ['steer', 'fork'],
      queue: [],
      held: false,
      cards: [],
      gen: this.nextId('g'),
      rev: 0,
      entries: [],
      full: new Map(),
      ...session,
    };
    this.sessions.push(complete);
    this.changed(complete);
    return complete;
  }

  removeSession(id: string): void {
    this.sessions = this.sessions.filter((session) => session.id !== id);
    this.broadcast({ t: 'event', event: 'sessions', data: { changed: [], removed: [id] } });
  }

  /** Opened on the computer out of its history: the same record under a new id, in one event. */
  renumberSession(session: FakeSession, id: string): void {
    const removed = [session.id];
    Object.assign(session, { id, gen: this.nextId('g') });
    for (const connection of this.connections) {
      if (connection.hasGreeted) connection.send({ t: 'event', event: 'sessions', data: { changed: [this.describe(session, connection)], removed } });
    }
  }

  addEntry(session: FakeSession, entry: Partial<FakeEntry> & { kind: string }): FakeEntry {
    const at = (session.entries.at(-1)?.at ?? -1) + 1;
    const complete = { text: '', ...entry, id: `e${at}`, at, rev: ++session.rev };
    session.entries.push(complete);
    this.syncEntries(session);
    return complete;
  }

  changeEntry(session: FakeSession, entry: FakeEntry, change: Partial<FakeEntry>): void {
    Object.assign(entry, change, { rev: ++session.rev });
    this.syncEntries(session);
  }

  /** Goes back in history: a new `gen`, everything after `count` entries is gone. */
  rewind(session: FakeSession, count: number): void {
    session.gen = this.nextId('g');
    session.entries = session.entries.slice(0, count);
    this.syncEntries(session);
  }

  setSession(session: FakeSession, change: Partial<FakeSession>): void {
    Object.assign(session, { touched: Date.now() }, change);
    this.changed(session);
  }

  changeTask(session: FakeSession, task: FakeTask, change: Partial<FakeTask>): void {
    Object.assign(task, change);
    this.setProgress(session, {});
  }

  setProgress(session: FakeSession, change: Partial<FakeProgress>): void {
    // Changed in place: a restart copies the sessions, but not what they are doing.
    session.progress ??= { plan: [], agents: [], tasks: [] };
    Object.assign(session.progress, change);
    const current = this.sessions.find((candidate) => candidate.record === session.record) ?? session;
    for (const connection of this.connections) if (connection.watching.has(current.id)) this.sendProgress(current, connection);
    if (change.plan && current.state === 'running') this.changed(current);
  }

  setAccess(access: Access): void {
    for (const device of this.devices.values()) device.access = access;
    this.broadcast({ t: 'event', event: 'access', data: { access } });
  }

  setPresent(present: boolean): void {
    this.isPresent = present;
    this.broadcast({ t: 'event', event: 'present', data: { present } });
  }

  revoke({ sayGoodbye = true } = {}): void {
    this.devices.clear();
    this.goodbye(sayGoodbye ? 'revoked' : null);
  }

  /** Alula was closed and opened again: new `epoch`, new session ids, no memory of answers. */
  restart(): void {
    this.goodbye('quit');
    this.epoch = this.nextId('epoch-');
    // Nothing was made yet for those that still ask whether to run the setup command.
    this.sessions = this.sessions.filter((session) => !asksForSetup(session)).map((session) => ({
      ...session,
      id: this.nextId('s'),
      gen: this.nextId('g'),
      // Read back from the agent's own record, which knows nothing about requests.
      entries: session.entries.map(({ sent: _, ...entry }) => entry),
    }));
    for (const device of this.devices.values()) {
      device.results.clear();
      device.images.clear();
    }
  }

  goodbye(reason: string | null): void {
    if (reason) this.broadcast({ t: 'event', event: 'bye', data: { reason } });
    this.cutConnections();
  }

  /** Says goodbye, or just goes quiet, and refuses connections for a while. */
  pause(duration: number, reason: string | null): void {
    this.isPaused = true;
    this.goodbye(reason);
    setTimeout(() => (this.isPaused = false), duration);
  }

  cutConnections(): void {
    for (const connection of [...this.connections]) connection.close();
  }

  // --- Requests

  private handleFiles(connection: Connection, sendBytes: (data: Uint8Array) => void, transport: Transport, request: Request): void {
    const { device } = connection;
    if (!device || !this.devices.has(device.key)) {
      connection.send({ t: 'res', id: request.id, ...refuse('not_paired') });
      return connection.close();
    }
    const sendSegment = (segment: Uint8Array) => void (this.connections.has(connection) && sendBytes(transport.sending.encrypt(segment)));
    // The first request says what this connection is for.
    connection.files ??=
      request.op === 'media.get'
        ? this.pictures.connect(device.key, () => this.sessions, connection.send, sendSegment, connection.close)
        : this.transfers.connect(device.key, connection.send, sendSegment, connection.close);
    connection.files.request(request.op, request.args ?? {}, (outcome) => connection.send({ t: 'res', id: request.id, ...outcome }));
  }

  private handle(connection: Connection, deviceKey: string, request: Request & { t: string }): void {
    if (request.t !== 'req' || !request.id) return;
    const answer = (outcome: Outcome) => {
      if (this.loseAnswerTo.delete(request.op)) connection.close();
      else connection.send({ t: 'res', id: request.id, ...outcome });
    };
    const args = request.args ?? {};
    if (request.op === 'pair') {
      answer(this.pair(connection, deviceKey, args));
      return;
    }
    if (!connection.device || !this.devices.has(deviceKey)) {
      answer(refuse('not_paired'));
      connection.close();
      return;
    }
    if (request.op === 'hello') {
      answer(this.hello(connection, args));
      const items = connection.canTransfer && connection.device ? this.transfers.unfinished(connection.device.key) : [];
      if (items.length > 0) connection.send({ t: 'event', event: 'transfers', data: { items } });
      return;
    }
    if (!connection.hasGreeted) {
      answer(refuse('bad_request'));
      return;
    }
    const { results } = connection.device;
    const isChanging = CHANGING.includes(request.op);
    const earlier = results.get(request.id);
    if (isChanging && earlier) {
      answer(earlier as Outcome);
      return;
    }
    if (this.finishDelay > 0 && FINISHING.includes(request.op) && !this.waiting.has(request.id)) {
      const { device } = connection;
      this.waiting.set(request.id, [answer]);
      setTimeout(() => {
        const outcome = this.carryOut(connection, device, request, args);
        this.record(device, request, outcome);
        this.waiting.get(request.id)?.forEach((reply) => reply(outcome));
        this.waiting.delete(request.id);
      }, this.finishDelay);
      return;
    }
    const waiting = this.waiting.get(request.id);
    if (waiting) {
      waiting.push(answer);
      return;
    }
    const outcome = this.carryOut(connection, connection.device, request, args);
    this.record(connection.device, request, outcome);
    answer(outcome);
  }

  private record(device: Device, request: Request, outcome: Outcome): void {
    const wasTried = outcome.ok || outcome.error.code === 'failed';
    if (!CHANGING.includes(request.op) || !wasTried) return;
    device.results.set(request.id, outcome);
    this.executed.push(request);
  }

  private pair(connection: Connection, deviceKey: string, args: Record<string, unknown>): Outcome {
    const known = this.devices.get(deviceKey);
    if (!known) {
      if (this.isSecretUsed || args.secret !== this.secret) return refuse('pair_failed');
      this.isSecretUsed = true;
    }
    const device = known ?? { key: deviceKey, access: 'operate' as const, results: new Map(), muted: new Set<string>(), images: new Map() };
    this.devices.set(deviceKey, device);
    connection.device = device;
    return done({ access: device.access });
  }

  private hello(connection: Connection, args: Record<string, unknown>): Outcome {
    if (args.protocol !== this.minProtocol) return refuse('unsupported_version', { min: this.minProtocol, max: this.minProtocol });
    connection.hasGreeted = true;
    connection.canTransfer = args.transfer === true && this.transfers.limits !== null;
    for (const other of [...this.connections]) {
      if (other === connection || other.device !== connection.device || !other.hasGreeted) continue;
      other.send({ t: 'event', event: 'bye', data: { reason: 'replaced' } });
      other.close();
    }
    return done({
      protocol: this.minProtocol,
      capabilities: { eventBatch: 1 }, // The simulator delivers events individually.
      epoch: this.epoch,
      access: connection.device?.access,
      computer: { name: 'FAKE-PC', version: '0.0.0', platform: 'windows' },
      present: this.isPresent,
      ...(this.imageLimits && { images: this.imageLimits }),
      ...(this.canManage && { archive: true }),
      ...(this.canShowFiles && { files: true }),
      ...(this.canShowProgress && { progress: true }),
      ...(this.canFinish && { finish: true }),
      ...(this.transfers.limits && { transfer: this.transfers.limits }),
      sessions: this.sessions.map((session) => this.describe(session, connection)),
    });
  }

  private carryOut(connection: Connection, device: Device, request: Request, args: Record<string, unknown>): Outcome {
    if (request.op === 'ping') {
      this.pings.push(args);
      return done();
    }
    if (request.op.startsWith('transfer.')) return this.transfers.answer(device.key, request.op, args);
    if (request.op === 'start.options' || request.op === 'session.start') {
      if (device.access === 'read') return refuse('forbidden');
      return request.op === 'session.start' ? this.startSession(device, request.id, args) : done({ projects: PROJECTS, agents: AGENTS, agent: 'claude', worktree: true, images: this.imageLimits !== undefined, issues: this.canFinish });
    }
    if (ISSUING.includes(request.op)) {
      if (!this.canFinish) return refuse('unknown_op');
      if (device.access === 'read') return refuse('forbidden');
      return answerIssues(request.op, args, this.takeFailure());
    }
    if (request.op === 'folder.list') {
      if (device.access === 'read') return refuse('forbidden');
      const path = typeof args.path === 'string' ? args.path : undefined;
      const folders = FOLDERS[path ?? ''];
      if (!folders) return refuse('not_found');
      const parent = Object.keys(FOLDERS).find((candidate) => candidate !== '' && FOLDERS[candidate]?.includes(path ?? ''));
      return done({ path, parent, folders: folders.map(projectAt), more: false });
    }
    if (isManaging(request.op, args)) {
      if (!this.canManage) return refuse('unknown_op');
      return manage(this, device.access, request.op, args);
    }
    if (request.op === 'quota.get') return done({ agents: this.quotas });
    if (request.op === 'archive.list') return this.canManage ? done(describeArchive(this)) : refuse('unknown_op');
    if (request.op === 'image.put') return this.imageLimits ? this.putImage(device, args) : refuse('unknown_op');
    const session = this.sessions.find((candidate) => candidate.id === args.session);
    const operating = ['model.set', 'session.carry', 'session.fork', 'message.send', 'turn.stop', 'queue.next', 'card.answer', 'mode.set', 'task.stop'].includes(request.op);
    if (operating && device.access === 'read') return refuse('forbidden');
    if (!session) return refuse('not_found');
    if (FILING.includes(request.op)) return this.canShowFiles ? answerFiles(session, device.access, request.op, args) : refuse('unknown_op');
    if (FINISHING.includes(request.op)) return this.canFinish ? finish(this, device.access, session, request.op, args) : refuse('unknown_op');
    if (PROGRESSING.includes(request.op)) return this.canShowProgress ? answerProgress(this, session, request.op, args) : refuse('unknown_op');
    switch (request.op) {
      case 'session.open':
        // After the answer to this request.
        if (this.canShowProgress && args.progress === true) {
          connection.watching.add(session.id);
          queueMicrotask(() => this.sendProgress(session, connection));
        } else connection.watching.delete(session.id);
        return this.openSession(connection, session, args);
      case 'session.close':
        connection.open.delete(session.id);
        connection.watching.delete(session.id);
        return done();
      case 'session.before': {
        const index = session.entries.findIndex((entry) => entry.id === args.before);
        if (args.gen !== session.gen || index < 0) return refuse('not_found');
        const start = Math.max(0, index - PAGE);
        return done({ entries: session.entries.slice(start, index), more: start > 0 });
      }
      case 'entry.get': {
        const entry = session.entries.find((candidate) => candidate.id === args.entry);
        if (args.gen !== session.gen || !entry) return refuse('not_found');
        const detail = session.full.get(entry.id);
        const { cut: _, ...tool } = entry.tool ?? { title: '', result: '', state: 'ok', detail: '', format: 'output' };
        return done({ entry: detail ? { ...entry, tool: { ...tool, detail } } : entry });
      }
      case 'message.send':
      {
        const images = this.takeImages(device, args);
        if (images === undefined) return refuse('image_missing');
        return this.receiveMessage(session, request.id, String(args.text), args.when === 'now', images);
      }
      case 'turn.stop':
        if (asksForSetup(session)) {
          this.removeSession(session.id);
          return done();
        }
        this.setSession(session, { state: 'idle', since: undefined, held: session.queue.length > 0, cards: [] });
        this.addEntry(session, { kind: 'note', text: '已停止' });
        return done();
      case 'queue.next': {
        const [next, ...queue] = session.queue;
        if (!session.held || !next) return refuse('not_possible');
        this.setSession(session, { queue, held: queue.length > 0 });
        this.startTurn(session, next.text, next.sent, next.images);
        return done();
      }
      case 'card.answer': {
        const card = session.cards.find((candidate) => candidate.id === args.card);
        if (!card) return refuse('already_handled');
        if (card.kind === 'computer') return refuse('needs_computer');
        const answer = args.answer as Record<string, unknown>;
        if (answer.decision !== undefined && !card.decisions?.includes(String(answer.decision))) return refuse('bad_request');
        if (Array.isArray(answer.answers) && !areValid(answer.answers, card)) return refuse('bad_request');
        if (card.kind === 'setup') return this.answerSetup(session, card, answer.decision === 'allow');
        // Only Claude ends a plan that is refused without a comment.
        const staysOpen = card.kind === 'plan' && answer.decision === 'deny' && !answer.feedback && session.agent !== 'claude';
        if (staysOpen) {
          this.setSession(session, { mode: 'plan' });
          return done();
        }
        this.setSession(session, { cards: session.cards.filter((candidate) => candidate !== card), state: 'running' });
        this.onAnswer(session, card, answer);
        return done();
      }
      case 'mode.set': {
        const mode = MODES.find((candidate) => candidate.id === args.mode);
        if (!mode) return refuse('bad_request');
        if (mode.full_auto && device.access !== 'full_auto') return refuse('forbidden');
        if (mode.full_auto && this.failsFullAuto) return refuse('failed');
        this.setSession(session, { full_auto: undefined, mode: mode.id, held: session.queue.length > 0 });
        return done({ mode: mode.id });
      }
      case 'session.options': {
        const effort = EFFORTS.find((candidate) => candidate.name === session.effort)?.id;
        return done({ models: MODELS, model: session.model, effort });
      }
      case 'model.set': {
        const model = MODELS.find((candidate) => candidate.id === (args.model ?? session.model));
        const effort = model?.efforts.find((candidate) => candidate.id === args.effort || (!args.effort && candidate.name === session.effort));
        if (!model || (args.effort && !effort)) return refuse('bad_request');
        this.setSession(session, { model: model.id, effort: effort?.name ?? '' });
        return done();
      }
      case 'session.carry': {
        const agent = String(args.agent);
        if (!session.carry.includes(agent)) return refuse('not_possible');
        const { title, folder, project } = session;
        const id = this.nextId('s');
        const next = this.addSession({ id, record: `${agent}:${id}`, title, folder, project, agent, carry: ['claude'] });
        for (const { kind, text } of session.entries.filter((entry) => entry.text)) this.addEntry(next, { kind, text });
        return done({ session: next.id });
      }
      case 'session.fork': {
        const last = session.entries.findIndex((entry) => entry.id === args.entry);
        if (args.gen !== session.gen || last < 0) return refuse('not_found');
        if (!session.can.includes('fork') || session.entries[last]?.ended === undefined || session.state === 'running') return refuse('not_possible');
        return done({ session: this.fork(session, last + 1).id });
      }
      case 'session.seen':
        if (session.state === 'done' || session.unread) this.setSession(session, { state: session.state === 'done' ? 'idle' : session.state, unread: false });
        return done();
      case 'session.mute':
        if (args.muted === true) device.muted.add(session.id);
        else device.muted.delete(session.id);
        this.changed(session);
        return done();
      default:
        return refuse('unknown_op');
    }
  }

  /** A new session with the first `count` entries. */
  fork(session: FakeSession, count: number): FakeSession {
    const { title, folder, project, agent } = session;
    const id = this.nextId('s');
    const next = this.addSession({ id, record: `${agent}:${id}`, title: `${title}（分叉）`, folder, project, agent });
    for (const { kind, text, tool, took, tokens, ended, images } of session.entries.slice(0, count)) this.addEntry(next, { kind, text, tool, took, tokens, ended, images });
    return next;
  }

  /** The pictures of a message as the conversation lists them, or nothing when one is not there. */
  private takeImages(device: Device, args: Record<string, unknown>): FakeImage[] | undefined {
    // An older computer does not know the field, and sends the words alone.
    const ids = this.imageLimits && Array.isArray(args.images) ? args.images.map(String) : [];
    const images = ids.flatMap((id) => device.images.get(id) ?? []);
    if (images.length < ids.length || images.some(({ size, data }) => sizeOf(data) < size)) return undefined;
    ids.forEach((id) => device.images.delete(id));
    if (ids.length > 0) this.received.push(images.map(({ data }) => data));
    return images.map(({ data }) => this.pictures.take(Uint8Array.from(Buffer.from(data, 'base64'))));
  }

  private startSession(device: Device, sent: string, args: Record<string, unknown>): Outcome {
    const isKnown = Object.values(FOLDERS).some((folders) => folders.includes(String(args.project)));
    const project = isKnown ? projectAt(String(args.project)) : undefined;
    if (!project) return refuse('not_found');
    const mode = MODES.find((candidate) => candidate.id === (args.mode ?? 'default'));
    if (!mode || !AGENTS.some((agent) => agent.id === args.agent)) return refuse('bad_request');
    if (mode.full_auto && device.access !== 'full_auto') return refuse('forbidden');
    if (args.worktree === true && project.name === 'unused') return refuse('not_possible');
    // An older computer does not know the field, and sends the words alone.
    const issue = args.issue !== undefined && this.canFinish ? startFrom(args.issue, this.takeFailure()) : undefined;
    if (issue && 'ok' in issue) return issue;
    if (issue && args.worktree !== true) return refuse('bad_request');
    const said = String(args.text);
    const images = this.takeImages(device, args);
    if (images === undefined) return refuse('image_missing');
    const text = issue ? `${said}\n\n↳ ${issue.title}` : said;
    const effort = EFFORTS.find((candidate) => candidate.id === args.effort)?.name ?? '';
    const id = this.nextId('s');
    const record = `${String(args.agent)}:${id}`;
    const asks = args.worktree === true && this.setup !== null && !this.approvedSetups.has(JSON.stringify(this.setup));
    const session = this.addSession({
      id,
      ...(asks ? {} : { record }),
      title: issue?.title ?? String(args.text),
      agent: String(args.agent),
      folder: project.name,
      project,
      mode: mode.id,
      model: String(args.model ?? 'Opus'),
      effort,
    });
    if (args.worktree === true) {
      const prepare = () => {
        this.setSession(session, { state: 'preparing', branch: issue?.branch ?? 'agent/task', cards: [] });
        this.finishWorktree = () => {
          if (session.state !== 'preparing') return;
          this.setSession(session, { record, queue: session.queue.slice(1) });
          this.startTurn(session, text, sent, images);
        };
        setTimeout(this.finishWorktree, 3000);
      };
      session.queue = [{ text, sent, images }];
      if (asks && this.setup) {
        this.preparations.set(session.id, prepare);
        this.setSession(session, { state: 'asking', cards: [this.setupCard(this.setup)] });
      } else prepare();
    } else {
      this.startTurn(session, text, sent, images);
    }
    return done({ session: session.id });
  }

  private setupCard(setup: FakeSetup): FakeCard {
    return { id: this.nextId('c'), kind: 'setup', ...setup, decisions: ['allow', 'deny'] };
  }

  private answerSetup(session: FakeSession, card: FakeCard, isAllowed: boolean): Outcome {
    if (!isAllowed) {
      this.removeSession(session.id);
      return done();
    }
    const { command, folder, repo, env } = card as unknown as FakeSetup;
    const asked = JSON.stringify({ command, folder, repo, env });
    if (this.setup && asked !== JSON.stringify(this.setup)) {
      this.setSession(session, { cards: [this.setupCard(this.setup)] });
      return refuse('already_handled');
    }
    this.approvedSetups.add(asked);
    this.preparations.get(session.id)?.();
    return done();
  }

  private putImage(device: Device, args: Record<string, unknown>): Outcome {
    if (device.access === 'read') return refuse('forbidden');
    const [id, size, at] = [String(args.image), Number(args.size), Number(args.at)];
    if (size > (this.imageLimits?.bytes ?? 0)) return refuse('bad_request');
    const image = device.images.get(id) ?? { size, data: '' };
    if (at === sizeOf(image.data)) image.data += String(args.data);
    device.images.set(id, image);
    const have = sizeOf(image.data);
    this.onChunk();
    return done({ have });
  }

  receiveMessage(session: FakeSession, sent: string | undefined, text: string, isNow: boolean, images: FakeImage[] = []): Outcome {
    const isBusy = ['running', 'asking', 'preparing'].includes(session.state);
    if (isNow && isBusy) {
      if (!session.can.includes('steer')) return refuse('not_possible');
      this.addEntry(session, { kind: 'user', text, sent, ...(images.length > 0 && { images }) });
      return done({ as: 'steered' });
    }
    if (isBusy || session.held) {
      this.setSession(session, { queue: [...session.queue, { text, sent, images }] });
      return done({ as: session.held ? 'held' : 'queued' });
    }
    this.startTurn(session, text, sent, images);
    return done({ as: 'sent' });
  }

  startTurn(session: FakeSession, text: string, sent?: string, images: FakeImage[] = []): void {
    this.addEntry(session, { kind: 'user', text, sent, ...(images.length > 0 && { images }) });
    this.setSession(session, { state: 'running', since: Date.now() });
    this.onMessage(session, text);
  }

  private openSession(connection: Connection, session: FakeSession, args: Record<string, unknown>): Outcome {
    const newer = session.entries.filter((entry) => entry.rev > Number(args.rev));
    const reset = args.gen !== session.gen || newer.length > PAGE;
    const entries = reset ? session.entries.slice(-PAGE) : newer;
    this.remember(connection, session);
    const { gen, rev } = session;
    const more = entries.length < session.entries.length;
    return done(reset ? { gen, rev, reset, more, entries } : { gen, rev, reset, entries });
  }

  // --- Events

  private sendProgress(session: FakeSession, connection: Connection): void {
    connection.send({ t: 'event', event: 'progress', data: describeProgress(session) });
  }

  private syncEntries(session: FakeSession): void {
    for (const connection of this.connections) {
      const told = connection.open.get(session.id);
      if (!told) continue;
      const base = { session: session.id, gen: session.gen, rev: session.rev };
      if (told.gen !== session.gen) {
        const entries = session.entries.slice(-PAGE);
        const more = entries.length < session.entries.length;
        this.remember(connection, session);
        connection.send({ t: 'event', event: 'entries', data: { ...base, reset: true, more, entries, append: [] } });
        continue;
      }
      const entries: FakeEntry[] = [];
      const append: object[] = [];
      for (const entry of session.entries.filter((candidate) => candidate.rev > told.rev)) {
        const lengths = told.lengths.get(entry.id);
        const [text, detail] = [entry.text.length, entry.tool?.detail.length ?? 0];
        const isGrowth = lengths && entry.took === undefined && entry.tool?.state !== 'ok' && text >= lengths[0] && detail >= lengths[1];
        if (isGrowth) {
          const grown = { text: entry.text.slice(lengths[0]), detail: entry.tool?.detail.slice(lengths[1]) };
          append.push({ id: entry.id, base: told.rev, rev: entry.rev, ...grown, cut: entry.cut, detail_cut: entry.tool?.cut });
        } else entries.push(entry);
      }
      this.remember(connection, session);
      connection.send({ t: 'event', event: 'entries', data: { ...base, reset: false, entries, append } });
    }
  }

  private remember(connection: Connection, session: FakeSession): void {
    const lengths = new Map(session.entries.map((entry) => [entry.id, [entry.text.length, entry.tool?.detail.length ?? 0] as [number, number]]));
    connection.open.set(session.id, { gen: session.gen, rev: session.rev, lengths });
  }

  private changed(session: FakeSession): void {
    for (const connection of this.connections) {
      if (!connection.hasGreeted) continue;
      connection.send({ t: 'event', event: 'sessions', data: { changed: [this.describe(session, connection)], removed: [] } });
    }
  }

  private describe(session: FakeSession, connection: Connection): object {
    const { gen: _gen, rev: _rev, entries: _entries, full: _full, files: _files, progress: _progress, pulls: _pulls, tree: _tree, ...shown } = session;
    const full_auto = MODES.find((mode) => mode.id === session.mode)?.full_auto ?? false;
    const managing = this.canManage && { can: [...session.can, ...abilitiesOf(session), ...(this.canFinish ? finishesOf(session) : [])], pinned: session.pinned ?? false, unread: session.unread ?? false };
    const queue = session.queue.map(({ text, sent, images }) => ({ text, sent, ...(images?.length && { images: images.length }) }));
    return { modes: MODES, ...shown, ...describeBrief(session), queue, ...managing, ...(this.canShowProgress && describePulls(session)), full_auto: shown.full_auto ?? full_auto, muted: connection.device?.muted.has(session.id) ?? false };
  }

  /** The reason that the next step was told to go wrong for. */
  private takeFailure(): string | undefined {
    const why = this.failure ?? undefined;
    this.failure = null;
    return why;
  }

  /** Remembers what a device is about to see, and returns its mark. */
  keep(session: FakeSession, op: string, value: string): string {
    const mark = this.nextId('m');
    this.looked.set(`${session.id} ${op}`, { mark, value });
    return mark;
  }

  kept(session: FakeSession, op: string, mark: unknown): string | undefined {
    const looked = this.looked.get(`${session.id} ${op}`);
    return looked?.mark === mark ? looked?.value : undefined;
  }

  forget(session: FakeSession, op: string): void {
    this.looked.delete(`${session.id} ${op}`);
  }

  private broadcast(message: object): void {
    for (const connection of this.connections) if (connection.hasGreeted) connection.send(message);
  }

  nextId(prefix: string): string {
    this.counter += 1;
    return `${prefix}${this.counter}`;
  }
}
