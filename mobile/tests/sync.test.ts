import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { pairWith } from '../src/connection/pair';
import { parsePairingLink } from '../src/protocol/pairing';
import type { EntriesUpdate, Entry } from '../src/protocol/types';
import { applyOlder, applyUpdate, type Conversation } from '../src/sync/conversation';
import type { FakeComputer } from '../tools/fakeComputer/fakeComputer';
import { createApp, createFakeComputer, createStorage, FakeNetwork } from './support';

const ADDRESS = '192.168.1.5:27866';
let network: FakeNetwork;
let fake: FakeComputer;

beforeEach(() => {
  vi.useFakeTimers({ now: 1_798_000_000_000 });
  network = new FakeNetwork();
  fake = createFakeComputer();
  network.hosts.set(ADDRESS, fake);
});
afterEach(() => vi.useRealTimers());

const pass = (ms = 50) => vi.advanceTimersByTimeAsync(ms);

async function pair(storage: ReturnType<typeof createStorage>) {
  const link = parsePairingLink(fake.pairingLink([...network.hosts.keys()]));
  if (typeof link === 'string') throw new Error(link);
  const result = pairWith(link, storage.device, { name: 'Tablet', platform: 'android' }, network.tools);
  await pass();
  return result;
}

/** Paired, online, with session `a` open and one entry in it. */
async function connected() {
  const session = fake.addSession({ id: 's1', record: 'claude:1' });
  fake.addEntry(session, { kind: 'user', text: '问题' });
  const storage = createStorage();
  const paired = await pair(storage);
  if (!paired.ok) throw new Error(paired.reason);
  const app = createApp(network, fake, storage);
  app.computer.start(paired.channel);
  await pass();
  void app.computer.openSession('claude:1');
  await pass();
  const view = () => app.computer.getState().conversations.get('claude:1');
  const texts = () => view()?.conversation?.entries.map((entry) => entry.text);
  return { ...app, session, view, texts, state: app.computer.getState, KEY: 'claude:1' };
}

describe('pairing', () => {
  it('pairs, goes online on the same connection and accepts the code once', async () => {
    const { state } = await connected();
    expect(state()).toMatchObject({ status: 'online', access: 'operate', name: 'FAKE-PC' });
    expect(network.opened).toHaveLength(1);
    expect(await pair(createStorage())).toEqual({ ok: false, reason: 'pair_failed' });
  });

  it('asks again when the answer got lost', async () => {
    fake.loseAnswerTo.add('pair');
    expect(await pair(createStorage())).toMatchObject({ ok: true, access: 'operate' });
    expect(fake.devices.size).toBe(1);
  });

  it('takes the address that proves itself and drops the rest', async () => {
    network.hosts.clear();
    network.hosts.set('10.0.0.1:1', createFakeComputer());
    network.hosts.set('10.0.0.2:1', fake);
    const storage = createStorage();
    expect(await pair(storage)).toMatchObject({ ok: true });
    expect(network.hosts.get('10.0.0.1:1')?.connections.size).toBe(0);
    expect(fake.connections.size).toBe(1);
  });

  it('gives up when nothing answers', async () => {
    network.isSilent = true;
    const result = pair(createStorage());
    await pass(9000);
    expect(await result).toEqual({ ok: false, reason: 'unreachable' });
  });
});

