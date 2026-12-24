import type {
  Access,
  ByeReason,
  Card,
  ComputerMessage,
  Decision,
  EntriesUpdate,
  Entry,
  EntryAppend,
  EntryKind,
  ErrorCode,
  Folders,
  Hello,
  ImageLimits,
  ModelOptions,
  PermissionMode,
  Project,
  RemoteError,
  Session,
  SessionState,
  StartOptions,
  ToolDetail,
} from './types';

/**
 * Turns what the computer sent into this app's types. A newer computer may send fields and kinds
 * this version does not know: unknown fields are dropped and unknown kinds become what the
 * protocol says to show instead. Nothing here throws.
 */

type Fields = Record<string, unknown>;

const fields = (value: unknown): Fields => (typeof value === 'object' && value !== null ? (value as Fields) : {});
const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
const text = (value: unknown): string => (typeof value === 'string' ? value : '');
const textOrNull = (value: unknown): string | null => (typeof value === 'string' ? value : null);
const numberOrNull = (value: unknown): number | null => (typeof value === 'number' ? value : null);
const count = (value: unknown): number => numberOrNull(value) ?? 0;

function oneOf<T extends string>(value: unknown, known: readonly T[], otherwise: T): T {
  return known.find((candidate) => candidate === value) ?? otherwise;
}

const STATES: readonly SessionState[] = ['asking', 'failed', 'preparing', 'running', 'done', 'idle'];
const DECISIONS: readonly Decision[] = ['allow', 'allow_remember', 'deny', 'cancel'];
const ENTRY_KINDS: readonly EntryKind[] = ['user', 'agent', 'plan', 'note', 'tool', 'error'];
const BYE_REASONS: readonly ByeReason[] = ['quit', 'disabled', 'revoked', 'replaced'];
const ERROR_CODES: readonly ErrorCode[] = [
  'bad_request',
  'unknown_op',
  'unsupported_version',
  'not_paired',
  'pair_failed',
  'forbidden',
  'not_found',
  'already_handled',
  'image_missing',
  'not_possible',
  'needs_computer',
  'failed',
];

export function decodeMessage(value: unknown): ComputerMessage {
  const message = fields(value);
  if (message.t === 'res') {
    const id = text(message.id);
    if (message.ok === true) return { type: 'response', id, ok: true, data: message.data };
    return { type: 'response', id, ok: false, error: decodeError(message.error) };
  }
  if (message.t !== 'event') return { type: 'unknown' };
  const data = fields(message.data);
  switch (message.event) {
    case 'sessions':
      return {
        type: 'sessions',
        changed: list(data.changed).map(decodeSession),
        removed: list(data.removed).map(text),
      };
    case 'entries':
      return { type: 'entries', session: text(data.session), update: decodeEntries(data) };
    case 'access':
      return { type: 'access', access: decodeAccess(data.access) };
    case 'present':
      return { type: 'present', present: data.present === true };
    case 'bye':
      return { type: 'bye', reason: BYE_REASONS.find((reason) => reason === data.reason) ?? null };
    default:
      return { type: 'unknown' };
  }
}

/** An access level this version does not know gets the least rights. */
export function decodeAccess(value: unknown): Access {
  return oneOf<Access>(value, ['read', 'operate', 'full_auto'], 'read');
}

export function decodeHello(value: unknown): Hello {
  const data = fields(value);
  const computer = fields(data.computer);
  return {
    protocol: count(data.protocol),
    epoch: text(data.epoch),
    access: decodeAccess(data.access),
    computer: { name: text(computer.name), version: text(computer.version), platform: text(computer.platform) },
    present: data.present === true,
    images: decodeImageLimits(data.images),
    sessions: list(data.sessions).map(decodeSession),
  };
}

function decodeImageLimits(value: unknown): ImageLimits | null {
  const limits = fields(value);
  const [images, bytes] = [count(limits.count), count(limits.bytes)];
  return images > 0 && bytes > 0 ? { count: images, bytes } : null;
}

export function decodeEntries(value: unknown): EntriesUpdate {
  const data = fields(value);
  return {
    gen: text(data.gen),
    rev: count(data.rev),
    reset: data.reset === true,
    more: data.more === true,
    entries: list(data.entries).map(decodeEntry),
    append: list(data.append).map(decodeAppend),
  };
}

export function decodeEntry(value: unknown): Entry {
  const entry = fields(value);
  const tokens = fields(entry.tokens);
  return {
    id: text(entry.id),
    at: count(entry.at),
    rev: count(entry.rev),
    kind: oneOf(entry.kind, ENTRY_KINDS, 'note'),
    text: text(entry.text),
    cut: numberOrNull(entry.cut),
    sent: textOrNull(entry.sent),
    tool: entry.kind === 'tool' ? decodeTool(entry.tool) : null,
    took: numberOrNull(entry.took),
    tokens: entry.tokens ? { input: count(tokens.input), output: count(tokens.output) } : null,
  };
}

function decodeTool(value: unknown): ToolDetail {
  const tool = fields(value);
  return {
    title: text(tool.title),
    result: text(tool.result),
    state: oneOf(tool.state, ['running', 'ok', 'failed'], 'ok'),
    detail: text(tool.detail),
    format: oneOf(tool.format, ['output', 'diff', 'thinking'], 'output'),
    cut: numberOrNull(tool.cut),
  };
}

