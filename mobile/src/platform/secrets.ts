import * as SecureStore from 'expo-secure-store';

import { fromBase64Url, toBase64Url } from '../protocol/bytes';
import { tools } from './tools';

/** Readable only while unlocked, and never part of a backup or moved to another device. */
const OPTIONS: SecureStore.SecureStoreOptions = { keychainAccessible: SecureStore.WHEN_UNLOCKED_THIS_DEVICE_ONLY };
const LENGTH = 32;

/** Reads a 32-byte secret, or creates it the first time. */
export async function loadSecret(name: string): Promise<Uint8Array> {
  const saved = await SecureStore.getItemAsync(name, OPTIONS);
  const bytes = saved ? fromBase64Url(saved) : null;
  if (bytes?.length === LENGTH) return bytes;
  const created = tools.randomBytes(LENGTH);
  await SecureStore.setItemAsync(name, toBase64Url(created), OPTIONS);
  return created;
}

export function deleteSecret(name: string): Promise<void> {
  return SecureStore.deleteItemAsync(name, OPTIONS);
}
