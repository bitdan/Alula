import type { Card, Entry } from '../protocol/types';
import type { LocalSession } from '../sync/computer';
import type { OutgoingMessage } from '../sync/outbox';

export type Row =
  | { type: 'entry'; id: string; entry: Entry; isLive: boolean }
  | { type: 'outgoing'; id: string; message: OutgoingMessage }
  | { type: 'card'; id: string; card: Card };

/** The conversation, then what this device is still sending, then what waits for the user. */
export function buildRows(
  entries: readonly Entry[],
  outgoing: readonly OutgoingMessage[],
  session: Pick<LocalSession, 'state' | 'cards'> | undefined,
): Row[] {
  const isWorking = session?.state === 'running' || session?.state === 'asking';
  const last = entries.at(-1);
  const isLive = (entry: Entry) => isWorking && entry === last && entry.kind === 'agent' && entry.took === null;
  return [
    ...entries.map((entry): Row => ({ type: 'entry', id: entry.id, entry, isLive: isLive(entry) })),
    ...outgoing.map((message): Row => ({ type: 'outgoing', id: `outgoing/${message.id}`, message })),
    ...(session?.cards ?? []).map((card): Row => ({ type: 'card', id: `card/${card.id}`, card })),
  ];
}

/** Whatever waits for the user comes first; the rest by when something last happened. */
export function sortSessions(sessions: readonly LocalSession[]): LocalSession[] {
  const waits = (session: LocalSession) => (session.state === 'asking' || session.cards.length > 0 ? 1 : 0);
  return [...sessions].sort((left, right) => waits(right) - waits(left) || right.touched - left.touched);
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