describe('staying connected', () => {
  it('catches up after the connection broke', async () => {
    const { session, texts, state } = await connected();
    fake.cutConnections();
    fake.addEntry(session, { kind: 'agent', text: '断线时的回答' });
    await pass(20);
    expect(state().status).not.toBe('online');
    await pass(1000);
    expect(state().status).toBe('online');
    expect(texts()).toEqual(['问题', '断线时的回答']);
  });

  it('notices a silent computer within 20 seconds and does not call it closed', async () => {
    const { state } = await connected();
    network.isSilent = true;
    await pass(20100);
    expect(state().status).toBe('reconnecting');
    await pass(60000);
    expect(state().status).toBe('unreachable');
    network.isSilent = false;
    await pass(17000);
    expect(state().status).toBe('online');
  });

  it('checks at once when it returns to the foreground', async () => {
    const { computer, state } = await connected();
    computer.setForeground(false);
    network.isSilent = true;
    await pass(60000);
    expect(state().status).toBe('online');
    computer.setForeground(true);
    await pass(5000);
    expect(state().status).toBe('reconnecting');
    network.isSilent = false;
    computer.setForeground(false);
    computer.setForeground(true);
    await pass();
    expect(state().status).toBe('online');
  });

  it('tells apart no network, closed and switched off', async () => {
    const { computer, state } = await connected();
    network.hosts.clear();
    fake.goodbye('quit');
    await pass(30000);
    expect(state().status).toBe('quit');
    network.hosts.set(ADDRESS, fake);
    await pass(17000);
    expect(state().status).toBe('online');
    fake.goodbye('disabled');
    await pass(100);
    expect(state().status).toBe('disabled');
    await pass(3000);
    computer.setNetwork(false);
    network.hosts.clear();
    fake.cutConnections();
    await pass(100);
    expect(state().status).toBe('no_network');
  });

  it('says which side needs an update', async () => {
    const { state } = await connected();
    fake.minProtocol = 2;
    fake.cutConnections();
    await pass(2000);
    expect(state().status).toBe('update_app');
  });

  it('stops when another connection of this device took over', async () => {
    const { state, storage } = await connected();
    const second = createApp(network, fake, storage);
    second.computer.start();
    await pass(30000);
    expect(state().status).toBe('replaced');
    expect(second.computer.getState().status).toBe('online');
  });
});

describe('conversation', () => {
  it('streams, pages back and follows a rewind', async () => {
    const { session, texts, view, KEY } = await connected();
    const reply = fake.addEntry(session, { kind: 'agent', text: '找到' });
    await pass();
    fake.changeEntry(session, reply, { text: '找到原因' });
    fake.changeEntry(session, reply, { text: '找到原因了' });
    await pass();
    expect(texts()).toEqual(['问题', '找到原因了']);

    for (let index = 0; index < 120; index += 1) fake.addEntry(session, { kind: 'note', text: `${index}` });
    const fresh = createApp(network, fake, createStorage());
    fake.isSecretUsed = false;
    const paired = await pair(fresh.storage);
    if (!paired.ok) throw new Error(paired.reason);
    fresh.computer.start(paired.channel);
    await pass();
    void fresh.computer.openSession(KEY);
    await pass();
    const loaded = () => fresh.computer.getState().conversations.get(KEY)?.conversation;
    expect(loaded()).toMatchObject({ more: true, entries: { length: 50 } });
    for (let page = 0; page < 3; page += 1) {
      void fresh.computer.loadOlder(KEY);
      await pass();
    }
    expect(loaded()?.more).toBe(false);
    expect(loaded()?.entries.map((entry) => entry.at)).toEqual(session.entries.map((entry) => entry.at));

    fake.rewind(session, 1);
    await pass();
    expect(texts()).toEqual(['问题']);
    expect(view()?.conversation?.gen).toBe(session.gen);
  });

  it('fetches a cut output without touching the entry', async () => {
    const { computer, session, view, KEY } = await connected();
    const tool = { title: '$ cargo build', result: '', state: 'failed', detail: 'err', format: 'output', cut: 9000 };
    const entry = fake.addEntry(session, { kind: 'tool', tool });
    session.full.set(entry.id, 'error, all of it');
    await pass();
    const full = computer.fetchEntry(KEY, entry.id);
    await pass();
    expect((await full)?.tool?.detail).toBe('error, all of it');
    expect(view()?.conversation?.entries.at(-1)?.tool?.detail).toBe('err');
  });

  it('shows the cached copy offline after the app was closed', async () => {
    const { computer, session, storage, KEY } = await connected();
    fake.addEntry(session, { kind: 'agent', text: '机密内容' });
    computer.setDraft(KEY, { text: '写到一半' });
    await pass(2000);
    computer.stop();
    await pass();
    for (const file of storage.blobs.files.values()) expect(Buffer.from(file).includes('机密内容')).toBe(false);
    network.hosts.clear();
    const { computer: reopened } = createApp(network, fake, storage);
    await reopened.restore();
    reopened.start();
    await reopened.openSession(KEY);
    expect(reopened.getState().sessions[0]).toMatchObject({ key: KEY, title: 's1' });
    expect(reopened.getState().conversations.get(KEY)?.conversation?.entries.map((entry) => entry.text)).toEqual(['问题', '机密内容']);
    expect(reopened.getDraft(KEY).text).toBe('写到一半');
  });

  const entry = (id: number, rev: number, text = ''): Entry => ({
    id: `e${id}`, at: id, rev, kind: 'agent', text, cut: null, sent: null, tool: null, took: null, tokens: null,
  });
  const update = (change: Partial<EntriesUpdate>): EntriesUpdate => ({ gen: 'g', rev: 20, reset: false, more: false, entries: [], append: [], ...change });
  const base: Conversation = { gen: 'g', rev: 10, more: true, entries: [entry(5, 8, '五'), entry(6, 10, '六')] };

  it('merges by the rules of the protocol', () => {
    const append = { id: 'e6', base: 10, rev: 20, text: '!', detail: '', cut: null, detailCut: null };
    expect(applyUpdate(base, update({ append: [append] }))?.entries.at(-1)).toMatchObject({ text: '六!', rev: 20 });
    expect(applyUpdate(base, update({ append: [{ ...append, base: 9 }] }))).toBeNull();
    expect(applyUpdate(base, update({ append: [{ ...append, id: 'e1' }] }))?.entries).toHaveLength(2);
    expect(applyUpdate(base, update({ gen: 'other' }))).toBeNull();
    expect(applyUpdate(base, update({ entries: [entry(6, 9, '旧')] }))?.entries.at(-1)?.text).toBe('六');
    expect(applyUpdate(base, update({ entries: [entry(3, 11), entry(8, 12), entry(7, 13)] }))?.entries.map(({ at }) => at)).toEqual([5, 6, 7, 8]);
    expect(applyUpdate(base, update({ gen: 'n', reset: true, entries: [entry(0, 1)] }))).toMatchObject({ gen: 'n', entries: [{ at: 0 }] });
    expect(applyOlder(base, 'g', { entries: [entry(4, 1), entry(5, 1)], more: false }).entries.map(({ rev }) => rev)).toEqual([1, 8, 10]);
    expect(applyOlder(base, 'old', { entries: [entry(4, 1)], more: false })).toBe(base);
  });
});

