import { xchacha20poly1305 } from '@noble/ciphers/chacha.js';

import { concatBytes } from '../protocol/bytes';

/** Named blobs in a folder of the app's private storage. */
export type BlobStore = {
  read: (name: string) => Promise<Uint8Array | null>;
  write: (name: string, data: Uint8Array) => Promise<void>;
  remove: (name: string) => Promise<void>;
  removeAll: () => Promise<void>;
};

const NONCE_LENGTH = 24;

/**
 * Encrypted JSON values. The key lives in the system's secure storage, so the files are useless
 * without it: deleting the key alone already makes everything unreadable.
 */
export class Vault {
  private writes: Promise<unknown> = Promise.resolve();
  private isDestroyed = false;

  constructor(
    private readonly blobs: BlobStore,
    private readonly key: Uint8Array,
    private readonly randomBytes: (length: number) => Uint8Array,
  ) {}

  /** Null when there is nothing, or nothing readable. A damaged cache is as good as none. */
  async get(name: string): Promise<unknown> {
    try {
      const sealed = await this.blobs.read(name);
      if (!sealed) return null;
      const plain = xchacha20poly1305(this.key, sealed.subarray(0, NONCE_LENGTH), utf8(name)).decrypt(sealed.subarray(NONCE_LENGTH));
      return JSON.parse(new TextDecoder().decode(plain)) as unknown;
    } catch {
      return null;
    }
  }

  /** Writes happen one after another, in the order they were asked for. */
  set(name: string, value: unknown): Promise<void> {
    return this.enqueue(() => {
      const nonce = this.randomBytes(NONCE_LENGTH);
      const sealed = xchacha20poly1305(this.key, nonce, utf8(name)).encrypt(utf8(JSON.stringify(value)));
      return this.blobs.write(name, concatBytes(nonce, sealed));
    });
  }

  remove(name: string): Promise<void> {
    return this.enqueue(() => this.blobs.remove(name));
  }

  /** Deletes everything and ignores later writes. */
  destroy(): Promise<void> {
    const done = this.enqueue(() => this.blobs.removeAll());
    this.isDestroyed = true;
    return done;
  }

  private enqueue(write: () => Promise<void>): Promise<void> {
    if (this.isDestroyed) return Promise.resolve();
    const result = this.writes.then(write);
    this.writes = result.catch(() => undefined);
    return result;
  }
}

function utf8(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}
