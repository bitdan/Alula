import { describe, expect, it } from 'vitest';

import { decodeEntry, decodeMessage } from '../src/protocol/decode';
import type { LocalSession } from '../src/sync/computer';
import { buildRows, composeMessage, folderName, groupSessions, isAnswered, matches, nameOfMode, splitIntoChunks, timeAgo, toggleOption, writeAnswer } from '../src/ui/model';

function session(fields: object): LocalSession {
  const decoded = decodeMessage({ t: 'event', event: 'sessions', data: { changed: [fields] } });
  const first = decoded.type === 'sessions' ? decoded.changed[0] : undefined;
  if (!first) throw new Error('No session');
  return { ...first, key: first.id };
}

describe('lists', () => {
  it('puts what waits for the user first', () => {
    const sessions = [
      session({ id: 'old', touched: 1, state: 'idle' }),
      session({ id: 'new', touched: 9, state: 'failed' }),
      session({ id: 'runs', touched: 5, state: 'running' }),
      session({ id: 'asks', touched: 0, state: 'asking' }),
    ];
    const { waiting, projects } = groupSessions(sessions);
    expect(waiting.map(({ id }) => id)).toEqual(['asks']);
    expect(projects.map(({ sessions: found }) => found.map(({ id }) => id))).toEqual([['new', 'runs', 'old']]);
  });

  it('lists the sessions of each project together', () => {
    const project = { path: 'F:\\Winc', name: 'Winc' };
    const { projects } = groupSessions([
      session({ id: 'root', touched: 1, folder: 'Winc', project }),
      session({ id: 'other', touched: 5, folder: 'Winc', project: { path: 'D:\\Winc', name: 'Winc' } }),
      session({ id: 'inside', touched: 9, folder: 'crates', project }),
      session({ id: 'older', touched: 0, folder: 'site' }),
    ]);
    expect(projects.map(({ name, project: at, sessions }) => [name, at?.path, sessions.map(({ id }) => id)])).toEqual([
      ['Winc', 'F:\\Winc', ['inside', 'root']],
      ['Winc', 'D:\\Winc', ['other']],
      ['site', undefined, ['older']],
    ]);
  });

  it('names a folder by the end of its path', () => {
    expect(['F:\\project\\Winc', 'F:\\', '/home/me/site', '/'].map(folderName)).toEqual(['Winc', 'F:', 'site', '/']);
  });

  it('finds every word, in any place', () => {
    expect(matches('', 'x')).toBe(true);
    expect(matches(' winc  FIX ', 'Fix login', 'Winc')).toBe(true);
    expect(matches('fix other', 'Fix login', 'Winc')).toBe(false);
  });

  it('says how long ago something happened', () => {
    const strings = { now: 'now', minutes: (count: number) => `${count}m`, hours: (count: number) => `${count}h`, days: (count: number) => `${count}d` };
    const now = new Date(2026, 11, 23, 12).getTime();
    const ago = (minutes: number) => timeAgo(now - minutes * 60_000, now, strings);
    expect([-5, 0.5, 59, 60, 1439, 1440, 10079].map(ago)).toEqual(['now', 'now', '59m', '1h', '23h', '1d', '6d']);
    expect(ago(10080)).toBe('2026-12-16');
    expect(timeAgo(0, now, strings)).toBe('');
  });

  it('streams only the last answer of a working session, and ends with the cards', () => {
    const entries = [decodeEntry({ id: 'a', at: 0, kind: 'agent' }), decodeEntry({ id: 'b', at: 1, kind: 'agent' })];
    const rows = buildRows(entries, [], session({ id: 's', state: 'running', cards: [{ id: 'c', kind: 'new' }] }));
    expect(rows.map((row) => row.type === 'entry' && row.isLive)).toEqual([false, true, false]);
    expect(rows.at(-1)).toMatchObject({ type: 'card', card: { kind: 'computer' } });
    const working = buildRows(entries, [], session({ id: 's', state: 'running', since: 5 }));
    expect(working.at(-1)).toEqual({ type: 'working', id: 'working', since: 5 });
    expect(buildRows([], [], session({ id: 's', state: 'preparing' }))).toEqual([{ type: 'preparing', id: 'preparing' }]);
    expect(buildRows(entries, [], session({ id: 's', state: 'done' })).some((row) => row.type === 'entry' && row.isLive)).toBe(false);
  });
});

describe('what the computer leaves open', () => {
  const modes = [
    { id: 'default', name: '默认', full_auto: false },
    { id: 'bypass', name: '绕过', full_auto: true },
  ];

  it('names a mode only when it is known and agrees with full_auto', () => {
    expect(nameOfMode(session({ id: 's', mode: 'default', modes }))).toBe('默认');
    expect(nameOfMode(session({ id: 's', mode: 'bypass', modes, full_auto: true }))).toBe('绕过');
    expect(nameOfMode(session({ id: 's', mode: 'default', modes, full_auto: true }))).toBeNull();
    for (const mode of ['', 'new']) expect(nameOfMode(session({ id: 's', mode, modes }))).toBeNull();
    expect(nameOfMode(session({ id: 's' }))).toBeNull();
  });

  it('hides empty notes unless they say what the turn took', () => {
    const entries = [
      decodeEntry({ id: 'a', at: 0, kind: 'note', text: '' }),
      decodeEntry({ id: 'b', at: 1, kind: 'note', text: '已停止' }),
      decodeEntry({ id: 'c', at: 2, kind: 'note', text: '', took: 3000 }),
      decodeEntry({ id: 'd', at: 3, kind: 'user', text: '' }),
    ];
    expect(buildRows(entries, [], undefined).map(({ id }) => id)).toEqual(['b', 'c', 'd']);
  });
});

describe('writing', () => {
  it('turns quotes into Markdown', () => {
    expect(composeMessage(['一\n二'], ' 为什么 ')).toBe('> 一\n> 二\n\n为什么');
    expect(composeMessage([], '  ')).toBe('');
  });

  it('keeps answers valid for the protocol', () => {
    const none = { options: [], text: '' };
    expect(isAnswered(none)).toBe(false);
    expect(toggleOption(toggleOption(none, 2, true), 0, true).options).toEqual([0, 2]);
    expect(toggleOption(toggleOption(none, 2, false), 0, false).options).toEqual([0]);
    expect(toggleOption({ options: [], text: '别的' }, 1, false)).toEqual({ options: [1], text: '' });
    expect(writeAnswer({ options: [1], text: '' }, '别的', false)).toEqual({ options: [], text: '别的' });
    expect(writeAnswer({ options: [1], text: '' }, '还有', true)).toEqual({ options: [1], text: '还有' });
  });

  it('splits long text at line ends without losing any', () => {
    const text = Array.from({ length: 500 }, (_, index) => `line ${index}`).join('\n');
    expect(splitIntoChunks(text, 100).join('\n')).toBe(text);
    expect(splitIntoChunks('x'.repeat(1000), 100).join('')).toBe('x'.repeat(1000));
  });
});
