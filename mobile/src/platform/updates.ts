import { requireOptionalNativeModule, type NativeModule } from 'expo';
import { Directory, File, Paths } from 'expo-file-system';
import { AppState } from 'react-native';

import { keptInputs } from '../ui/kept';
import { Updater, type InstallResult, type SavedUpdate, type UpdateTools } from '../update/updater';
import { paired } from './paired';

/** See modules/updater. */
declare class UpdaterModule extends NativeModule {
  versionCode: number;
  version: string;
  publicKey: string;
  manifestUrl: string;
  isIntact: (uri: string, size: number, sha256: string) => Promise<boolean>;
  mayInstall: () => boolean;
  askToAllow: () => void;
  install: (uri: string) => Promise<InstallResult>;
}

/** Null on iOS, where only Apple's store or tools install apps, and in Expo Go. */
const native = requireOptionalNativeModule<UpdaterModule>('AlulaUpdater');

export const installedVersion = native?.version ?? null;

/** Null as well in builds without the public key: they are signed with a key of their own and cannot take a release. */
export const updater = native?.publicKey ? new Updater(createTools(native)) : null;

/** Starting and connecting come first. */
const CHECK_AFTER_MS = 5000;
const MANIFEST_TIMEOUT_MS = 20_000;
let isStarted = false;

export function startUpdates(): void {
  if (!updater || isStarted) return;
  isStarted = true;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const check = () => {
    clearTimeout(timer);
    timer = setTimeout(() => void updater.checkIfDue(), CHECK_AFTER_MS);
  };
  void updater.start();
  check();
  AppState.addEventListener('change', (state) => {
    if (state === 'active') {
      updater.resumed();
      check();
    } else clearTimeout(timer);
  });
}

function createTools(module: UpdaterModule): UpdateTools {
  // The system may empty the cache when space is short. Then the update is downloaded again.
  const folder = new Directory(Paths.cache, 'updates');
  const saved = new File(Paths.document, 'update.json');
  const ensureFolder = () => folder.create({ intermediates: true, idempotent: true });
  return {
    versionCode: module.versionCode,
    publicKey: module.publicKey,
    now: Date.now,
    load: async () => (saved.exists ? (JSON.parse(await saved.text()) as SavedUpdate) : null),
    save: async (value) => saved.write(JSON.stringify(value)),
    fetchManifest: async () => {
      const abort = new AbortController();
      const timer = setTimeout(() => abort.abort(), MANIFEST_TIMEOUT_MS);
      try {
        const response = await fetch(module.manifestUrl, { signal: abort.signal, headers: { 'Cache-Control': 'no-cache' } });
        if (!response.ok) throw new Error(`HTTP ${response.status}`);
        return await response.text();
      } finally {
        clearTimeout(timer);
      }
    },
    freeSpace: () => Paths.availableDiskSpace,
    download: (url, file, onProgress) => {
      ensureFolder();
      const task = File.createDownloadTask(url, new File(folder, file), { onProgress: ({ bytesWritten }) => onProgress(bytesWritten) });
      return { done: task.downloadAsync().then(() => undefined), cancel: () => task.cancel() };
    },
    isIntact: (file, size, sha256) => module.isIntact(new File(folder, file).uri, size, sha256),
    keepOnly: (file) => {
      try {
        if (!folder.exists) return;
        for (const item of folder.list()) if (item.name !== file) item.delete();
      } catch {
        // Tried again with the next start.
      }
    },
    mayInstall: () => module.mayInstall(),
    askToAllow: () => module.askToAllow(),
    beforeInstall: () => paired.saveAll(keptInputs()),
    install: (file) => module.install(new File(folder, file).uri),
  };
}
