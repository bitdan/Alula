import { createHash, generateKeyPairSync, randomBytes, type KeyObject } from 'node:crypto';
import { beforeEach, describe, expect, it } from 'vitest';

import { publicKey } from '../../release/common/update-signing.mjs';
import app from '../app.json';
import notes from '../release-notes.json';
import { openManifest, type Release } from '../src/update/manifest';
import { Updater, type InstallResult, type SavedUpdate, type UpdateTools } from '../src/update/updater';
import { versionCodeOf } from '../src/update/version';
import { keyPairFrom } from '../src/protocol/noise';
import { Vault } from '../src/storage/vault';
import { PairedComputers } from '../src/sync/pairedComputers';
import { checkTags, createManifest, notesFor } from '../tools/release/create';
import { FakeNetwork, MemoryBlobs } from './support';

const key: KeyObject = generateKeyPairSync('ed25519').privateKey;
const otherKey: KeyObject = generateKeyPairSync('ed25519').privateKey;
const APK = Buffer.from('a new version of the app');

function manifest(change: Partial<Release> = {}, signedWith = key): string {
  const sha256 = createHash('sha256').update(APK).digest('hex');
  return createManifest({ version: '1.2.0', notes: { zh: '新', en: 'new' }, url: 'https://example.com/a.apk', size: APK.length, sha256, ...change }, signedWith);
}

describe('version', () => {
  it('makes a number that grows with the version', () => {
    const versions = ['0.0.1', '0.0.2', '0.0.10', '0.1.0', '0.10.0', '1.0.0', '1.2.3', '2.0.0'];
    const codes = versions.map(versionCodeOf);
    expect(codes).toEqual([...codes].sort((left, right) => left - right));
    expect(new Set(codes).size).toBe(versions.length);
    expect(versionCodeOf('1.2.3')).toBe(1_002_003);
  });

  it.each(['', '1.2', '1.2.3-beta', 'v1.2.3', '01.2.3', '1.1000.0', '0.0.0', '9999.0.0'])('refuses "%s"', (version) => {
    expect(() => versionCodeOf(version)).toThrow();
  });

  it('is released only above every other release, under its own tag', () => {
    expect(checkTags('0.1.0', ['mobile-v0.0.9', 'mobile-latest', 'alula-v9.0.0-1', 'mobile-v0.1.0'], 'mobile-v0.1.0')).toBe(1000);
    expect(() => checkTags('0.1.0', [], 'mobile-v0.1.1')).toThrow('app.json');
    expect(() => checkTags('0.1.0', ['mobile-v0.2.0'])).toThrow('mobile-v0.2.0');
  });

  it('has notes in both languages', () => {
    expect(notesFor(app.expo.version, notes).zh).not.toBe('');
    expect(() => notesFor('9.9.9', notes)).toThrow('9.9.9');
  });
});

describe('manifest', () => {
  it('is read when signed with the key', () => {
    expect(openManifest(manifest(), publicKey(key))).toMatchObject({ versionCode: 1_002_000, version: '1.2.0', size: APK.length });
  });

  it('is refused with another key, or none', () => {
    expect(openManifest(manifest({}, otherKey), publicKey(key))).toBeNull();
    expect(openManifest(manifest(), '')).toBeNull();
  });

  it('is refused after any change', () => {
    const { payload, signature } = JSON.parse(manifest()) as { payload: string; signature: string };
    expect(openManifest(JSON.stringify({ payload: payload.replace('1.2.0', '1.2.1'), signature }), publicKey(key))).toBeNull();
    expect(openManifest(JSON.stringify({ payload: `${payload} `, signature }), publicKey(key))).toBeNull();
    expect(openManifest(JSON.stringify({ payload, signature: signature.replace(/^./, (first) => (first === 'A' ? 'B' : 'A')) }), publicKey(key))).toBeNull();
  });

  it.each(['', 'null', '[]', '{}', '<html>', '{"payload":1,"signature":2}'])('is refused when it is %s', (text) => {
    expect(openManifest(text, publicKey(key))).toBeNull();
  });

  it('is not made of values the app would refuse', () => {
    expect(() => manifest({ url: 'file:///a.apk' })).toThrow();
    expect(() => manifest({ size: 0 })).toThrow();
    expect(() => manifest({ sha256: 'abc' })).toThrow();
  });
});

