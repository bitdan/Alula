import { beforeEach, describe, expect, it } from 'vitest';

import { decodeHello } from '../src/protocol/decode';
import type { SessionState } from '../src/protocol/types';
import type { Strings } from '../src/i18n/strings';
import { textOf } from '../src/notify/text';
import { isBusy, Notifier, type Notice } from '../src/notify/notifier';
import type { LocalSession } from '../src/sync/computer';

const base = decodeHello({ sessions: [{ id: 's1', record: 'claude:1', title: '登录', agent: 'claude', state: 'idle' }] }).sessions[0];

function session(state: SessionState, card?: string, change: Partial<LocalSession> = {}): LocalSession {
  if (!base) throw new Error('No session');
  const cards = card ? [{ id: card, kind: 'computer' as const, text: '' }] : [];
  return { ...base, key: 'claude:1', state, cards, ...change };
}

let shown: Map<string, Notice>;
let count: number;
let wantsDone: boolean;
let notifier: Notifier;

beforeEach(() => {
  shown = new Map();
  count = 0;
  wantsDone = true;
  notifier = new Notifier(
    {
      show: (notice) => {
        count += 1;
        shown.set(notice.tag, notice);
      },
      cancel: (tag) => void shown.delete(tag),
    },
    () => wantsDone,
  );
});

const see = (sessions: LocalSession[], { isPresent = false, isOnline = true, id = 'pc' } = {}) =>
  notifier.update({ id, sessions, isPresent, isOnline });
const kinds = () => [...shown.values()].map(({ kind }) => kind);

describe('notifications', () => {
  it('tells once what changed in the background and takes it back when it is over', () => {
    notifier.setForeground(false);
    see([session('running')]);
    see([session('asking', 'c1')]);
    see([session('asking', 'c1')]);
    expect(kinds()).toEqual(['asking']);
    expect(count).toBe(1);
    see([session('asking', 'c2')]);
    expect(count).toBe(2);
    see([session('running')]);
    expect(kinds()).toEqual([]);
    see([session('failed')]);
    expect(kinds()).toEqual(['failed']);
    see([]);
    expect(kinds()).toEqual([]);
  });

  it('says nothing in the foreground, nor later about what was on the screen', () => {
    see([session('asking', 'c1')]);
    notifier.setForeground(false);
    see([session('asking', 'c1')]);
    expect(count).toBe(0);
    see([session('done')]);
    expect(kinds()).toEqual(['done']);
    notifier.setForeground(true);
    expect(kinds()).toEqual([]);
  });

  it('waits while someone is at the computer, and then tells only what still needs them', () => {
    notifier.setForeground(false);
    const other = session('done', undefined, { key: 'claude:2' });
    see([session('asking', 'c1'), other], { isPresent: true });
    expect(count).toBe(0);
    see([session('asking', 'c1'), other]);
    expect(kinds()).toEqual(['asking']);
  });

  it('respects muted sessions and the choice about finished ones', () => {
    wantsDone = false;
    notifier.setForeground(false);
    see([session('done'), session('asking', 'c1', { key: 'claude:2', muted: true })]);
    expect(count).toBe(0);
  });

  it('keeps what it told while the connection is down, and forgets a removed computer', () => {
    notifier.setForeground(false);
    see([session('asking', 'c1')]);
    see([], { isOnline: false });
    expect(kinds()).toEqual(['asking']);
    see([session('asking', 'c1')], { id: 'other' });
    notifier.forget('pc');
    expect([...shown.keys()]).toEqual(['other/claude:1']);
  });

  it('stays awake only while an agent works', () => {
    expect(isBusy([session('running')])).toBe(true);
    expect(isBusy([session('asking', 'c1'), session('done')])).toBe(false);
  });
});

describe('the words of a notification', () => {
  it('names the setup command without showing it', () => {
    const strings = { agents: { claude: 'Claude' }, cards: { setup: 'Run setup?' }, notices: { asking: (agent: string) => `${agent} is waiting` } } as unknown as Strings;
    const card = { id: 'c1', kind: 'setup', command: 'deploy --token abc', folder: '.', repo: 'F:/secret', env: ['KEY=abc'], decisions: [], remember: null } as const;
    const notice: Notice = { tag: 'pc/a', computerId: 'pc', sessionKey: 'a', kind: 'asking', agent: 'claude', title: '登录', card };
    expect(textOf(notice, strings)).toEqual({ title: '登录', body: 'Run setup?', summary: 'Claude is waiting' });
  });
});
