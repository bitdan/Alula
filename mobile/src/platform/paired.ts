import { bytesToHex } from '@noble/hashes/utils.js';
import { Alert } from 'react-native';

import app from '../../app.json';
import { currentStrings } from '../i18n/strings';
import { fromBase64Url } from '../protocol/bytes';
import { keyPairFrom } from '../protocol/noise';
import { Vault } from '../storage/vault';
import { PairedComputers } from '../sync/pairedComputers';
import { restoreInputs } from '../ui/kept';
import { createBlobStore } from './blobs';
import { deleteSecret, loadSecret } from './secrets';
import { tools } from './tools';

/** Secure storage and folders take few characters, and file systems may ignore case: use hex. */
function nameFor(id: string | null): string {
  return id === null ? 'list' : bytesToHex((fromBase64Url(id) ?? new Uint8Array()).subarray(0, 16));
}

const vaultKeyName = (id: string | null) => `vault.${nameFor(id)}`;

/** The one instance the app uses. It outlives every screen. */
export const paired = new PairedComputers({
  tools,
  loadDevice: async () => keyPairFrom(await loadSecret('device')),
  openVault: async (id) => new Vault(createBlobStore(nameFor(id)), await loadSecret(vaultKeyName(id)), tools.randomBytes),
  deleteVaultKey: (id) => deleteSecret(vaultKeyName(id)),
  appVersion: app.expo.version,
  restoreInputs,
  onRevoked: (name) => Alert.alert(currentStrings().revoked(name)),
});