describe('messages', () => {
  it('shows a sent message once, whatever arrives first', async () => {
    const { computer, state, texts, KEY } = await connected();
    computer.sendMessage(KEY, '你好');
    expect(state().outbox).toMatchObject([{ state: 'sent', text: '你好' }]);
    await pass();
    expect(texts()).toEqual(['问题', '你好']);
    expect(state().outbox).toEqual([]);
    computer.sendMessage(KEY, '排队的');
    await pass();
    expect(state().sessions[0]?.queue).toMatchObject([{ text: '排队的' }]);
    expect(state().outbox).toEqual([]);
  });

  it('resends with the same id when the answer got lost, and it takes effect once', async () => {
    const { computer, state, texts, KEY } = await connected();
    fake.loseAnswerTo.add('message.send');
    computer.sendMessage(KEY, '只要一次');
    await pass(3000);
    expect(state().status).toBe('online');
    expect(texts()).toEqual(['问题', '只要一次']);
    expect(fake.executed.filter((request) => request.op === 'message.send')).toHaveLength(1);
    expect(state().outbox).toEqual([]);
  });

  it('keeps messages written offline, also when the app is closed, and sends them later', async () => {
    const { computer, state, storage, session, KEY } = await connected();
    network.hosts.clear();
    fake.cutConnections();
    await pass(100);
    computer.sendMessage(KEY, '离线写的');
    await pass(100);
    expect(state().outbox).toMatchObject([{ state: 'waiting' }]);
    computer.stop();
    network.hosts.set(ADDRESS, fake);
    const { computer: reopened } = createApp(network, fake, storage);
    await reopened.restore();
    reopened.start();
    await pass(1000);
    expect(session.entries.at(-1)?.text).toBe('离线写的');
  });

  it('does not guess after a restart of the computer', async () => {
    const { computer, state, KEY } = await connected();
    // Not open, so no event can tell that it arrived.
    computer.closeSession(KEY);
    fake.loseAnswerTo.add('message.send');
    computer.sendMessage(KEY, '到了吗');
    await pass(2);
    await pass(2);
    fake.restart();
    await pass(3000);
    expect(state().status).toBe('online');
    expect(state().outbox).toMatchObject([{ state: 'unsure', text: '到了吗' }]);
    const sent = () => fake.executed.filter((request) => request.op === 'message.send').length;
    const before = sent();
    await pass(30000);
    expect(sent()).toBe(before);
    const [message] = state().outbox;
    computer.retryMessage(message?.id ?? '');
    await pass();
    expect(sent()).toBe(before + 1);
    expect(state().outbox).toEqual([]);
  });

  it('says why a message was refused and tries again with a new id', async () => {
    const { computer, state, session, KEY } = await connected();
    fake.setAccess('read');
    computer.sendMessage(KEY, '不让发');
    await pass();
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'forbidden' }]);
    fake.setAccess('operate');
    const oldId = state().outbox[0]?.id;
    computer.retryMessage(oldId ?? '');
    await pass();
    expect(session.entries.at(-1)?.text).toBe('不让发');
    expect(session.entries.at(-1)?.sent).not.toBe(oldId);
    computer.sendMessage(KEY, 'x'.repeat(2_000_000));
    await pass();
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'too_long' }]);
    expect(state().status).toBe('online');
  });
});

