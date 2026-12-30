import { createHash, randomUUID } from 'node:crypto';

import { concatBytes } from '../protocol/bytes';
import { MAX_SEGMENT_CONTENT } from '../protocol/framing';
import { done, refuse, type Outcome } from './fakeComputer';

// Sending text and files between the app and the computer, section 12 of the protocol. Everything stays in memory.

export const CONTENT = 2;
export const HAVE = 3;
const TELL_EVERY = 256 * 1024;
const PAGE = 50;
const MAX_CONNECTIONS = 2;

export type FakeTransfer = {
  seq: number;
  id: string;
  /** From the app to the computer. */
  isIncoming: boolean;
  at: number;
  text?: string;
  name?: string;
  /** Also of one that was refused, which has no [data]. */
  size?: number;
  sha256?: string;
  /** What the receiver has of it is the first `have` bytes. */
  data: Uint8Array;
  have: number;
  state: 'waiting' | 'moving' | 'done' | 'cancelled' | 'expired' | 'failed';
  why?: string;
};

/** One connection for the content of files. */
export type FileConnection = {
  request: (op: string, args: Record<string, unknown>, reply: (outcome: Outcome) => void) => void;
  /** A segment that is not part of a message. */
  segment: (flag: number, content: Uint8Array) => void;
  close: () => void;
};

const isOver = (item: FakeTransfer) => item.state !== 'waiting' && item.state !== 'moving';
export const sumOf = (data: Uint8Array) => createHash('sha256').update(data).digest('hex');

function describe(item: FakeTransfer): object {
  const [from, to] = item.isIncoming ? ['me', 'computer'] : ['computer', 'me'];
  const content = item.text === undefined ? { name: item.name, size: item.size, sha256: item.sha256, have: item.have } : { text: item.text };
  return { item: item.id, seq: item.seq, from: { kind: from }, to: { kind: to }, at: item.at, ...content, state: item.state, ...(item.why && { why: item.why }) };
}

export class FakeTransfers {
  limits: { bytes: number; text: number; window: number } = { bytes: 256 * 1024 * 1024, text: 64 * 1024, window: 8 * 1024 * 1024 };
  /** Milliseconds before each piece that is sent, to have time to look at it. */
  delay = 0;
  /** Why the next file from the app is not taken. */
  failure: string | null = null;
  /** Runs once something from the app is here. */
  onReceived: (device: string, item: FakeTransfer) => void = () => undefined;
  private readonly lists = new Map<string, FakeTransfer[]>();
  /** How to replace each connection for files. */
  private readonly open = new Map<string, Map<FileConnection, () => void>>();

  /** [tell] reaches the app on the connection of its conversations, when there is one. */
  constructor(private readonly tell: (device: string, message: object) => void) {}

  /** The oldest first. */
  of(device: string): FakeTransfer[] {
    const list = this.lists.get(device) ?? [];
    this.lists.set(device, list);
    return list;
  }

  sendText(device: string, text: string): FakeTransfer {
    return this.add(device, { id: randomUUID(), isIncoming: false, at: Date.now(), text, data: new Uint8Array(), have: 0, state: 'waiting' });
  }

  sendFile(device: string, name: string, data: Uint8Array): FakeTransfer {
    return this.add(device, { id: randomUUID(), isIncoming: false, at: Date.now(), name, size: data.length, sha256: sumOf(data), data, have: 0, state: 'waiting' });
  }

  /** What the app hears after `hello`. */
  unfinished(device: string): object[] {
    return this.of(device).filter((item) => !isOver(item)).map(describe);
  }

  /** On the connection of the conversations. */
  answer(device: string, op: string, args: Record<string, unknown>): Outcome {
    const list = this.of(device);
    const known = list.find((item) => item.id === args.item);
    const { limits } = this;
    switch (op) {
      case 'transfer.list': {
        const end = args.before === undefined ? list.length : list.findIndex((item) => item.id === args.before);
        if (end < 0) return refuse('not_found');
        return done({ items: list.slice(Math.max(0, end - PAGE), end).reverse().map(describe), more: end > PAGE });
      }
      case 'transfer.text':
      case 'transfer.offer': {
        if ((args.to as { kind?: string } | undefined)?.kind !== 'computer') return refuse('not_possible');
        if (known) return known.text === args.text && known.sha256 === args.sha256 ? done({ item: describe(known) }) : refuse('bad_request');
        const head = { id: String(args.item), isIncoming: true, at: Date.now(), have: 0 };
        if (op === 'transfer.text') {
          const text = String(args.text);
          if (new TextEncoder().encode(text).length > limits.text) return refuse('bad_request');
          const item = this.add(device, { ...head, text, data: new Uint8Array(), state: 'done' });
          this.onReceived(device, item);
          return done({ item: describe(item) });
        }
        const size = Number(args.size);
        const why = this.failure ?? (size > limits.bytes ? 'too_large' : undefined);
        this.failure = null;
        const file = { ...head, name: String(args.name), size, sha256: String(args.sha256), data: new Uint8Array(why ? 0 : size) };
        return done({ item: describe(this.add(device, { ...file, state: why ? 'failed' : 'waiting', ...(why && { why }) })) });
      }
      case 'transfer.cancel':
      case 'transfer.finish': {
        if (!known) return refuse('not_found');
        if (isOver(known)) return done({ item: describe(known) });
        if (op === 'transfer.cancel') known.state = 'cancelled';
        else if (args.why === undefined) known.state = 'done';
        else Object.assign(known, { state: 'failed', why: String(args.why) });
        this.changed(device, known);
        return done({ item: describe(known) });
      }
      default:
        return refuse('bad_request');
    }
  }