/** A device: its files survive the app, everything else is new with every start. */
class FakeDevice {
  readonly files = new Map<string, Buffer>();
  saved: SavedUpdate | null = null;
  now = 1_000_000_000_000;
  served: string | null = manifest();
  apk: Buffer | null = APK;
  space = 1_000_000;
  mayInstall = true;
  answer: InstallResult = 'done';
  readonly log: string[] = [];
  /** Holds the download back until it is called. */
  arrive: (() => void) | null = null;
  isSlow = false;
  versionCode = 1_000_000;

  load = async (): Promise<SavedUpdate | null> => this.saved;

  start(): Updater {
    const tools: UpdateTools = {
      versionCode: this.versionCode,
      publicKey: publicKey(key),
      now: () => (this.now += 1),
      load: () => this.load(),
      save: async (saved) => void (this.saved = saved),
      fetchManifest: async () => {
        this.log.push('check');
        if (this.served === null) throw new Error('offline');
        return this.served;
      },
      freeSpace: () => this.space,
      download: (_url, file, onProgress) => {
        this.log.push('download');
        const done = new Promise<void>((resolve, reject) => {
          const finish = () => {
            if (!this.apk) return reject(new Error('offline'));
            onProgress(this.apk.length);
            this.files.set(file, this.apk);
            resolve();
          };
          if (this.isSlow) this.arrive = finish;
          else finish();
        });
        // As in expo-file-system, a cancelled download may never settle.
        return { done, cancel: () => void this.log.push('cancel') };
      },
      isIntact: async (file, size, sha256) => {
        const data = this.files.get(file);
        return data?.length === size && createHash('sha256').update(data).digest('hex') === sha256;
      },
      keepOnly: (keep) => [...this.files.keys()].forEach((file) => file !== keep && this.files.delete(file)),
      mayInstall: () => this.mayInstall,
      askToAllow: () => void this.log.push('settings'),
      beforeInstall: async () => void this.log.push('save'),
      install: async () => {
        this.log.push('install');
        return this.answer;
      },
    };
    return new Updater(tools);
  }
}

const DAY = 24 * 60 * 60 * 1000;
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
let device: FakeDevice;
let updater: Updater;

beforeEach(() => {
  device = new FakeDevice();
  updater = device.start();
});

const restart = () => (updater = device.start());
const problem = () => updater.getState().problem;

