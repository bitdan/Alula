import type { KeyObject } from 'node:crypto';

import { publicKey, signBytes } from '../../../release/common/update-signing.mjs';
import { openManifest, signedBytes, type Release } from '../../src/update/manifest';
import { versionCodeOf } from '../../src/update/version';

export const TAG_PREFIX = 'mobile-v';

/** Returns the version code. Throws unless it is higher than that of every other release. */
export function checkTags(version: string, existing: readonly string[], pushed?: string): number {
  const tag = TAG_PREFIX + version;
  if (pushed !== undefined && pushed !== tag) throw new Error(`The tag ${pushed} does not match the version in app.json, which makes ${tag}`);
  const versionCode = versionCodeOf(version);
  for (const other of existing) {
    if (other === tag || !other.startsWith(TAG_PREFIX)) continue;
    if (versionCodeOf(other.slice(TAG_PREFIX.length)) >= versionCode) throw new Error(`${other} is released already. Raise the version in app.json above it`);
  }
  return versionCode;
}

export function notesFor(version: string, all: Partial<Record<string, Release['notes']>>): Release['notes'] {
  const notes = all[version];
  if (!notes?.zh || !notes.en) throw new Error(`release-notes.json says nothing about ${version}, or not in both languages`);
  return notes;
}

export function createManifest(release: Omit<Release, 'versionCode'>, key: KeyObject): string {
  const payload = JSON.stringify({ versionCode: versionCodeOf(release.version), ...release } satisfies Release);
  const text = JSON.stringify({ payload, signature: signBytes(signedBytes(payload), key) });
  // The app reads it with this very function.
  if (!openManifest(text, publicKey(key))) throw new Error('The app would not accept this manifest');
  return `${text}\n`;
}