  /** Ends it from this side. */
  end(device: string, item: FakeTransfer, state: 'cancelled' | 'expired'): void {
    item.state = state;
    this.changed(device, item);
  }

  private add(device: string, input: Omit<FakeTransfer, 'seq'>): FakeTransfer {
    const item = { ...input, seq: (this.of(device).at(-1)?.seq ?? 0) + 1 };
    this.of(device).push(item);
    this.changed(device, item);
    return item;
  }

  private event = (item: FakeTransfer) => ({ t: 'event', event: 'transfers', data: { items: [describe(item)] } });

  private changed(device: string, item: FakeTransfer): void {
    this.tell(device, this.event(item));
  }

  /** A new connection for files. The computer keeps two for each device. */
  connect(device: string, send: (message: object) => void, sendSegment: (segment: Uint8Array) => void, hangUp: () => void): FileConnection {
    let job: { item: FakeTransfer; isPut: boolean; at: number; told: number } | null = null;
    let timer: ReturnType<typeof setTimeout> | undefined;

    const land = (item: FakeTransfer) => {
      job = null;
      const isRight = sumOf(item.data) === item.sha256;
      Object.assign(item, isRight ? { state: 'done' } : { state: 'failed', why: 'mismatch' });
      send(this.event(item));
      this.changed(device, item);
      if (isRight) this.onReceived(device, item);
    };
    const give = () => {
      clearTimeout(timer);
      while (job && !job.isPut && job.at < job.item.data.length && job.at - job.told < this.limits.window) {
        const { item, at } = job;
        if (isOver(item)) return;
        const piece = item.data.subarray(at, at + MAX_SEGMENT_CONTENT);
        sendSegment(concatBytes(Uint8Array.of(CONTENT), piece));
        job.at += piece.length;
        if (this.delay > 0) {
          timer = setTimeout(give, this.delay);
          return;
        }
      }
    };
    const connection: FileConnection = {
      request: (op, args, reply) => {
        if (op === 'ping') return reply(done());
        if (op !== 'transfer.put' && op !== 'transfer.get') return reply(refuse('bad_request'));
        clearTimeout(timer);
        job = null;
        const isPut = op === 'transfer.put';
        const item = this.of(device).find((candidate) => candidate.id === args.item && candidate.isIncoming === isPut && candidate.text === undefined);
        if (!item) return reply(refuse('not_found'));
        if (isOver(item)) return reply(refuse('already_handled'));
        const at = isPut ? item.have : Number(args.at);
        if (!(at >= 0 && at <= item.data.length)) return reply(refuse('bad_request'));
        job = { item, isPut, at, told: at };
        reply(done({ have: at }));
        if (!isPut) give();
        else if (at === item.data.length) land(item);
      },
      segment: (flag, content) => {
        if (!job) return;
        const { item } = job;
        if (flag === HAVE && !job.isPut) {
          if (content.length !== 8) return hangUp();
          job.told = Number(new DataView(content.buffer, content.byteOffset, 8).getBigUint64(0));
          item.have = job.told;
          give();
        } else if (flag === CONTENT && job.isPut) {
          if (content.length === 0 || isOver(item)) return;
          if (item.have + content.length > item.data.length) return hangUp();
          item.data.set(content, item.have);
          item.have += content.length;
          if (item.have < item.data.length && item.have - job.told < TELL_EVERY) return;
          job.told = item.have;
          const segment = new Uint8Array(9);
          segment[0] = HAVE;
          new DataView(segment.buffer).setBigUint64(1, BigInt(item.have));
          sendSegment(segment);
          if (item.have === item.data.length) land(item);
        }
      },
      close: () => {
        job = null;
        clearTimeout(timer);
        this.open.get(device)?.delete(connection);
      },
    };
    const connections = this.open.get(device) ?? new Map<FileConnection, () => void>();
    this.open.set(device, connections);
    const [oldest] = connections.values();
    if (connections.size >= MAX_CONNECTIONS) oldest?.();
    connections.set(connection, () => {
      send({ t: 'event', event: 'bye', data: { reason: 'replaced' } });
      hangUp();
    });
    return connection;
  }

  /** How many connections for files there are now. */
  countOf(device: string): number {
    return this.open.get(device)?.size ?? 0;
  }
}