describe('checking', () => {
  it('happens once a day, also across restarts', async () => {
    await updater.checkIfDue();
    await updater.checkIfDue();
    await restart().checkIfDue();
    expect(device.log).toEqual(['check']);
    device.now += DAY;
    await updater.checkIfDue();
    expect(device.log).toEqual(['check', 'check']);
  });

  it('is not put off by a clock that was set back', async () => {
    await updater.checkIfDue();
    device.now -= 30 * DAY;
    await updater.checkIfDue();
    expect(device.log).toHaveLength(2);
  });

  it.each([1_002_000, 1_002_001])('offers nothing to version code %i', async (versionCode) => {
    device.versionCode = versionCode;
    await restart().checkNow();
    expect(updater.getState()).toMatchObject({ check: 'current', release: null });
  });

  it('says what went wrong only when asked', async () => {
    device.served = null;
    await updater.checkIfDue();
    expect(updater.getState().check).toBe('idle');
    await updater.checkNow();
    expect(updater.getState().check).toBe('failed');
    device.served = manifest({}, otherKey);
    await updater.checkNow();
    expect(updater.getState()).toMatchObject({ check: 'untrusted', release: null });
  });

  it('hides a release until there is another, or it is asked for', async () => {
    await updater.checkIfDue();
    updater.hide();
    await restart().start();
    expect(updater.getState()).toMatchObject({ isHidden: true, release: { version: '1.2.0' } });
    device.now += DAY;
    await updater.checkIfDue();
    expect(updater.getState().isHidden).toBe(true);
    await updater.checkNow();
    expect(updater.getState().isHidden).toBe(false);
    updater.hide();
    device.served = manifest({ version: '1.3.0', sha256: 'a'.repeat(64) });
    device.now += DAY;
    await updater.checkIfDue();
    expect(updater.getState()).toMatchObject({ isHidden: false, release: { version: '1.3.0' } });
  });

  it('goes on without what was saved when it cannot be read', async () => {
    device.load = () => Promise.reject(new SyntaxError('damaged'));
    await restart().checkIfDue();
    expect(updater.getState().release?.version).toBe('1.2.0');
  });

  it('does not trust what was saved without its signature', async () => {
    device.saved = { checkedAt: device.now, manifest: manifest({}, otherKey), file: null, hidden: 0 };
    await updater.start();
    expect(updater.getState().release).toBeNull();
  });
});

describe('downloading', () => {
  beforeEach(() => updater.checkIfDue());

  it('waits for the user, then for the user again', async () => {
    expect(device.log).toEqual(['check']);
    await updater.startDownload();
    expect(updater.getState()).toMatchObject({ step: 'ready', problem: null });
    expect(device.log).toEqual(['check', 'download']);
  });

  it('can be cancelled and started again', async () => {
    device.isSlow = true;
    void updater.startDownload();
    const late = device.arrive;
    updater.cancelDownload();
    expect(updater.getState()).toMatchObject({ step: 'offered', problem: null, received: 0 });
    void updater.startDownload();
    late?.();
    await settle();
    expect(updater.getState()).toMatchObject({ step: 'downloading', received: 0 });
    device.arrive?.();
    await settle();
    expect(updater.getState().step).toBe('ready');
  });

  it('can be tried again without a network', async () => {
    device.apk = null;
    await updater.startDownload();
    expect(updater.getState()).toMatchObject({ step: 'offered', problem: 'network' });
    device.apk = APK;
    await updater.startDownload();
    expect(updater.getState()).toMatchObject({ step: 'ready', problem: null });
  });

  it.each([
    ['changed', Buffer.from('A new version of the app')],
    ['short', APK.subarray(1)],
    ['long', Buffer.concat([APK, APK])],
  ])('deletes a file that is %s', async (_, apk) => {
    device.apk = apk;
    await updater.startDownload();
    await settle();
    expect(updater.getState()).toMatchObject({ step: 'offered', problem: 'damaged' });
  });

  it('does not start without space', async () => {
    device.space = APK.length * 2;
    await updater.startDownload();
    expect(problem()).toBe('space');
    expect(device.log).toEqual(['check']);
  });

  it('is still there after a restart, unless it was changed', async () => {
    await updater.startDownload();
    await restart().start();
    expect(updater.getState().step).toBe('ready');
    for (const file of device.files.keys()) device.files.set(file, Buffer.from('something else'));
    await restart().start();
    expect(updater.getState().step).toBe('offered');
    expect(device.files.size).toBe(0);
  });

  it('survives a check that finds the same release, with other notes', async () => {
    await updater.startDownload();
    device.served = manifest({ notes: { zh: '改过', en: 'corrected' } });
    await updater.checkNow();
    expect(updater.getState()).toMatchObject({ step: 'ready', release: { notes: { en: 'corrected' } } });
    await restart().start();
    expect(updater.getState()).toMatchObject({ step: 'ready', release: { notes: { en: 'corrected' } } });
  });

  it('is deleted once installed, or when something newer is out', async () => {
    await updater.startDownload();
    device.served = manifest({ version: '1.3.0', sha256: 'a'.repeat(64) });
    device.now += DAY;
    await updater.checkIfDue();
    expect(updater.getState()).toMatchObject({ step: 'offered', release: { version: '1.3.0' } });
    expect(device.files.size).toBe(0);

    device.served = manifest();
    await updater.checkNow();
    await updater.startDownload();
    expect(device.files.size).toBe(1);
    device.versionCode = 1_002_000;
    await restart().start();
    expect(updater.getState().release).toBeNull();
    expect(device.files.size).toBe(0);
  });
});

