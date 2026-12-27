import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { concatBytes } from '../protocol/bytes';
import { MessageJoiner, splitMessage } from '../protocol/framing';
import { initiate, keyPairFrom, type Transport } from '../protocol/noise';
import { FakeComputer } from '../fakeComputer/fakeComputer';
import { sumOf } from '../fakeComputer/transfers';

const random = (length: number) => Uint8Array.from(randomBytes(length));
const LIMIT = 4 * 1024 * 1024;
const examples = JSON.parse(readFileSync(new URL('../../crates/alula-remote/protocol/examples/transfer.json', import.meta.url), 'utf8')) as object;

type Message = { t: string; id?: string; event?: string; ok?: boolean; data?: Record<string, any>; error?: { code: string } };

/** The app's side of one connection. */
class Phone {
  readonly messages: Message[] = [];
  readonly segments: { flag: number; content: Uint8Array }[] = [];
  isClosed = false;
  private transport: Transport | null = null;
  private readonly joiner = new MessageJoiner(LIMIT);
  private readonly connection;
  private count = 0;

  constructor(fake: FakeComputer, readonly keys = keyPairFrom(random(32)), isForFiles = false) {
    const link = new URL(fake.pairingLink(['x']).replace('alula:', 'http:'));
    const computer = Uint8Array.from(Buffer.from(link.searchParams.get('k') ?? '', 'base64url'));
    const handshake = initiate(keys, keyPairFrom(random(32)), computer);
    this.connection = fake.accept((data) => {
      if (!this.transport) {
        this.transport = handshake.finish(data);
        return;
      }
      const segment = this.transport.receiving.decrypt(data);
      if ((segment[0] ?? 0) > 1) return void this.segments.push({ flag: segment[0] ?? 0, content: segment.slice(1) });
      const joined = this.joiner.add(segment);
      if (joined) this.messages.push(joined.message as Message);
    }, () => (this.isClosed = true), isForFiles);
    this.connection.data(handshake.message);
    this.secret = link.searchParams.get('s') ?? '';
  }

  private readonly secret: string;

  ask(op: string, args: object = {}): Message {
    const id = `r${(this.count += 1)}`;
    for (const segment of splitMessage({ t: 'req', id, op, args }, LIMIT)) this.send(segment);
    const answer = this.messages.find((message) => message.id === id);
    if (!answer) throw new Error(`No answer to ${op}`);
    return answer;
  }

  send(segment: Uint8Array): void {
    if (this.transport) this.connection.data(this.transport.sending.encrypt(segment));
  }

  start(): Message {
    this.ask('pair', { secret: this.secret });
    return this.ask('hello', { protocol: 1, transfer: true });
  }

  close(): void {
    this.connection.closed();
  }

  events(): any[] {
    return this.messages.filter((message) => message.event === 'transfers').flatMap((message) => message.data?.items ?? []);
  }
}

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

  it('can be too old', () => {
    const fake = new FakeComputer(random);
    fake.transfers.limits = null;
    const phone = new Phone(fake);
    expect(phone.start().data).not.toHaveProperty('transfer');
    expect(phone.ask('transfer.list').error?.code).toBe('unknown_op');
  });
});
