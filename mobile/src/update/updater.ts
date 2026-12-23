import { openManifest, type Release } from './manifest';

/** How the system answered. When it installs, it usually ends the app before saying so. */
export type InstallResult = 'done' | 'cancelled' | 'signature' | 'space' | 'blocked' | 'invalid' | 'failed';

export type UpdateProblem = 'network' | 'damaged' | 'space' | 'notAllowed' | 'cancelled' | 'signature' | 'blocked' | 'failed';

export type UpdateState = {
  /** The last check: `idle` until there was one, and after one nobody asked for that failed. */
  check: 'idle' | 'checking' | 'current' | 'failed' | 'untrusted';
  /** Newer than what is installed. */
  release: Release | null;
  step: 'offered' | 'downloading' | 'checking' | 'ready' | 'asking' | 'installing';
  /** Bytes downloaded. */
  received: number;
  problem: UpdateProblem | null;
  /** "Later" was chosen for this release. The settings still show it. */
  isHidden: boolean;
};

export type SavedUpdate = {
  checkedAt: number;
  /** As it was signed: it is verified again when it is read. */
  manifest: string | null;
  /** Downloaded and intact. */
  file: string | null;
  hidden: number;
};

export type Download = { done: Promise<void>; cancel: () => void };

export type UpdateTools = {
  versionCode: number;
  publicKey: string;
  now: () => number;
  load: () => Promise<SavedUpdate | null>;
  save: (saved: SavedUpdate) => Promise<void>;
  fetchManifest: () => Promise<string>;
  freeSpace: () => number;
  download: (url: string, file: string, onProgress: (received: number) => void) => Download;
  isIntact: (file: string, size: number, sha256: string) => Promise<boolean>;
  /** Deletes every downloaded file but this one. */
  keepOnly: (file: string | null) => void;
  mayInstall: () => boolean;
  /** Opens the system settings where the user can allow it. */
  askToAllow: () => void;
  /** The system ends the app to replace it. Everything not saved yet has to be saved here. */
  beforeInstall: () => Promise<void>;
  install: (file: string) => Promise<InstallResult>;
};

const CHECK_EVERY_MS = 24 * 60 * 60 * 1000;
/** The APK here, the system's own copy of it, and what it unpacks. */
const SPACE_FACTOR = 3;

/** Finds, downloads and installs a newer version of the app. Every step that costs something waits for the user. */
export class Updater {
  private state: UpdateState = { check: 'idle', release: null, step: 'offered', received: 0, problem: null, isHidden: false };
  private saved: SavedUpdate = { checkedAt: 0, manifest: null, file: null, hidden: 0 };
  private readonly listeners = new Set<() => void>();
  private download: Download | null = null;
  /** Goes up with every attempt, so that what an earlier one still reports is ignored. */
  private attempt = 0;
  private file: string | null = null;
  private isAsked = false;
  private started: Promise<void> | null = null;

  constructor(private readonly tools: UpdateTools) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getState = (): UpdateState => this.state;

  /** Picks up what an earlier run of the app left, and deletes what is of no use any more. */
  start(): Promise<void> {
    this.started ??= this.restore();
    return this.started;
  }

  /** At most once a day, and silent unless there is something new. */
  async checkIfDue(): Promise<void> {
    await this.start();
    const since = this.tools.now() - this.saved.checkedAt;
    // A clock that was set back must not put it off for longer.
    if (since < 0 || since >= CHECK_EVERY_MS) await this.check(false);
  }

  checkNow = async (): Promise<void> => {
    await this.start();
    await this.check(true);
  };

  hide = (): void => {
    if (!this.state.release) return;
    this.update({ isHidden: true });
    this.remember({ hidden: this.state.release.versionCode });
  };

  startDownload = async (): Promise<void> => {
    const { release, step } = this.state;
    if (!release || step !== 'offered') return;
    if (this.tools.freeSpace() < release.size * SPACE_FACTOR) return this.update({ problem: 'space' });
    const attempt = (this.attempt += 1);
    // A name of its own: a cancelled download may still be writing to the last one.
    const file = `${release.versionCode}-${this.tools.now()}-${attempt}.apk`;
    this.tools.keepOnly(null);
    this.update({ step: 'downloading', received: 0, problem: null, isHidden: false });
    try {
      this.download = this.tools.download(release.url, file, (received) => {
        if (attempt !== this.attempt || this.state.step !== 'downloading') return;
        // Never fill the device with something that cannot be right.
        if (received > release.size) this.giveUp('damaged');
        else this.update({ received });
      });
      await this.download.done;
    } catch {
      if (attempt === this.attempt) this.giveUp(this.tools.freeSpace() < release.size - this.state.received ? 'space' : 'network');
      return;
    }
    if (attempt !== this.attempt) return;
    this.download = null;
    this.update({ step: 'checking' });
    const isIntact = await this.isIntact(file, release);
    if (attempt !== this.attempt) return;
    if (!isIntact) return this.giveUp('damaged');
    this.file = file;
    this.remember({ file });
    this.update({ step: 'ready' });
  };