describe('sessions and actions', () => {
  const command = { id: 'c1', kind: 'command', command: 'ls', folder: '', reason: '', decisions: ['allow', 'deny'] };

  it('counts only one answer when both sides answer a card', async () => {
    const { computer, state, session, KEY } = await connected();
    fake.setSession(session, { cards: [command], state: 'asking' });
    await pass();
    expect(state().sessions[0]?.cards).toHaveLength(1);
    session.cards = [];
    const result = computer.answerCard(KEY, 'c1', { decision: 'allow' });
    await pass();
    expect(await result).toBe('ok');
    expect(fake.executed.some((request) => request.op === 'card.answer')).toBe(false);
    expect(state().answeredCards.has('c1')).toBe(true);
    fake.setSession(session, {});
    await pass();
    expect(state().sessions[0]?.cards).toEqual([]);
    expect(state().answeredCards.size).toBe(0);
  });

  it('answers a card once even if the answer to it got lost', async () => {
    const { computer, session, KEY } = await connected();
    fake.setSession(session, { cards: [command], state: 'asking' });
    await pass();
    fake.loseAnswerTo.add('card.answer');
    const result = computer.answerCard(KEY, 'c1', { decision: 'allow' });
    await pass(2000);
    expect(await result).toBe('ok');
    expect(fake.executed.filter((request) => request.op === 'card.answer')).toHaveLength(1);
  });

  const plan = { id: 'p1', kind: 'plan', text: '计划', decisions: ['allow', 'allow_remember', 'deny'], remember: 'session' };

  it('keeps a plan answerable that stays open after a refusal without a comment', async () => {
    const { computer, state, session, KEY } = await connected();
    fake.setSession(session, { agent: 'codex', cards: [plan], state: 'asking' });
    await pass();
    const refused = computer.answerCard(KEY, 'p1', { decision: 'deny' });
    await pass();
    expect(await refused).toBe('ok');
    expect(state().sessions[0]).toMatchObject({ mode: 'plan', cards: [{ id: 'p1' }] });
    expect(state().answeredCards.has('p1')).toBe(false);
    const commented = computer.answerCard(KEY, 'p1', { decision: 'deny', feedback: '先写测试' });
    await pass();
    expect(await commented).toBe('ok');
    expect(state().sessions[0]?.cards).toEqual([]);
  });

  it('keeps the mode the computer reports when switching to full auto fails', async () => {
    const { computer, state, KEY } = await connected();
    fake.setAccess('full_auto');
    fake.failsFullAuto = true;
    await pass();
    const result = computer.setMode(KEY, 'bypassPermissions');
    await pass();
    expect(await result).toBe('failed');
    expect(state().sessions[0]).toMatchObject({ mode: 'default', fullAuto: false });
  });

  it('goes on showing full auto after the access was lowered', async () => {
    const { computer, state, KEY } = await connected();
    fake.setAccess('full_auto');
    await pass();
    void computer.setMode(KEY, 'bypassPermissions');
    await pass();
    fake.setAccess('operate');
    await pass();
    expect(state()).toMatchObject({ access: 'operate', sessions: [{ fullAuto: true }] });
  });

  it('pauses the queue after a stop and releases one message at a time', async () => {
    const { computer, state, session, KEY } = await connected();
    for (const text of ['一', '二', '三']) computer.sendMessage(KEY, text);
    await pass();
    void computer.stopTurn(KEY);
    await pass();
    expect(state().sessions[0]).toMatchObject({ held: true, queue: [{ text: '二' }, { text: '三' }] });
    void computer.sendNextQueued(KEY);
    await pass();
    expect(state().sessions[0]).toMatchObject({ state: 'running', held: true, queue: [{ text: '三' }] });
    expect(session.entries.at(-1)?.text).toBe('二');
  });

  it('does not keep actions for later', async () => {
    const { computer, KEY } = await connected();
    network.hosts.clear();
    fake.cutConnections();
    await pass();
    expect(await computer.stopTurn(KEY)).toBe('offline');
    network.hosts.set(ADDRESS, fake);
    await pass(10000);
    expect(fake.executed.some((request) => request.op === 'turn.stop')).toBe(false);
  });

  it('needs the right access for full auto', async () => {
    const { computer, state, KEY } = await connected();
    const refused = computer.setMode(KEY, 'bypassPermissions');
    await pass();
    expect(await refused).toBe('forbidden');
    fake.setAccess('full_auto');
    await pass();
    const accepted = computer.setMode(KEY, 'bypassPermissions');
    await pass();
    expect(await accepted).toBe('ok');
    expect(state().sessions[0]).toMatchObject({ fullAuto: true, mode: 'bypassPermissions' });
  });

  it('recognises sessions after the computer restarted and forgets the rest', async () => {
    const { computer, state, session, texts, storage, KEY } = await connected();
    fake.addSession({ id: 's2', record: 'claude:2' });
    fake.addSession({ id: 's3' });
    await pass();
    void computer.openSession('claude:2');
    await pass(2000);
    computer.closeSession('claude:2');
    expect(storage.blobs.files.has('conversation/claude:2')).toBe(true);
    fake.sessions = fake.sessions.filter((candidate) => candidate.id !== 's2');
    fake.restart();
    await pass(3000);
    expect(session.id).toBe('s1');
    expect(state().sessions.map(({ key, id }) => [key, id === 's1' || id === 's3'])).toEqual([[KEY, false], [expect.any(String), false]]);
    expect(texts()).toEqual(['问题']);
    expect(storage.blobs.files.has('conversation/claude:2')).toBe(false);
    fake.addEntry(fake.sessions[0] ?? session, { kind: 'agent', text: '重启后' });
    await pass();
    expect(texts()).toEqual(['问题', '重启后']);
  });

  it('keeps a session whose id changes because it was opened on the computer', async () => {
    const { computer, state, session, texts, KEY } = await connected();
    computer.setDraft(KEY, { text: '写到一半' });
    fake.renumberSession(session, 's9');
    fake.addEntry(session, { kind: 'agent', text: '续上以后' });
    await pass();
    expect(state().sessions.map(({ key, id }) => [key, id])).toEqual([[KEY, 's9']]);
    expect(computer.getDraft(KEY).text).toBe('写到一半');
    expect(texts()).toEqual(['问题', '续上以后']);
    computer.sendMessage(KEY, '接着问');
    await pass();
    expect(session.entries.at(-1)?.text).toBe('接着问');
  });

  it('keeps a session that left the computer while something in it is unsent', async () => {
    const { computer, state, storage, session, KEY } = await connected();
    computer.setDraft(KEY, { text: '还没发' });
    fake.sessions = [];
    fake.restart();
    await pass(3000);
    expect(state().sessions).toMatchObject([{ key: KEY, isGone: true }]);
    expect(computer.getDraft(KEY).text).toBe('还没发');
    computer.sendMessage(KEY, '发不出去');
    await pass(2000);
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'session_gone' }]);
    computer.closeSession(KEY);
    computer.stop();

    const { computer: reopened } = createApp(network, fake, storage);
    await reopened.restore();
    reopened.start();
    await pass(1000);
    expect(reopened.getState().sessions).toMatchObject([{ key: KEY, isGone: true }]);
    // Back in the list, for example taken out of the archive.
    fake.addSession({ ...session, id: 's7' });
    await pass();
    expect(reopened.getState().sessions).toHaveLength(1);
    expect(reopened.getState().sessions[0]).toMatchObject({ key: KEY, id: 's7' });
    expect(reopened.getState().sessions[0]?.isGone).toBeUndefined();
  });

  it('drops a session that left the computer once nothing in it is unsent', async () => {
    const { computer, state, storage, KEY } = await connected();
    computer.setDraft(KEY, { text: '不要了' });
    await pass(2000);
    fake.removeSession('s1');
    await pass();
    expect(state().sessions).toMatchObject([{ isGone: true }]);
    computer.setDraft(KEY, { text: '' });
    computer.closeSession(KEY);
    await pass(2000);
    expect(state().sessions).toEqual([]);
    expect(storage.blobs.files.has(`conversation/${KEY}`)).toBe(false);
  });

  it.each([true, false])('deletes everything when revoked (goodbye said: %s)', async (sayGoodbye) => {
    const { computer, state, storage, revokedTimes, KEY } = await connected();
    computer.setDraft(KEY, { text: '草稿' });
    await pass(2000);
    expect(storage.blobs.files.size).toBeGreaterThan(0);
    fake.revoke({ sayGoodbye });
    await pass(3000);
    expect(revokedTimes()).toBe(1);
    expect(state()).toMatchObject({ status: 'revoked', sessions: [], outbox: [] });
    expect(state().conversations.size).toBe(0);
    computer.setDraft(KEY, { text: '不该留下' });
    await pass(3000);
    expect(storage.blobs.files.size).toBe(0);
  });
});

