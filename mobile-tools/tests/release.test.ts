import { createHash, generateKeyPairSync, type KeyObject } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { publicKey } from '../../release/common/update-signing.mjs';
import notes from '../../mobile-android/release-notes.json';
import { checkTags, createManifest, notesFor } from '../release/create';
import { openManifest, type Release } from '../release/manifest';
import { versionCodeOf } from '../release/version';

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
    expect(() => checkTags('0.1.0', [], 'mobile-v0.1.1')).toThrow('version.txt');
    expect(() => checkTags('0.1.0', ['mobile-v0.2.0'])).toThrow('mobile-v0.2.0');
  });

  it('has notes in both languages', () => {
    const version = readFileSync(new URL('../../mobile-android/version.txt', import.meta.url), 'utf8').trim();
    expect(notesFor(version, notes).zh).not.toBe('');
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
