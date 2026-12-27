import type { FakeCard, FakeSession } from './fakeComputer';

// The line of progress in lists, and what is left of each account.

export type FakeQuota = { agent: string; windows: { name: string; left: number; resets?: number }[] };

/** At most this much is sent. */
const MOST = 200;

/** What a card asks about, as the computer would put it in one line. */
function asked(card: FakeCard): string {
  const questions = card.questions as { question: string }[] | undefined;
  const files = card.files as { path: string }[] | undefined;
  const text = questions?.[0]?.question ?? files?.map((file) => file.path).join('、') ?? card.command ?? card.title ?? card.name ?? card.reason ?? card.text;
  return typeof text === 'string' ? text : '';
}

function oneLine(text: string): string {
  const line = text.split('\n').map((part) => part.replace(/^[#>\-\s]+|[*`]/g, '').trim()).find((part) => part !== '') ?? '';
  return line.length > MOST ? `${line.slice(0, MOST)}…` : line;
}

export function describeBrief(session: FakeSession): object {
  const say = (text: string, more: object = {}) => (oneLine(text) ? { brief: { text: oneLine(text), ...more } } : {});
  if (session.state === 'asking') return session.cards[0] ? say(asked(session.cards[0])) : {};
  if (session.state === 'preparing') return {};
  if (session.state === 'running') {
    const plan = session.progress?.plan ?? [];
    const at = plan.findIndex((step) => step.state !== 'done');
    const step = plan[at];
    return step ? say(step.text, { step: at + 1, steps: plan.length }) : {};
  }
  const last = session.entries.findLast((entry) => entry.kind === 'user' || ((entry.kind === 'agent' || entry.kind === 'error') && entry.text !== ''));
  return last && last.kind !== 'user' ? say(last.text) : {};
}

export function demoQuotas(): FakeQuota[] {
  const inHours = (hours: number) => Date.now() + hours * 3_600_000;
  return [
    { agent: 'claude', windows: [{ name: '5 小时', left: 62, resets: inHours(2) }, { name: '每周', left: 84, resets: inHours(76) }] },
    { agent: 'codex', windows: [{ name: '每周', left: 9 }] },
  ];
}
