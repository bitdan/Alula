import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { pairWith } from '../src/connection/pair';
import { decodeHello } from '../src/protocol/decode';
import { parsePairingLink } from '../src/protocol/pairing';
import type { PreparedImage } from '../src/sync/images';
import { nextToSend, type OutgoingMessage } from '../src/sync/outbox';
import type { FakeComputer } from '../tools/fakeComputer/fakeComputer';
import { createApp, createFakeComputer, createStorage, FakeNetwork } from './support';

const ADDRESS = '192.168.1.5:27866';
const KEY = 'claude:1';
let network: FakeNetwork;
let fake: FakeComputer;

beforeEach(() => {
  vi.useFakeTimers({ now: 1_798_000_000_000 });
  network = new FakeNetwork();
  fake = createFakeComputer();
  network.hosts.set(ADDRESS, fake);
});
afterEach(() => vi.useRealTimers());

const pass = (ms = 100) => vi.advanceTimersByTimeAsync(ms);

/** `size` bytes that differ from place to place, so a chunk in the wrong place is noticed. */
function picture(size: number, seed = 1): PreparedImage {
  const data = Buffer.from(Uint8Array.from({ length: size }, (_, index) => (index * 31 + (index >> 8) * seed) % 256)).toString('base64');
  return { data, size, thumbnail: 'data:image/jpeg;base64,' };
}

async function connected() {
  const session = fake.addSession({ id: 's1', record: KEY });
  const storage = createStorage();
  const link = parsePairingLink(fake.pairingLink([ADDRESS]));
  if (typeof link === 'string') throw new Error(link);
  const pairing = pairWith(link, storage.device, { name: 'Phone', platform: 'android' }, network.tools);
  await pass();
  const paired = await pairing;
  if (!paired.ok) throw new Error(paired.reason);
  const app = createApp(network, fake, storage);
  app.computer.start(paired.channel);
  await pass();
  void app.computer.openSession(KEY);
  await pass();
  const { computer } = app;
  /** As the composer does it. */
  const send = async (text: string, ...pictures: PreparedImage[]) => {
    await computer.addImages(KEY, pictures);
    computer.sendMessage(KEY, text, 'queue', computer.getDraft(KEY).images);
    computer.setDraft(KEY, { text: '', images: [] });
  };
  const stored = () => [...storage.blobs.files.keys()].filter((name) => name.startsWith('image/'));
  return { ...app, session, send, stored, state: computer.getState };
}

const sends = () => fake.executed.filter((request) => request.op === 'message.send');

