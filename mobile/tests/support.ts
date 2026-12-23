import { randomBytes, randomUUID } from 'node:crypto';

import type { ConnectionTools, SocketEvents } from '../src/connection/channel';
import { keyPairFrom } from '../src/protocol/noise';
import { Vault, type BlobStore } from '../src/storage/vault';
import { Computer } from '../src/sync/computer';
import { FakeComputer } from '../tools/fakeComputer/fakeComputer';

const random = (length: number) => Uint8Array.from(randomBytes(length));

/** Sockets without a network. An address without a computer behind it never answers. */
export class FakeNetwork {
  readonly hosts = new Map<string, FakeComputer>();
  readonly opened: string[] = [];
  /** When set, everything sent disappears and nobody is told: a sleeping computer. */
  isSilent = false;

  readonly tools: ConnectionTools = {
    randomBytes: random,
    createId: randomUUID,
    openSocket: (url, events) => this.open(url, events),
    after: (delay, run) => {
      const timer = setTimeout(run, delay);
      return () => clearTimeout(timer);
    },
  };

  private open(url: string, events: SocketEvents) {
    this.opened.push(url);
    const host = this.hosts.get(url.replace(/^ws:\/\/|\/v1$/g, ''));
    let isOpen = true;
    const later = (run: () => void) => void setTimeout(run, 1);
    const close = () => {
      if (!isOpen) return;
      isOpen = false;
      server?.closed();
      later(events.onClose);
    };
    // The computer closes after what it already sent has arrived, as a real socket does.
    const server = host?.accept((data) => later(() => isOpen && !this.isSilent && events.onData(data)), () => later(close));
    if (host) later(() => isOpen && events.onOpen());
    return {
      send: (data: Uint8Array) => later(() => isOpen && !this.isSilent && server?.data(data)),
      close,
    };
  }
}

export class MemoryBlobs implements BlobStore {
  readonly files = new Map<string, Uint8Array>();
  read = async (name: string) => this.files.get(name) ?? null;
  write = async (name: string, data: Uint8Array) => void this.files.set(name, data);
  remove = async (name: string) => void this.files.delete(name);
  removeAll = async () => this.files.clear();
}

export function createFakeComputer(): FakeComputer {
  return new FakeComputer(random);
}

/** An app that is already paired with `fake`, sharing `storage` with earlier runs of itself. */
export function createApp(network: FakeNetwork, fake: FakeComputer, storage = createStorage()) {
  const { blobs, device, vaultKey } = storage;
  let revoked = 0;
  const computer = new Computer({
    addresses: [...network.hosts.keys()],
    computerKey: fake.keys.publicKey,
    device,
    name: 'PC',
    vault: new Vault(blobs, vaultKey, random),
    tools: network.tools,
    appVersion: 'test',
    onRevoked: () => {
      revoked += 1;
      void computer.destroy();
    },
  });
  return { computer, storage, revokedTimes: () => revoked };
}

export function createStorage() {
  return { blobs: new MemoryBlobs(), device: keyPairFrom(random(32)), vaultKey: random(32) };
}