describe('in the background', () => {
  it('tells the computer and checks the connection rarely', async () => {
    const { computer } = await connected();
    computer.setForeground(false, true);
    await pass();
    expect(fake.pings.at(-1)).toEqual({ background: true });
    const before = fake.pings.length;
    await pass(290_000);
    expect(fake.pings.length).toBe(before);
    await pass(20_000);
    expect(fake.pings.length).toBe(before + 1);
    computer.setForeground(true);
    await pass();
    expect(fake.pings.at(-1)).toEqual({});
  });

  it('comes back after a break, says so again and hears who is at the computer', async () => {
    const { computer, state } = await connected();
    computer.setForeground(false, true);
    await pass(10_000);
    fake.cutConnections();
    await pass(3000);
    expect(state().status).toBe('online');
    expect(fake.pings.at(-1)).toEqual({ background: true });
    fake.setPresent(true);
    await pass();
    expect(state().isPresent).toBe(true);
  });

  it('tries less and less often while the computer is away', async () => {
    const { computer } = await connected();
    computer.setForeground(false, true);
    network.hosts.clear();
    fake.cutConnections();
    await pass(600_000);
    const tried = network.opened.length;
    await pass(600_000);
    expect(network.opened.length - tried).toBeLessThanOrEqual(2);
  });

  it.each([['not allowed to go on', false], ['swiped away', true]])('does not try at all when %s, until it is opened again', async (_, wasKeptAlive) => {
    const { computer, state } = await connected();
    network.hosts.clear();
    if (wasKeptAlive) computer.setForeground(false, true);
    fake.cutConnections();
    await pass(20_000);
    computer.setForeground(false, false);
    const tried = network.opened.length;
    computer.setNetwork(false);
    computer.setNetwork(true);
    await pass(3_600_000);
    expect(network.opened.length).toBe(tried);
    network.hosts.set(ADDRESS, fake);
    computer.setForeground(true);
    await pass();
    expect(state().status).toBe('online');
  });

  it('does not reconnect when the connection breaks while it is asleep', async () => {
    const { computer, state } = await connected();
    computer.setForeground(false, false);
    const tried = network.opened.length;
    fake.cutConnections();
    await pass(600_000);
    expect(network.opened.length).toBe(tried);
    computer.setForeground(false, true);
    await pass();
    expect(state().status).toBe('online');
  });
});