describe('images', () => {
  it('arrive whole and in order with their message, and leave no copy behind', async () => {
    const { session, send, stored, state } = await connected();
    // Around the size of a chunk, and with every kind of padding.
    const pictures = [picture(1), picture(30 * 1024), picture(30 * 1024 + 1), picture(300_000), picture(200_001)];
    await send('看图', ...pictures);
    expect(stored()).toHaveLength(5);
    await pass(500);
    expect(fake.received).toEqual([pictures.map(({ data }) => data)]);
    expect(session.entries.at(-1)?.text).toBe('看图\n\n↳ 5 张图片');
    expect(state()).toMatchObject({ outbox: [], upload: null });
    await pass();
    expect(stored()).toEqual([]);
  });

  it('go on where the connection broke, and the message is sent once', async () => {
    const { send, state } = await connected();
    const big = picture(600_000);
    let chunks = 0;
    fake.onChunk = () => {
      chunks += 1;
      if (chunks === 6 || chunks === 12) fake.cutConnections();
    };
    fake.loseAnswerTo.add('message.send');
    await send('断线', big);
    await pass(10_000);
    expect(state()).toMatchObject({ status: 'online', outbox: [] });
    expect(fake.received).toEqual([[big.data]]);
    expect(sends()).toHaveLength(1);
    // 20 are needed. Starting over each time would take many more.
    expect(chunks).toBeLessThan(32);
  });

  it('are kept while offline and after the app was closed, also in a draft', async () => {
    const { computer, storage, send, stored, state } = await connected();
    network.hosts.clear();
    fake.cutConnections();
    await pass();
    await send('离线', picture(50_000));
    await computer.addImages(KEY, [picture(40_000, 2)]);
    await pass();
    expect(state().outbox).toMatchObject([{ state: 'waiting' }]);
    for (const file of storage.blobs.files.values()) expect(Buffer.from(file).includes(picture(50_000).data.slice(0, 100))).toBe(false);
    computer.stop();

    network.hosts.set(ADDRESS, fake);
    const { computer: reopened } = createApp(network, fake, storage);
    await reopened.restore();
    expect(reopened.getState().imageLimits).toEqual({ count: 6, bytes: 2 * 1024 * 1024 });
    expect(reopened.getDraft(KEY).images).toMatchObject([{ size: 40_000 }]);
    reopened.start();
    await pass(1000);
    expect(fake.received).toEqual([[picture(50_000).data]]);
    expect(stored()).toHaveLength(1);
    reopened.setDraft(KEY, { images: [] });
    await pass();
    expect(stored()).toEqual([]);
  });

  it('are sent again when the computer no longer has them, with the same id', async () => {
    const { send, state } = await connected();
    const forget = () => fake.devices.forEach((device) => device.images.clear());
    let losses = 0;
    const put = fake.onChunk;
    fake.onChunk = () => {
      if (losses < 2) setTimeout(forget, 0);
      losses += 1;
    };
    await send('丢了', picture(10));
    await pass(1000);
    expect(fake.received).toHaveLength(1);
    expect(sends()).toHaveLength(1);
    // It ends when that never helps.
    fake.onChunk = () => void setTimeout(forget, 0);
    await send('一直丢', picture(10));
    await pass(5000);
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'image_missing' }]);
    fake.onChunk = put;
  });

  it('do not hold up other sessions, actions or a text without images', async () => {
    const { computer, session, send, state } = await connected();
    const other = fake.addSession({ id: 's2', record: 'claude:2' });
    await pass();
    let isHeld = true;
    fake.onChunk = () => {
      if (isHeld) network.isSilent = false;
    };
    await send('大图', picture(1_500_000));
    computer.sendMessage(KEY, '跟在图后面');
    computer.sendMessage('claude:2', '别的会话');
    await pass(6);
    isHeld = false;
    expect(state().upload?.progress).toBeLessThan(1);
    expect(other.entries.at(-1)?.text).toBe('别的会话');
    expect(session.entries).toEqual([]);
    await pass(2000);
    expect(session.entries.map(({ text }) => text)).toEqual(['大图\n\n↳ 1 张图片']);
    expect(session.queue.map(({ text }) => text)).toEqual(['跟在图后面']);
  });

  it('say what went wrong and can be tried again or thrown away', async () => {
    const { computer, send, stored, state } = await connected();
    fake.setAccess('read');
    await send('不让发', picture(100));
    await pass();
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'forbidden' }]);
    fake.setAccess('operate');
    computer.retryMessage(state().outbox[0]?.id ?? '');
    await pass(500);
    expect(fake.received).toHaveLength(1);

    fake.imageLimits = { count: 6, bytes: 10 };
    await send('太大', picture(100));
    await pass();
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'image_refused' }]);
    computer.discardMessage(state().outbox[0]?.id ?? '');
    await pass();
    expect(stored()).toEqual([]);
  });

  it('can be called off while they are on their way', async () => {
    const { computer, send, stored, state } = await connected();
    await send('不发了', picture(1_500_000));
    await pass(4);
    computer.discardMessage(state().outbox[0]?.id ?? '');
    await pass(1000);
    expect(sends()).toEqual([]);
    expect(stored()).toEqual([]);
    expect(state().upload).toBeNull();
    await send('这张要', picture(10));
    await pass(500);
    expect(sends()).toHaveLength(1);
  });

  it('are not offered to an older computer, and one that became older gets nothing', async () => {
    expect(decodeHello({}).images).toBeNull();
    const { computer, send, state } = await connected();
    network.hosts.clear();
    fake.cutConnections();
    await pass();
    await send('给旧版', picture(10));
    fake.imageLimits = null;
    fake.restart();
    network.hosts.set(ADDRESS, fake);
    await pass(10_000);
    expect(state().imageLimits).toBeNull();
    expect(state().outbox).toMatchObject([{ state: 'failed', failure: 'unknown_op' }]);
    expect(sends()).toEqual([]);
    computer.sendMessage(KEY, '文字照常');
    await pass(500);
    expect(sends()).toHaveLength(1);
  });

  it('stop at what one message may have', async () => {
    const { computer } = await connected();
    await computer.addImages(KEY, Array.from({ length: 8 }, () => picture(10)));
    expect(computer.getDraft(KEY).images).toHaveLength(6);
  });

  it('keep the order within a session', () => {
    const message = (id: string, sessionKey: string, withImage: boolean): OutgoingMessage => ({
      id, sessionKey, text: id, when: 'queue', createdAt: 0, state: 'waiting', epoch: null, failure: null,
      ...(withImage && { images: [{ id: 'i', size: 1, thumbnail: '' }] }),
    });
    const outbox = [message('1', 'a', true), message('2', 'a', false), message('3', 'b', true), message('4', 'c', false)];
    expect(nextToSend(outbox, null, 'e')?.id).toBe('1');
    expect(nextToSend(outbox, '1', 'e')?.id).toBe('4');
    expect(nextToSend(outbox.slice(0, 3), '1', 'e')).toBeUndefined();
  });
});
