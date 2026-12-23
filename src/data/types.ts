export type UserItem = { id: string; kind: 'user'; text: string; quotes: readonly string[] };

/** `text` is empty while streaming: the growing text lives in the store's live reply. */
export type AssistantItem = {
  id: string;
  kind: 'assistant';
  text: string;
  status: 'streaming' | 'done' | 'stopped';
};

export type ToolItem = {
  id: string;
  kind: 'tool';
  name: string;
  title: string;
  output: string;
  status: 'running' | 'ok' | 'error' | 'stopped';
};

export type ChatItem = UserItem | AssistantItem | ToolItem;

export type OutgoingMessage = { text: string; quotes: readonly string[] };

export type SessionStatus = 'idle' | 'running';

export type Session = {
  id: string;
  title: string;
  repo: string;
  agent: 'Claude' | 'Codex' | 'Antigravity';
  status: SessionStatus;
  items: readonly ChatItem[];
  quotes: readonly string[];
  /** Sent while a reply was running; delivered in order when it ends. */
  queue: readonly OutgoingMessage[];
};
