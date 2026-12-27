import { crc32, deflateSync } from 'node:zlib';

import { concatBytes } from '../protocol/bytes';
import { MAX_SEGMENT_CONTENT } from '../protocol/framing';
import { done, refuse, type FakeSession, type Outcome } from './fakeComputer';
import { CONTENT, HAVE, sumOf, type FileConnection } from './transfers';

// The pictures of questions, section 14 of the protocol. Everything stays in memory.

/** As an entry lists it. */
export type FakeImage = { image?: string; width?: number; height?: number; bytes?: number; why?: string };

const WINDOW = 8 * 1024 * 1024;
const MAX_CONNECTIONS = 2;
const MAX_WAITING = 64;
const THUMB_EDGE = 480;

function chunk(type: string, content: Uint8Array): Uint8Array {
  const named = concatBytes(new TextEncoder().encode(type), content);
  const ends = new Uint8Array(8);
  new DataView(ends.buffer).setUint32(0, content.length);
  new DataView(ends.buffer).setUint32(4, crc32(named));
  return concatBytes(ends.subarray(0, 4), named, ends.subarray(4));
}

/** Something like a screenshot: a title bar, and lines of text on a colored ground. */
export function drawPicture(width: number, height: number, hue: number): Uint8Array {
  const rows = new Uint8Array(height * (1 + width * 3));
  const line = Math.max(1, Math.round(Math.max(width, height) / 40));
  for (let y = 0; y < height; y += 1) {
    for (let x = 0; x < width; x += 1) {
      const row = Math.floor(y / line);
      const isBar = row < 2;
      const isText = !isBar && row % 2 === 1 && x > line && x < width * (0.35 + 0.55 * (((row * 37 + hue) % 100) / 100));
      const shade = isBar ? 90 : isText ? 235 : 150 + Math.round((60 * x) / width) - Math.round((40 * y) / height);
      const at = y * (1 + width * 3) + 1 + x * 3;
      rows[at] = Math.min(255, shade * (0.6 + 0.4 * Math.cos((hue * Math.PI) / 180)) + 20);
      rows[at + 1] = Math.min(255, shade * (0.6 + 0.4 * Math.cos(((hue - 120) * Math.PI) / 180)) + 20);
      rows[at + 2] = Math.min(255, shade * (0.6 + 0.4 * Math.cos(((hue - 240) * Math.PI) / 180)) + 20);
    }
  }
  const head = new Uint8Array(13);
  const view = new DataView(head.buffer);
  view.setUint32(0, width);
  view.setUint32(4, height);
  head.set([8, 2], 8);
  const signature = Uint8Array.of(0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a);
  return concatBytes(signature, chunk('IHDR', head), chunk('IDAT', deflateSync(rows)), chunk('IEND', new Uint8Array()));
}

/** What the frame of a JPEG says. The app sends no other kind. */
function sizeOfJpeg(data: Uint8Array): { width: number; height: number } {
  const view = new DataView(data.buffer, data.byteOffset, data.length);
  for (let at = 2; at + 9 < data.length && data[at] === 0xff; at += 2 + view.getUint16(at + 2)) {
    const marker = data[at + 1] ?? 0;
    if (marker >= 0xc0 && marker <= 0xc2) return { height: view.getUint16(at + 5), width: view.getUint16(at + 7) };
  }
  return { width: 1, height: 1 };
}

export class FakePictures {
  /** Milliseconds before each picture, to have time to look at it. */
  delay = 0;
  /** Why no picture can be had any more. */
  lost: string | null = null;
  /** Every one that was asked for. */
  readonly asked: { image: string; size: string }[] = [];
  private readonly kept = new Map<string, { data: Uint8Array; thumb: Uint8Array }>();
  private readonly open = new Map<string, Map<FileConnection, () => void>>();

  /** [thumb] is a small one of the same picture. Without it the whole one is sent instead. */
  private keep(data: Uint8Array, thumb: Uint8Array, size: { width: number; height: number }): FakeImage {
    const image = sumOf(data);
    this.kept.set(image, { data, thumb });
    return { image, ...size, bytes: data.length };
  }

  draw(width: number, height: number, hue: number): FakeImage {
    const scale = Math.min(1, THUMB_EDGE / Math.max(width, height));
    return this.keep(drawPicture(width, height, hue), drawPicture(Math.round(width * scale), Math.round(height * scale), hue), { width, height });
  }

