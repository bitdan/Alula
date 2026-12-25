import { ed25519 } from '@noble/curves/ed25519.js';

import { fromBase64Url } from '../protocol/bytes';

/** What `mobile-latest` says about the newest release. */
export type Release = {
  versionCode: number;
  version: string;
  notes: { zh: string; en: string };
  /** Of the APK, under the tag of its version: it never changes once published. */
  url: string;
  size: number;
  sha256: string;
};

/** The payload is a string, so that what is signed is exactly what is read. */
type Envelope = { payload: string; signature: string };

/** The computer app is signed with the same key. This keeps one from passing for the other. */
const PURPOSE = 'alula-mobile-update/1\n';
const MAX_LENGTH = 64 * 1024;

export function signedBytes(payload: string): Uint8Array {
  return new TextEncoder().encode(PURPOSE + payload);
}

/** Null unless it is signed with the key and complete. */
export function openManifest(text: string, publicKey: string): Release | null {
  if (text.length > MAX_LENGTH) return null;
  try {
    const { payload, signature } = JSON.parse(text) as Partial<Envelope>;
    const key = fromBase64(publicKey);
    if (typeof payload !== 'string' || typeof signature !== 'string' || key?.length !== 32) return null;
    const signatureBytes = fromBase64(signature);
    if (signatureBytes?.length !== 64 || !ed25519.verify(signatureBytes, signedBytes(payload), key, { zip215: false })) return null;
    const release = JSON.parse(payload) as Release;
    return isRelease(release) ? release : null;
  } catch {
    return null;
  }
}

export function isRelease(value: Release): boolean {
  return (
    isPositive(value.versionCode) &&
    isPositive(value.size) &&
    typeof value.version === 'string' &&
    typeof value.notes.zh === 'string' &&
    typeof value.notes.en === 'string' &&
    /^https?:\/\//.test(value.url) &&
    /^[0-9a-f]{64}$/.test(value.sha256)
  );
}

function isPositive(value: number): boolean {
  return Number.isSafeInteger(value) && value > 0;
}

function fromBase64(text: string): Uint8Array | null {
  return fromBase64Url(text.replace(/=+$/, '').replaceAll('+', '-').replaceAll('/', '_'));
}
