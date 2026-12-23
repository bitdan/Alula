import { describe, expect, it, vi } from 'vitest';

import { makeItems, makeSessions } from '../src/data/fixtures';
import type { Session } from '../src/data/types';
import { ChatStore } from '../src/store/chatStore';

function setup() {
  const base = { repo: 'r', agent: 'Claude', status: 'idle', items: [], quotes: [], queue: [] } as const;
  const sessions: Session[] = [
    { ...base, id: 'a', title: 'A' },
    { ...base, id: 'b', title: 'B' },
  ];
  const store = new ChatStore(sessions, undefined, false);
  const finish = () => {
    for (let count = 0; store.getSession('a').status === 'running'; count += 1) {
      if (count > 20000) throw new Error('the reply never ended');
      store.tick();
    }
  };
  return { store, finish };
}

describe('fake data', () => {
  it('has a session of at least 1000 items with unique ids, the same on every run', () => {
    const long = makeSessions()[0];
    expect(long?.items.length).toBeGreaterThanOrEqual(1000);
    expect(new Set(long?.items.map((item) => item.id)).size).toBe(long?.items.length);
    expect(new Set(long?.items.map((item) => item.kind))).toEqual(new Set(['user', 'assistant', 'tool']));
    expect(makeItems('x', 50, 3)).toEqual(makeItems('x', 50, 3));
  });
});

describe('ChatStore', () => {
  it('streams text without touching the item list', () => {
    const { store } = setup();
    store.send('a', '你好');
    const items = store.getSession('a').items;
    const onSession = vi.fn();
    const onLive = vi.fn();
    store.subscribe(onSession);
    store.subscribeLive(onLive);
    store.tick();
    store.tick();
    store.tick();
    expect(store.getLiveText(items.at(-1)?.id ?? '')).not.toBe('');
    expect(onLive).toHaveBeenCalled();
    expect(onSession).not.toHaveBeenCalled();
    expect(store.getSession('a').items).toBe(items);
  });

  it('ends with finished items only', () => {
    const { store, finish } = setup();
    store.send('a', '你好');
    finish();
    const items = store.getSession('a').items;
    expect(items.map((item) => item.kind)).toEqual(['user', 'assistant', 'tool', 'assistant']);
    expect(items.every((item) => item.kind === 'user' || item.status === 'done' || item.status === 'ok')).toBe(true);
  });

  it('keeps what already arrived when stopped', () => {
    const { store } = setup();
    store.send('a', '你好');
    for (let count = 0; count < 3; count += 1) store.tick();
    const shown = store.getLiveText(store.getSession('a').items.at(-1)?.id ?? '');
    store.stop('a');
    expect(store.getSession('a').status).toBe('idle');
    expect(store.getSession('a').items.at(-1)).toMatchObject({ kind: 'assistant', status: 'stopped', text: shown });
  });

  it('delivers messages sent during a reply once each and in order', () => {
    const { store, finish } = setup();
    store.send('a', '一');
    store.send('a', '二');
    store.send('a', '三');
    expect(store.getSession('a').queue).toHaveLength(2);
    finish();
    const users = store.getSession('a').items.flatMap((item) => (item.kind === 'user' ? [item.text] : []));
    expect(users).toEqual(['一', '二', '三']);
  });

  it('sends quotes with the message and ignores empty sends', () => {
    const { store } = setup();
    expect(store.send('a', '  \n')).toBe(false);
    store.addQuote('a', ' 第一句 ');
    store.addQuote('a', '第二句');
    store.removeQuote('a', 0);
    store.setDraft('a', '看这里');
    expect(store.send('a', '看这里')).toBe(true);
    expect(store.getSession('a').items[0]).toMatchObject({ text: '看这里', quotes: ['第二句'] });
    expect(store.getSession('a').quotes).toEqual([]);
    expect(store.getDraft('a')).toBe('');
  });

  it('keeps drafts, positions and replies apart per session', () => {
    const { store } = setup();
    store.setDraft('a', '草稿');
    store.setAnchor('a', { key: 'k', offset: 12 });
    store.send('b', '你好');
    expect(store.getDraft('a')).toBe('草稿');
    expect(store.getDraft('b')).toBe('');
    expect(store.getAnchor('a')).toEqual({ key: 'k', offset: 12 });
    expect(store.getAnchor('b')).toBeNull();
    expect(store.getSession('a').items).toEqual([]);
  });
});