  /** One that came with a message. */
  take(data: Uint8Array): FakeImage {
    return this.keep(data, data, sizeOfJpeg(data));
  }

  /** A new connection for pictures. The computer keeps two for each device. */
  connect(device: string, sessions: () => FakeSession[], send: (message: object) => void, sendSegment: (segment: Uint8Array) => void, hangUp: () => void): FileConnection {
    const waiting: { args: Record<string, unknown>; reply: (outcome: Outcome) => void }[] = [];
    let current: { data: Uint8Array; at: number } | null = null;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let isWaiting = false;
    /** Of all pictures of this connection together. */
    let given = 0;
    let told = 0;

    const answer = ({ args, reply }: (typeof waiting)[number]) => {
      const session = sessions().find((candidate) => candidate.id === args.session && candidate.gen === args.gen);
      const entry = session?.entries.find((candidate) => candidate.id === args.entry);
      const id = String(args.image);
      if (!entry?.images?.some(({ image }) => image === id)) return reply(refuse('not_found'));
      this.asked.push({ image: id, size: String(args.size) });
      const picture = this.kept.get(id);
      if (this.lost !== null || !picture) return reply(done({ why: this.lost ?? 'gone' }));
      const data = args.size === 'thumb' ? picture.thumb : picture.data;
      reply(done({ bytes: data.length, type: data[0] === 0xff ? 'image/jpeg' : 'image/png' }));
      current = { data, at: 0 };
    };
    const go = () => {
      while (!isWaiting) {
        if (current) {
          if (given - told >= WINDOW) return;
          const piece = current.data.subarray(current.at, current.at + MAX_SEGMENT_CONTENT);
          sendSegment(concatBytes(Uint8Array.of(CONTENT), piece));
          given += piece.length;
          current.at += piece.length;
          if (current.at === current.data.length) current = null;
          continue;
        }
        const next = waiting.shift();
        if (!next) return;
        if (this.delay === 0) {
          answer(next);
          continue;
        }
        isWaiting = true;
        timer = setTimeout(() => {
          isWaiting = false;
          answer(next);
          go();
        }, this.delay);
      }
    };
    const connection: FileConnection = {
      request: (op, args, reply) => {
        if (op === 'ping') return reply(done());
        if (op !== 'media.get' || !['thumb', 'full'].includes(String(args.size)) || waiting.length >= MAX_WAITING) return reply(refuse('bad_request'));
        waiting.push({ args, reply });
        go();
      },
      segment: (flag, content) => {
        if (flag !== HAVE || content.length !== 8) return hangUp();
        const have = Number(new DataView(content.buffer, content.byteOffset, 8).getBigUint64(0));
        if (have < told || have > given) return hangUp();
        told = have;
        go();
      },
      close: () => {
        clearTimeout(timer);
        isWaiting = true;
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

  /** How many connections for pictures there are now. */
  countOf(device: string): number {
    return this.open.get(device)?.size ?? 0;
  }
}

/** A conversation with pictures of every kind. */
export function addPictures(fake: { pictures: FakePictures; addSession: (session: Partial<FakeSession> & { id: string }) => FakeSession; addEntry: (session: FakeSession, entry: { kind: string; text?: string; images?: FakeImage[] }) => object }): void {
  const { pictures } = fake;
  const session = fake.addSession({ id: 'pictures', record: 'claude:pictures', title: '对话里的图片：一张、几张、很长的和取不到的', touched: Date.now() - 10_000 });
  const ask = (text: string, images: FakeImage[], answer: string) => {
    fake.addEntry(session, { kind: 'user', text, images });
    fake.addEntry(session, { kind: 'agent', text: answer });
  };
  ask('按这张图改', [pictures.draw(1600, 1000, 210)], '一张图。点开看大图，左右滑看整段对话里的每一张。');
  ask('两张对比一下，看看哪里不一样', [pictures.draw(900, 1600, 20), pictures.draw(1600, 900, 120)], '两张，一竖一横。');
  ask('', [pictures.draw(1200, 1200, 280), pictures.draw(800, 600, 330), pictures.draw(300, 200, 60)], '只有图片，没有文字。');
  ask('这张截图很长', [pictures.draw(1080, 6000, 180)], '一张长截图，放大了上下看。');
  ask('以前发的', [{ why: 'gone' }, { why: 'broken' }, { width: 1080, height: 2400 }, {}], '清理了的、打不开的，和两张一直没准备好的。');
}
