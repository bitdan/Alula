import { sha256 } from '@noble/hashes/sha2.js';
import { bytesToHex, utf8ToBytes } from '@noble/hashes/utils.js';
import { Directory, File, Paths } from 'expo-file-system';

import type { BlobStore } from '../storage/vault';

/** Files in a folder of their own. Names are hashed: they come from the computer and may hold anything. */
export function createBlobStore(folder: string): BlobStore {
  const directory = new Directory(Paths.document, 'computers', folder);
  const fileFor = (name: string) => new File(directory, bytesToHex(sha256(utf8ToBytes(name))));
  return {
    read: async (name) => {
      const file = fileFor(name);
      return file.exists ? file.bytes() : null;
    },
    write: async (name, data) => {
      if (!directory.exists) directory.create({ intermediates: true });
      fileFor(name).write(data);
    },
    remove: async (name) => {
      const file = fileFor(name);
      if (file.exists) file.delete();
    },
    removeAll: async () => {
      if (directory.exists) directory.delete();
    },
  };
}
