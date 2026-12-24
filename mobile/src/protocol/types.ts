export type Access = 'read' | 'operate' | 'full_auto';

export type SessionState = 'asking' | 'failed' | 'preparing' | 'running' | 'done' | 'idle';

export type PermissionMode = { id: string; name: string; fullAuto: boolean };

export type Effort = { id: string; name: string };

export type Model = { id: string; name: string; detail: string; efforts: readonly Effort[] };

/** No models at all means that the agent has not said yet. */
export type ModelOptions = { models: readonly Model[]; model: string | null; effort: string | null };

export type Project = { path: string; name: string };

/** Folders in a folder. The top, with the home folder and the drives, has no `path`. */
export type Folders = { path: string | null; parent: string | null; folders: readonly Project[]; more: boolean };

/** `help` says what to do on the computer when it is missing. Empty when the computer does not say. */
export type AgentOptions = ModelOptions & { id: string; isMissing: boolean; help: string; modes: readonly PermissionMode[]; mode: string };

export type StartOptions = { projects: readonly Project[]; agents: readonly AgentOptions[]; agent: string; canUseWorktree: boolean };

/** What is left out is as usual on the computer. */
export type NewChat = { project: string; agent: string; text: string; model?: string; effort?: string; mode?: string; worktree?: true };

export type QueuedMessage = { text: string; sent: string | null; cut: number | null };

export type Decision = 'allow' | 'allow_remember' | 'deny' | 'cancel';

export type FileChange = { path: string; change: 'add' | 'update' | 'delete'; diff: string; cut: number | null };

export type PermissionRequest = { kind: string; path: string | null };

export type Question = {
  header: string;
  question: string;
  options: readonly { label: string; description: string }[];
  multi: boolean;
  other: boolean;
};

type Decidable = { id: string; decisions: readonly Decision[]; remember: 'session' | 'always' | null };

export type Card =
  | (Decidable & { kind: 'command'; command: string; folder: string; reason: string })
  | (Decidable & { kind: 'files'; reason: string; files: readonly FileChange[] })
  | (Decidable & { kind: 'permissions'; reason: string; permissions: readonly PermissionRequest[] })
  | (Decidable & { kind: 'tool'; name: string; detail: string })
  /** The command that prepares a new worktree. `folder` is inside of that, `env` has items like `CI=1`. */
  | (Decidable & { kind: 'setup'; command: string; folder: string; repo: string; env: readonly string[] })
  | (Decidable & { kind: 'delegation'; title: string; text: string; folder: string; worktree: boolean; mode: string })
  | (Decidable & { kind: 'plan'; text: string })
  | { id: string; kind: 'question'; questions: readonly Question[] }
  /** Also stands for every kind this version does not know. Never gets buttons. */
  | { id: string; kind: 'computer'; text: string };

export type Session = {
  id: string;
  record: string | null;
  title: string;
  agent: string;
  folder: string;
  /** The repository or folder it belongs to. Null from a computer too old to say. */
  project: Project | null;
  branch: string | null;
  state: SessionState;
  since: number | null;
  touched: number;
  mode: string;
  fullAuto: boolean;
  modes: readonly PermissionMode[];
  /** Names to show, empty when not known yet. Null from a computer too old to change it from here. */
  model: string | null;
  effort: string;
  /** Agents that can take over with the history, as a new session. */
  carry: readonly string[];
  canSteer: boolean;
  queue: readonly QueuedMessage[];
  held: boolean;
  cards: readonly Card[];
  muted: boolean;
};

export type EntryKind = 'user' | 'agent' | 'plan' | 'note' | 'tool' | 'error';

export type ToolDetail = {
  title: string;
  result: string;
  state: 'running' | 'ok' | 'failed';
  detail: string;
  format: 'output' | 'diff' | 'thinking';
  cut: number | null;
};

export type Entry = {
  id: string;
  at: number;
  rev: number;
  kind: EntryKind;
  text: string;
  cut: number | null;
  sent: string | null;
  tool: ToolDetail | null;
  took: number | null;
  tokens: { input: number; output: number } | null;
};

export type EntryAppend = {
  id: string;
  base: number;
  rev: number;
  text: string;
  detail: string;
  cut: number | null;
  detailCut: number | null;
};

export type EntriesUpdate = {
  gen: string;
  rev: number;
  reset: boolean;
  more: boolean;
  entries: readonly Entry[];
  append: readonly EntryAppend[];
};

/** What the computer takes with one message. */
export type ImageLimits = { count: number; bytes: number };

export type Hello = {
  protocol: number;
  epoch: string;
  access: Access;
  computer: { name: string; version: string; platform: string };
  /** Someone is using Alula on the computer. */
  present: boolean;
  /** Null from a computer too old to take images. */
  images: ImageLimits | null;
  sessions: readonly Session[];
};

export type ErrorCode =
  | 'bad_request'
  | 'unknown_op'
  | 'unsupported_version'
  | 'not_paired'
  | 'pair_failed'
  | 'forbidden'
  | 'not_found'
  | 'already_handled'
  | 'image_missing'
  | 'not_possible'
  | 'needs_computer'
  | 'failed';

export type RemoteError = { code: ErrorCode; min: number | null; max: number | null };

export type ByeReason = 'quit' | 'disabled' | 'revoked' | 'replaced';

export type ComputerMessage =
  | { type: 'response'; id: string; ok: true; data: unknown }
  | { type: 'response'; id: string; ok: false; error: RemoteError }
  | { type: 'sessions'; changed: readonly Session[]; removed: readonly string[] }
  | { type: 'entries'; session: string; update: EntriesUpdate }
  | { type: 'access'; access: Access }
  | { type: 'present'; present: boolean }
  | { type: 'bye'; reason: ByeReason | null }
  | { type: 'unknown' };

export type CardAnswer =
  | { decision: Decision; feedback?: string }
  | { answers: readonly { options: readonly number[]; text: string }[] }
  | { skip: true };
