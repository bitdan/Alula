import type { Card, Entry, Project } from '../protocol/types';
import type { LocalSession } from '../sync/computer';
import type { OutgoingMessage } from '../sync/outbox';

export type Row =
  | { type: 'entry'; id: string; entry: Entry; isLive: boolean }
  | { type: 'outgoing'; id: string; message: OutgoingMessage }
  | { type: 'card'; id: string; card: Card }
  | { type: 'working'; id: string; since: number | null }
  /** The computer still makes the worktree; the agent starts after that. */
  | { type: 'preparing'; id: string };

/** The conversation, then what this device is still sending, then what waits for the user. */
export function buildRows(
  entries: readonly Entry[],
  outgoing: readonly OutgoingMessage[],
  session: Pick<LocalSession, 'state' | 'cards' | 'since'> | undefined,
): Row[] {
  // An empty note only separates. It may still carry what the turn took.
  const isShown = (entry: Entry) => entry.kind !== 'note' || entry.text !== '' || entry.took !== null || entry.tokens !== null;
  const isWorking = session?.state === 'running' || session?.state === 'asking';
  const last = entries.at(-1);
  const isLive = (entry: Entry) => isWorking && entry === last && entry.kind === 'agent' && entry.took === null;
  return [
    ...entries.filter(isShown).map((entry): Row => ({ type: 'entry', id: entry.id, entry, isLive: isLive(entry) })),
    ...outgoing.map((message): Row => ({ type: 'outgoing', id: `outgoing/${message.id}`, message })),
    ...(session?.cards ?? []).map((card): Row => ({ type: 'card', id: `card/${card.id}`, card })),
    ...(session?.state === 'running' && session.cards.length === 0 ? [{ type: 'working', id: 'working', since: session.since } satisfies Row] : []),
    ...(session?.state === 'preparing' ? [{ type: 'preparing', id: 'preparing' } satisfies Row] : []),
  ];
}

/** The agents Alula works with. */
export const AGENTS = ['claude', 'codex', 'antigravity'];

/** `project` is null when the computer is too old to say which folder it is. */
export type ProjectGroup = { key: string; name: string; project: Project | null; sessions: LocalSession[] };

/** What waits for the user is listed apart and only there. The projects used last come first, and so do the sessions in them. */
export function groupSessions(sessions: readonly LocalSession[]): { waiting: LocalSession[]; projects: ProjectGroup[] } {
  const waiting: LocalSession[] = [];
  const projects = new Map<string, ProjectGroup>();
  for (const session of [...sessions].sort((left, right) => right.touched - left.touched)) {
    if (session.state === 'asking' || session.cards.length > 0) {
      waiting.push(session);
      continue;
    }
    const { project, folder } = session;
    const key = project?.path ?? folder;
    const group = projects.get(key) ?? { key, name: project?.name ?? folder, project, sessions: [] };
    group.sessions.push(session);
    projects.set(key, group);
  }
  return { waiting, projects: [...projects.values()] };
}

/** Listed even when its project is folded: something happens in it, or the user has not seen what did. */
export function isActive(session: LocalSession): boolean {
  return session.state !== 'idle';
}

/** The last part of a path on any system; a drive is its own name. */
export function folderName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}

/** Every word has to be somewhere in the texts. */
export function matches(query: string, ...texts: readonly string[]): boolean {
  const all = texts.join('\n').toLowerCase();
  return query.toLowerCase().split(/\s+/).every((word) => all.includes(word));
}

export type TimeStrings = { now: string; minutes: (count: number) => string; hours: (count: number) => string; days: (count: number) => string };

/** Empty when nobody knows. */
export function timeAgo(time: number, now: number, strings: TimeStrings): string {
  if (time <= 0) return '';
  const minutes = Math.floor((now - time) / 60_000);
  if (minutes < 1) return strings.now;
  if (minutes < 60) return strings.minutes(minutes);
  if (minutes < 24 * 60) return strings.hours(Math.floor(minutes / 60));
  if (minutes < 7 * 24 * 60) return strings.days(Math.floor(minutes / (24 * 60)));
  const date = new Date(time);
  return `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
}

/**
 * Null when the computer does not say, or says something that contradicts `fullAuto`: it also
 * reports full auto when it is not sure, and that must not be hidden behind a harmless name.
 */
export function nameOfMode(session: Pick<LocalSession, 'mode' | 'modes' | 'fullAuto'>): string | null {
  const mode = session.modes.find((candidate) => candidate.id === session.mode);
  return mode && mode.fullAuto === session.fullAuto ? mode.name : null;
}

/** Quotes become Markdown quotes, the way they are typed on the computer. */
export function composeMessage(quotes: readonly string[], text: string): string {
  const quoted = quotes.map((quote) => quote.split('\n').map((line) => `> ${line}`).join('\n'));
  return [...quoted, text.trim()].filter((part) => part !== '').join('\n\n');
}

export function formatCount(count: number): string {
  if (count < 1000) return String(count);
  return count < 1_000_000 ? `${(count / 1000).toFixed(1)}k` : `${(count / 1_000_000).toFixed(1)}M`;
}

export type QuestionAnswer = { options: readonly number[]; text: string };

export function toggleOption(answer: QuestionAnswer, option: number, multi: boolean): QuestionAnswer {
  if (answer.options.includes(option)) return { ...answer, options: answer.options.filter((other) => other !== option) };
  // With one choice only, an own answer and an option exclude each other.
  return multi ? { ...answer, options: [...answer.options, option].sort((a, b) => a - b) } : { options: [option], text: '' };
}

export function writeAnswer(answer: QuestionAnswer, text: string, multi: boolean): QuestionAnswer {
  return { options: multi || text.trim() === '' ? answer.options : [], text };
}

export function isAnswered(answer: QuestionAnswer): boolean {
  return answer.options.length > 0 || answer.text.trim() !== '';
}

/** Lines in pieces a list can show one by one; one huge text would freeze the screen. */
export function splitIntoChunks(text: string, size = 3000): string[] {
  const chunks: string[] = [];
  let start = 0;
  while (start < text.length) {
    const newline = text.indexOf('\n', start + size);
    const end = newline === -1 || newline > start + 2 * size ? start + size : newline;
    chunks.push(text.slice(start, end));
    start = text[end] === '\n' ? end + 1 : end;
  }
  return chunks;
}