function decodeAppend(value: unknown): EntryAppend {
  const append = fields(value);
  return {
    id: text(append.id),
    base: count(append.base),
    rev: count(append.rev),
    text: text(append.text),
    detail: text(append.detail),
    cut: numberOrNull(append.cut),
    detailCut: numberOrNull(append.detail_cut),
  };
}

function decodeSession(value: unknown): Session {
  const session = fields(value);
  return {
    id: text(session.id),
    record: textOrNull(session.record),
    title: text(session.title),
    agent: text(session.agent),
    folder: text(session.folder),
    project: session.project ? decodeProject(session.project) : null,
    branch: textOrNull(session.branch),
    state: oneOf(session.state, STATES, 'idle'),
    since: numberOrNull(session.since),
    touched: count(session.touched),
    mode: text(session.mode),
    fullAuto: session.full_auto === true,
    modes: list(session.modes).map(decodeMode),
    model: textOrNull(session.model),
    effort: text(session.effort),
    carry: list(session.carry).map(text),
    canSteer: list(session.can).includes('steer'),
    queue: list(session.queue).map((item) => {
      const queued = fields(item);
      return { text: text(queued.text), sent: textOrNull(queued.sent), cut: numberOrNull(queued.cut) };
    }),
    held: session.held === true,
    cards: list(session.cards).map(decodeCard),
    muted: session.muted === true,
  };
}

function decodeProject(value: unknown): Project {
  const project = fields(value);
  return { path: text(project.path), name: text(project.name) };
}

export function decodeFolders(value: unknown): Folders {
  const data = fields(value);
  return { path: textOrNull(data.path), parent: textOrNull(data.parent), folders: list(data.folders).map(decodeProject), more: data.more === true };
}

function decodeMode(value: unknown): PermissionMode {
  const mode = fields(value);
  return { id: text(mode.id), name: text(mode.name), fullAuto: mode.full_auto === true };
}

export function decodeModelOptions(value: unknown): ModelOptions {
  const data = fields(value);
  return {
    models: list(data.models).map((item) => {
      const model = fields(item);
      const efforts = list(model.efforts).map((effort) => ({ id: text(fields(effort).id), name: text(fields(effort).name) }));
      return { id: text(model.id), name: text(model.name), detail: text(model.detail), efforts };
    }),
    model: textOrNull(data.model),
    effort: textOrNull(data.effort),
  };
}

export function decodeStartOptions(value: unknown): StartOptions {
  const data = fields(value);
  return {
    projects: list(data.projects).map(decodeProject),
    agents: list(data.agents).map((item) => {
      const agent = fields(item);
      return {
        ...decodeModelOptions(agent),
        id: text(agent.id),
        isMissing: agent.missing === true,
        help: text(agent.help),
        modes: list(agent.modes).map(decodeMode),
        mode: text(agent.mode),
      };
    }),
    agent: text(data.agent),
    // An older computer would ignore the wish, and start right in the project.
    canUseWorktree: data.worktree === true,
  };
}

function decodeCard(value: unknown): Card {
  const card = fields(value);
  const id = text(card.id);
  const decidable = {
    id,
    decisions: decodeDecisions(card.decisions),
    remember: decodeRemember(card.remember),
  };
  const reason = text(card.reason);
  switch (card.kind) {
    case 'command':
      return { ...decidable, kind: 'command', command: text(card.command), folder: text(card.folder), reason };
    case 'files':
      return {
        ...decidable,
        kind: 'files',
        reason,
        files: list(card.files).map((item) => {
          const file = fields(item);
          return {
            path: text(file.path),
            change: oneOf(file.change, ['add', 'update', 'delete'], 'update'),
            diff: text(file.diff),
            cut: numberOrNull(file.cut),
          };
        }),
      };
    case 'permissions':
      return {
        ...decidable,
        kind: 'permissions',
        reason,
        permissions: list(card.permissions).map((item) => {
          const permission = fields(item);
          return { kind: text(permission.kind), path: textOrNull(permission.path) };
        }),
      };
    case 'tool':
      return { ...decidable, kind: 'tool', name: text(card.name), detail: text(card.detail) };
    case 'delegation':
      return {
        ...decidable,
        kind: 'delegation',
        title: text(card.title),
        text: text(card.text),
        folder: text(card.folder),
        worktree: card.worktree === true,
        mode: text(card.mode),
      };
    case 'setup':
      return { ...decidable, kind: 'setup', command: text(card.command), folder: text(card.folder), repo: text(card.repo), env: list(card.env).map(text) };
    case 'plan':
      return { ...decidable, kind: 'plan', text: text(card.text) };
    case 'question':
      return {
        id,
        kind: 'question',
        questions: list(card.questions).map((item) => {
          const question = fields(item);
          return {
            header: text(question.header),
            question: text(question.question),
            options: list(question.options).map((option) => ({
              label: text(fields(option).label),
              description: text(fields(option).description),
            })),
            multi: question.multi === true,
            other: question.other === true,
          };
        }),
      };
    default:
      return { id, kind: 'computer', text: card.kind === 'computer' ? text(card.text) : '' };
  }
}

function decodeDecisions(value: unknown): Decision[] {
  return list(value).flatMap((item) => DECISIONS.filter((decision) => decision === item));
}

function decodeRemember(value: unknown): 'session' | 'always' | null {
  return value === 'session' || value === 'always' ? value : null;
}

function decodeError(value: unknown): RemoteError {
  const error = fields(value);
  return {
    code: oneOf(error.code, ERROR_CODES, 'failed'),
    min: numberOrNull(error.min),
    max: numberOrNull(error.max),
  };
}
