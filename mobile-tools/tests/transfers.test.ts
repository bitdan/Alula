import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { concatBytes } from '../protocol/bytes';
import { FakeComputer } from '../fakeComputer/fakeComputer';
import { sumOf } from '../fakeComputer/transfers';
import { Phone, random } from './phone';

const examples = JSON.parse(readFileSync(new URL('../../crates/alula-remote/protocol/examples/transfer.json', import.meta.url), 'utf8')) as object;

function setUp() {
  const fake = new FakeComputer(random);
  const phone = new Phone(fake);
  const hello = phone.start();
  const [device = ''] = fake.devices.keys();
  return { fake, phone, hello, device };
}

const TO = { kind: 'computer' };

describe('transfers on the fake computer', () => {
  it('has the fields of the protocol', () => {
    const { phone, hello, device, fake } = setUp();
    const text = JSON.stringify(examples);
    expect(Object.keys(hello.data?.transfer ?? {}).sort()).toEqual(['bytes', 'text', 'window']);
    fake.transfers.sendFile(device, 'a.txt', random(3));
    for (const field of Object.keys(phone.events()[0])) expect(text).toContain(`"${field}"`);
  });

  it('takes and sends text, once', () => {
    const { fake, phone, device } = setUp();
    const args = { item: 'a', to: TO, text: '你好' };
    expect(phone.ask('transfer.text', args).data).toMatchObject({ item: { item: 'a', state: 'done', from: { kind: 'me' } } });
    phone.ask('transfer.text', args);
    expect(fake.transfers.of(device)).toHaveLength(1);
    expect(phone.ask('transfer.text', { ...args, text: 'x' }).error?.code).toBe('bad_request');
    expect(phone.ask('transfer.text', { item: 'b', to: { kind: 'device', device: 'x' }, text: 'x' }).error?.code).toBe('not_possible');

    const { id } = fake.transfers.sendText(device, '收到');
    expect(phone.events().at(-1)).toMatchObject({ item: id, state: 'waiting', text: '收到' });
    expect(phone.ask('transfer.finish', { item: id }).data).toMatchObject({ item: { state: 'done' } });
    expect(phone.ask('transfer.list').data).toMatchObject({ items: [{ item: id }, { item: 'a' }], more: false });
  });

  it('takes a file, and goes on after a break', () => {
    const { fake, phone, device } = setUp();
    const data = random(100_000);
    phone.ask('transfer.offer', { item: 'a', to: TO, name: 'a.bin', size: data.length, sha256: sumOf(data) });
    const first = new Phone(fake, phone.keys, true);
    expect(first.ask('transfer.put', { item: 'a' }).data).toEqual({ have: 0 });
    first.send(concatBytes(Uint8Array.of(2), data.subarray(0, 60_000)));
    first.close();
    const second = new Phone(fake, phone.keys, true);
    expect(second.ask('transfer.put', { item: 'a' }).data).toEqual({ have: 60_000 });
    second.send(concatBytes(Uint8Array.of(2), data.subarray(60_000)));
    expect(second.events().at(-1)).toMatchObject({ state: 'done' });
    expect(phone.events().at(-1)).toMatchObject({ item: 'a', state: 'done' });
    expect(fake.transfers.of(device)[0]?.data).toEqual(data);
    expect(second.ask('transfer.put', { item: 'a' }).error?.code).toBe('already_handled');
  });

  it('refuses a file, and one that arrived damaged', () => {
    const { fake, phone } = setUp();
    fake.transfers.failure = 'no_space';
    const offer = (item: string) => phone.ask('transfer.offer', { item, to: TO, name: 'a', size: 2, sha256: '0'.repeat(64) }).data;
    expect(offer('a')).toMatchObject({ item: { state: 'failed', why: 'no_space' } });
    expect(offer('b')).toMatchObject({ item: { state: 'waiting' } });
    const files = new Phone(fake, phone.keys, true);
    files.ask('transfer.put', { item: 'b' });
    files.send(Uint8Array.of(2, 1, 2));
    expect(files.events().at(-1)).toMatchObject({ state: 'failed', why: 'mismatch' });
  });

  it('sends a file no faster than it is confirmed', () => {
    const { fake, phone, device } = setUp();
    fake.transfers.limits = { bytes: 1e9, text: 10, window: 100_000 };
    const data = random(300_000);
    const { id } = fake.transfers.sendFile(device, 'a.bin', data);
    const files = new Phone(fake, phone.keys, true);
    expect(files.ask('transfer.get', { item: id, at: 10 }).data).toEqual({ have: 10 });
    const got = () => concatBytes(...files.segments.map(({ content }) => content));
    expect(got().length).toBeLessThan(200_000);
    while (got().length < data.length - 10) {
      const before = got().length;
      const have = new Uint8Array(9);
      have[0] = 3;
      new DataView(have.buffer).setBigUint64(1, BigInt(before + 10));
      files.send(have);
      expect(got().length).toBeGreaterThan(before);
    }
    expect(got()).toEqual(data.slice(10));
    phone.ask('transfer.cancel', { item: id });
    expect(phone.events().at(-1)).toMatchObject({ state: 'cancelled' });
  });

  it('keeps two connections for files, and none for strangers', () => {
    const { fake, phone, device } = setUp();
    const all = [0, 1, 2].map(() => {
      const files = new Phone(fake, phone.keys, true);
      files.ask('ping');
      return files;
    });
    expect(all.map((files) => files.isClosed)).toEqual([true, false, false]);
    expect(all[0]?.messages.at(-1)).toMatchObject({ event: 'bye', data: { reason: 'replaced' } });
    expect(fake.transfers.countOf(device)).toBe(2);
    const stranger = new Phone(fake, undefined, true);
    expect(stranger.ask('ping').error?.code).toBe('not_paired');
    expect(stranger.isClosed).toBe(true);
  });

  it('keeps sequence numbers across history reads', () => {
    const { fake, phone, device } = setUp();
    fake.transfers.sendText(device, 'first');
    fake.transfers.sendText(device, 'second');
    for (let i = 0; i < 2; i++) {
      expect(phone.ask('transfer.list').data?.items).toMatchObject([{ seq: 2 }, { seq: 1 }]);
    }
  });
});