describe('installing', () => {
  beforeEach(async () => {
    await updater.checkIfDue();
    await updater.startDownload();
    device.log.length = 0;
  });

  it('saves everything first', async () => {
    await updater.install();
    expect(device.log).toEqual(['save', 'install']);
  });

  it('asks for permission, and goes on once back with it', async () => {
    device.mayInstall = false;
    await updater.install();
    expect(updater.getState().step).toBe('asking');
    updater.allow();
    updater.resumed();
    expect(problem()).toBe('notAllowed');
    expect(device.log).toEqual(['settings']);
    device.mayInstall = true;
    updater.resumed();
    await settle();
    expect(device.log).toEqual(['settings', 'save', 'install']);
  });

  it.each(['cancelled', 'signature', 'space', 'blocked', 'failed'] as const)('can be tried again when %s', async (answer) => {
    device.answer = answer;
    await updater.install();
    expect(updater.getState()).toMatchObject({ step: 'ready', problem: answer });
  });

  it('deletes a file that was changed since, or that the system cannot read', async () => {
    device.answer = 'invalid';
    await updater.install();
    expect(updater.getState()).toMatchObject({ step: 'offered', problem: 'damaged' });
    await updater.startDownload();
    device.log.length = 0;
    for (const file of device.files.keys()) device.files.set(file, Buffer.from('something else'));
    await updater.install();
    expect(updater.getState()).toMatchObject({ step: 'offered', problem: 'damaged' });
    expect(device.log).not.toContain('install');
  });
});

describe('saving before the app is replaced', () => {
  it('keeps a draft just typed and what was entered into cards, once', async () => {
    const random = (length: number) => Uint8Array.from(randomBytes(length));
    const device = keyPairFrom(random(32));
    const vaultKey = random(32);
    const blobs = new Map<string | null, MemoryBlobs>();
    const start = (restored: Record<string, unknown>[]) =>
      new PairedComputers({
        tools: new FakeNetwork().tools,
        loadDevice: async () => device,
        openVault: async (id) => {
          const files = blobs.get(id) ?? new MemoryBlobs();
          blobs.set(id, files);
          return new Vault(files, vaultKey, random);
        },
        deleteVaultKey: async () => undefined,
        appVersion: '1.0.0',
        onRevoked: () => undefined,
        restoreInputs: (inputs) => restored.push(inputs),
      });
    // A computer paired earlier, as the list keeps it.
    const id = 'A'.repeat(43);
    const list = new MemoryBlobs();
    blobs.set(null, list);
    await new Vault(list, vaultKey, random).set('computers', { computers: [{ id, name: 'PC', addresses: [] }], selectedId: id });

    const before = start([]);
    await before.load();
    before.getState().computers[0]?.computer.setDraft('claude:1', { text: '还没发出的话' });
    await before.saveAll({ 'answers/1': [{ options: [1], text: '' }] });

    const restored: Record<string, unknown>[] = [];
    const after = start(restored);
    await after.load();
    expect(after.getState().computers[0]?.computer.getDraft('claude:1').text).toBe('还没发出的话');
    expect(restored).toEqual([{ 'answers/1': [{ options: [1], text: '' }] }]);
    await start(restored).load();
    expect(restored).toHaveLength(1);
    for (const app of [before, after]) app.getState().computers.forEach(({ computer }) => computer.stop());
  });
});
