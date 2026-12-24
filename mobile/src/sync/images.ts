import type { Reply } from '../connection/link';
import type { ErrorCode } from '../protocol/types';
import type { Vault } from '../storage/vault';

/** A picture ready to be sent. What it holds is kept apart, encrypted, until the message has arrived. */
export type LocalImage = {
  /** Also names it to the computer. */
  id: string;
  /** Bytes of the JPEG. */
  size: number;
  /** A small copy as a data URI, to show without reading the picture back. */
  thumbnail: string;
};

/** A picture made small enough, before it is kept. `data` is the JPEG in base64. */
export type PreparedImage = Omit<LocalImage, 'id'> & { data: string };

const INDEX = 'images';
const nameOf = (id: string) => `image/${id}`;

/** The pictures of drafts and of messages still to be sent. */
export class ImageStore {
  private kept = new Set<string>();

  constructor(private readonly vault: Vault) {}

  async restore(): Promise<void> {
    const saved = await this.vault.get(INDEX);
    if (Array.isArray(saved)) this.kept = new Set(saved as string[]);
  }

  async add(id: string, data: string): Promise<void> {
    this.kept.add(id);
    // Listed first: if the app dies in between, the file can still be found and deleted.
    await this.vault.set(INDEX, [...this.kept]);
    await this.vault.set(nameOf(id), data);
  }

  /** Null when it is gone or cannot be read. */
  async read(id: string): Promise<string | null> {
    const data = await this.vault.get(nameOf(id));
    return typeof data === 'string' ? data : null;
  }

  /** Deletes all but these. */
  keepOnly(used: ReadonlySet<string>): void {
    const unused = [...this.kept].filter((id) => !used.has(id));
    if (unused.length === 0) return;
    for (const id of unused) {
      this.kept.delete(id);
      void this.vault.remove(nameOf(id)).catch(() => undefined);
    }
    void this.vault.set(INDEX, [...this.kept]).catch(() => undefined);
  }
}

/** Small enough to fit one encrypted segment, and a multiple of 3, so base64 can be cut without decoding it. */
const CHUNK_BYTES = 30 * 1024;
/** Chunks on their way at once. More would be faster over a slow relay, but a "stop" has to wait behind them. */
const CHUNKS_IN_FLIGHT = 4;
/** How often the computer may ask to go back before something must be wrong. */
const MAX_REWINDS = 5;

export type UploadResult = 'ok' | 'cancelled' | ErrorCode;

type UploadOptions = {
  put: (args: object) => Promise<Reply>;
  /** From 0 to 1. */
  onProgress: (progress: number) => void;
  isCancelled: () => boolean;
};

/**
 * Sends a picture in chunks and goes on from what the computer already has. Rejects when the
 * connection is lost; calling it again on the next connection continues.
 */
export async function uploadImage(image: LocalImage, data: string, { put, onProgress, isCancelled }: UploadOptions): Promise<UploadResult> {
  const send = (at: number) => {
    const end = Math.min(at + CHUNK_BYTES, image.size);
    const reply = put({ image: image.id, size: image.size, at, data: data.slice((at / 3) * 4, Math.ceil(end / 3) * 4) });
    // Waited for later, in order. Until then a lost connection must not count as unhandled.
    reply.catch(() => undefined);
    return { end, reply };
  };
  // The first chunk alone: its answer tells where to go on.
  let next = 0;
  let inFlight = [send(0)];
  let isFirst = true;
  let rewinds = 0;
  for (;;) {
    const oldest = inFlight.shift();
    if (!oldest) return 'failed';
    const reply = await oldest.reply;
    if (isCancelled()) return 'cancelled';
    if (!reply.ok) return reply.error.code;
    const have = Number((reply.data as { have?: unknown } | null)?.have);
    if (!Number.isInteger(have) || have < 0 || have > image.size) return 'failed';
    onProgress(have / image.size);
    if (have === image.size) return 'ok';
    if (isFirst || have < oldest.end) {
      if (!isFirst) rewinds += 1;
      if (rewinds > MAX_REWINDS || have % 3 !== 0) return 'failed';
      // What is still on its way does not fit any more, and the computer ignores it.
      await Promise.all(inFlight.map(({ reply: ignored }) => ignored));
      inFlight = [];
      next = have;
      isFirst = false;
    }
    while (inFlight.length < CHUNKS_IN_FLIGHT && next < image.size) {
      const sent = send(next);
      inFlight.push(sent);
      next = sent.end;
    }
  }
}