describe('starting and changing sessions', () => {
  it('starts one session even when the answer got lost, and can open it', async () => {
    const { computer, state } = await connected();
    const options = await settled(computer.getStartOptions());
    expect(options).toMatchObject({ agent: 'claude', projects: [{ name: 'Winc' }, { name: 'alula-mobile' }] });
    expect(options?.agents.map(({ id, isMissing }) => [id, isMissing])).toEqual([['claude', false], ['codex', false], ['antigravity', true]]);
    fake.loseAnswerTo.add('session.start');
    const project = options?.projects[1]?.path ?? '';
    const started = await settled(computer.startSession({ project, agent: 'codex', text: '新的问题', model: 'Haiku' }), 2000);
    if (started?.result !== 'ok') throw new Error(started?.result);
    expect(fake.sessions).toHaveLength(2);
    const session = state().sessions.find(({ key }) => key === started.key);
    expect(session).toMatchObject({ agent: 'codex', folder: 'alula-mobile', model: 'Haiku', effort: '' });
    void computer.openSession(started.key);
    await pass();
    expect(state().conversations.get(started.key)?.conversation?.entries[0]?.text).toBe('新的问题');
  });

  it('goes through the folders and starts in one that was never used', async () => {
    const { computer, state } = await connected();
    const open = async (path: string | null) => {
      const answer = await settled(computer.getFolders(path));
      if (!answer || typeof answer === 'string') throw new Error(answer);
      return answer;
    };
    const top = await open(null);
    expect(top).toMatchObject({ path: null, parent: null, folders: [{ name: 'me' }, { name: 'F:' }] });
    const drive = await open(top.folders[1]?.path ?? '');
    const inside = await open(drive.folders[0]?.path ?? '');
    expect(inside.parent).toBe(drive.path);
    const unused = inside.folders.find(({ name }) => name === 'unused');
    const started = await settled(computer.startSession({ project: unused?.path ?? '', agent: 'claude', text: 'x' }), 2000);
    if (started?.result !== 'ok') throw new Error(started?.result);
    expect(state().sessions.find(({ key }) => key === started.key)?.project).toEqual(unused);
    expect(await settled(computer.getFolders('Z:\\'))).toBe('not_found');
  });

  it('starts in a new worktree, and shows the message while that is made', async () => {
    const { computer, state } = await connected();
    expect((await settled(computer.getStartOptions()))?.canUseWorktree).toBe(true);
    const chat = { project: 'F:\\project\\Winc', agent: 'claude', text: '修登录超时', worktree: true as const };
    const started = await settled(computer.startSession(chat), 2000);
    if (started?.result !== 'ok') throw new Error(started?.result);
    const session = () => state().sessions.find(({ key }) => key === started.key);
    expect(session()).toMatchObject({ state: 'preparing', branch: 'agent/task', queue: [{ text: '修登录超时' }] });
    fake.finishWorktree();
    await pass();
    expect(session()).toMatchObject({ state: 'running', queue: [] });
    const outside = { ...chat, project: 'F:\\project\\unused' };
    expect(await settled(computer.startSession(outside))).toEqual({ result: 'not_possible' });
  });

  const setup = { command: 'npm ci', folder: '.', repo: 'F:/project/Winc', env: ['CI=1'] };

  /** A new session that asks whether to run the setup command, and is open. */
  async function askedForSetup() {
    const app = await connected();
    fake.setup = setup;
    const chat = { project: 'F:\\project\\Winc', agent: 'claude', text: '修登录超时', worktree: true as const };
    const start = async () => {
      const started = await settled(app.computer.startSession(chat), 2000);
      if (started?.result !== 'ok') throw new Error(started?.result);
      return started.key;
    };
    const key = await start();
    void app.computer.openSession(key);
    await pass();
    const session = () => app.state().sessions.find((candidate) => candidate.key === key);
    const card = () => session()?.cards[0];
    const answer = (decision: 'allow' | 'deny') => app.computer.answerCard(key, card()?.id ?? '', { decision });
    const expectGone = () => {
      expect(session()).toBeUndefined();
      expect(app.state().conversations.has(key)).toBe(false);
      app.computer.closeSession(key);
      expect(app.state().conversations.has(key)).toBe(false);
    };
    return { ...app, start, key, asking: session, card, answer, expectGone };
  }

  it('asks before the setup command runs, and only once for the same one', async () => {
    const { asking, card, answer, start, state } = await askedForSetup();
    expect(asking()).toMatchObject({ state: 'asking', record: null, queue: [{ text: '修登录超时' }] });
    expect(card()).toMatchObject({ kind: 'setup', ...setup, decisions: ['allow', 'deny'] });
    expect(await settled(answer('allow'))).toBe('ok');
    expect(asking()).toMatchObject({ state: 'preparing', cards: [] });
    fake.finishWorktree();
    await pass();
    expect(asking()).toMatchObject({ state: 'running', queue: [] });
    const next = await start();
    expect(state().sessions.find(({ key }) => key === next)).toMatchObject({ state: 'preparing', cards: [] });
  });

  it('forgets a session whose setup command was refused or stopped', async () => {
    const refused = await askedForSetup();
    expect(await settled(refused.answer('deny'))).toBe('ok');
    refused.expectGone();
  });

  it('forgets a session that was stopped instead of answered', async () => {
    const stopped = await askedForSetup();
    expect(await settled(stopped.computer.stopTurn(stopped.key))).toBe('ok');
    stopped.expectGone();
  });

  it('does not call it an error when the connection broke while refusing', async () => {
    const { answer, expectGone } = await askedForSetup();
    fake.loseAnswerTo.add('card.answer');
    expect(await settled(answer('deny'), 2000)).toBe('ok');
    expectGone();
  });

  it('asks again when the setup command changed meanwhile', async () => {
    const { answer, card, state, asking } = await askedForSetup();
    const old = card()?.id;
    fake.setup = { ...setup, env: ['CI=2'] };
    expect(await settled(answer('allow'))).toBe('ok');
    expect(card()).toMatchObject({ kind: 'setup', env: ['CI=2'] });
    expect(card()?.id).not.toBe(old);
    expect(state().answeredCards.size).toBe(0);
    expect(await settled(answer('allow'))).toBe('ok');
    expect(asking()?.state).toBe('preparing');
  });

  it('does not send again what waited for a session that is gone', async () => {
    const { computer, answer, key, state } = await askedForSetup();
    fake.cutConnections();
    computer.sendMessage(key, '还有');
    fake.removeSession(state().sessions.find((session) => session.key === key)?.id ?? '');
    await pass(2000);
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'session_gone' }]);
    fake.cutConnections();
    await pass(2000);
    expect(fake.executed.some(({ op }) => op === 'message.send')).toBe(false);
    expect(await settled(answer('allow'))).not.toBe('ok');
  });

  it('says why a session was not started', async () => {
    const { computer } = await connected();
    const chat = { project: 'F:\\project\\Winc', agent: 'claude', text: 'x' };
    expect(await settled(computer.startSession({ ...chat, project: 'C:\\' }))).toEqual({ result: 'not_found' });
    expect(await settled(computer.startSession({ ...chat, mode: 'bypassPermissions' }))).toEqual({ result: 'forbidden' });
    network.hosts.clear();
    fake.cutConnections();
    await pass();
    expect(await settled(computer.startSession(chat))).toEqual({ result: 'offline' });
    expect(fake.sessions).toHaveLength(1);
  });

  it('changes the model and goes on with another agent', async () => {
    const { computer, state, KEY } = await connected();
    expect(await settled(computer.getModelOptions(KEY))).toMatchObject({ model: 'Opus', effort: 'medium' });
    expect(await settled(computer.setModel(KEY, { effort: 'high' }))).toBe('ok');
    expect(state().sessions[0]).toMatchObject({ model: 'Opus', effort: '高' });
    expect(await settled(computer.setModel(KEY, { model: 'Haiku' }))).toBe('ok');
    expect(state().sessions[0]).toMatchObject({ model: 'Haiku', effort: '' });
    expect(await settled(computer.setModel(KEY, { effort: 'high' }))).toBe('bad_request');
    const carried = await settled(computer.carrySession(KEY, 'codex'));
    if (carried?.result !== 'ok') throw new Error(carried?.result);
    expect(state().sessions.find(({ key }) => key === carried.key)?.agent).toBe('codex');
    expect(state().sessions).toHaveLength(2);
  });

  it('knows an older computer, and sessions saved before there were models', async () => {
    const { computer, storage, session, state, KEY } = await connected();
    Object.assign(session, { model: undefined, effort: undefined, carry: undefined });
    fake.setSession(session, {});
    await pass(2000);
    expect(state().sessions[0]).toMatchObject({ model: null, carry: [] });
    computer.stop();
    const again = createApp(network, fake, storage);
    await again.computer.restore();
    expect(again.computer.getState().sessions[0]).toMatchObject({ key: KEY, model: null, effort: '', carry: [] });
  });
});

/** The result, once the fake network had time to deliver it. */
async function settled<T>(promise: Promise<T>, ms = 50): Promise<T | undefined> {
  let result: T | undefined;
  void promise.then((value) => (result = value));
  await pass(ms);
  return result;
}