  cancelDownload = (): void => {
    if (this.state.step === 'downloading' || this.state.step === 'checking') this.giveUp(null);
  };

  /** Also starts over when the system's question was left without an answer. */
  install = async (): Promise<void> => {
    const { release, step } = this.state;
    const file = this.file;
    if (!release || !file || !['ready', 'asking', 'installing'].includes(step)) return;
    if (!this.tools.mayInstall()) return this.update({ step: 'asking', problem: null });
    const attempt = (this.attempt += 1);
    this.update({ step: 'installing', problem: null });
    // It may have been lying here for days.
    const isIntact = await this.isIntact(file, release);
    if (attempt !== this.attempt) return;
    if (!isIntact) return this.giveUp('damaged');
    await this.tools.beforeInstall();
    if (attempt !== this.attempt) return;
    const result = await this.tools.install(file).catch((): InstallResult => 'failed');
    if (attempt !== this.attempt || result === 'done') return;
    if (result === 'invalid') this.giveUp('damaged');
    else this.update({ step: 'ready', problem: result });
  };

  allow = (): void => {
    if (this.state.step === 'asking') this.tools.askToAllow();
  };

  /** Back in the app, maybe from the system settings. */
  resumed(): void {
    if (this.state.step !== 'asking') return;
    if (this.tools.mayInstall()) void this.install();
    else this.update({ problem: 'notAllowed' });
  }

  private async restore(): Promise<void> {
    this.saved = { ...this.saved, ...(await this.tools.load().catch(() => null)) };
    const { manifest, hidden, file } = this.saved;
    const release = manifest === null ? null : this.newer(openManifest(manifest, this.tools.publicKey));
    const isReady = release !== null && file !== null && (await this.isIntact(file, release));
    this.file = isReady ? file : null;
    this.tools.keepOnly(this.file);
    if (release) this.update({ release, step: isReady ? 'ready' : 'offered', isHidden: hidden === release.versionCode });
  }

  private async check(isAsked: boolean): Promise<void> {
    // Asked for while the daily check is on its way: that one answers.
    this.isAsked = isAsked || (this.state.check === 'checking' && this.isAsked);
    const isBusy = this.state.step !== 'offered' && this.state.step !== 'ready';
    if (this.state.check === 'checking' || isBusy) return;
    this.update({ check: 'checking' });
    this.remember({ checkedAt: this.tools.now() });
    let manifest: string;
    try {
      manifest = await this.tools.fetchManifest();
    } catch {
      return this.update({ check: this.isAsked ? 'failed' : 'idle' });
    }
    const latest = openManifest(manifest, this.tools.publicKey);
    if (!latest) return this.update({ check: this.isAsked ? 'untrusted' : 'idle' });
    const release = this.newer(latest);
    const { release: known, step } = this.state;
    if (release && known?.versionCode === release.versionCode && known.sha256 === release.sha256) {
      // What is downloaded stays good. Only the notes may have been corrected.
      this.remember({ manifest });
      return this.update({ check: 'idle', release, ...(this.isAsked && { isHidden: false }) });
    }
    // The user went on with the known one while this was on its way. The next check sees the new one.
    if (step !== 'offered' && step !== 'ready') return this.update({ check: 'idle' });
    this.file = null;
    this.tools.keepOnly(null);
    this.remember({ manifest: release && manifest, file: null });
    this.update({
      check: release ? 'idle' : 'current',
      release,
      step: 'offered',
      received: 0,
      problem: null,
      isHidden: !this.isAsked && release?.versionCode === this.saved.hidden,
    });
  }

  private isIntact(file: string, { size, sha256 }: Release): Promise<boolean> {
    return this.tools.isIntact(file, size, sha256).catch(() => false);
  }

  private newer(release: Release | null): Release | null {
    return release && release.versionCode > this.tools.versionCode ? release : null;
  }

  private giveUp(problem: UpdateProblem | null): void {
    this.attempt += 1;
    this.download?.cancel();
    this.download = null;
    this.file = null;
    this.tools.keepOnly(null);
    this.remember({ file: null });
    this.update({ step: 'offered', received: 0, problem });
  }

  private remember(change: Partial<SavedUpdate>): void {
    this.saved = { ...this.saved, ...change };
    // Without it the app only checks again.
    void this.tools.save(this.saved).catch(() => undefined);
  }

  private update(change: Partial<UpdateState>): void {
    this.state = { ...this.state, ...change };
    for (const listener of [...this.listeners]) listener();
  }
}
