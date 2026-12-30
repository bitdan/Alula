import { randomBytes } from 'node:crypto';

import type { FakeComputer } from '../fakeComputer/fakeComputer';
import { MessageJoiner, splitMessage } from '../protocol/framing';
import { initiate, keyPairFrom, type Transport } from '../protocol/noise';

export const random = (length: number) => Uint8Array.from(randomBytes(length));
const LIMIT = 4 * 1024 * 1024;

type Message = { t: string; id?: string; event?: string; ok?: boolean; data?: Record<string, any>; error?: { code: string } };

/** The app's side of one connection. */
export class Phone {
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
    return this.ask('hello', { protocol: 3, transfer: true });
  }

  close(): void {
    this.connection.closed();
  }

  events(): any[] {
    return this.messages.filter((message) => message.event === 'transfers').flatMap((message) => message.data?.items ?? []);
  }
}
