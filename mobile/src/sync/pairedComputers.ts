import type { ConnectionTools } from '../connection/channel';
import { pairWith, type PairResult } from '../connection/pair';
import { fromBase64Url, toBase64Url } from '../protocol/bytes';
import type { KeyPair } from '../protocol/noise';
import type { PairingLink } from '../protocol/pairing';
import type { Vault } from '../storage/vault';
import { Computer } from './computer';

/** `id` is the computer's public key: the one thing about it that never changes. */
type SavedComputer = { id: string; name: string; addresses: readonly string[] };

export type PairedComputer = SavedComputer & { computer: Computer };

export type PairedState = {
  isReady: boolean;
  computers: readonly PairedComputer[];
  selectedId: string | null;
  /** The session last looked at, by computer. */
  lastSessions: Readonly<Record<string, string>>;
  /** Counts the sessions opened from a notification, which must come to the front. */
  opened: number;
  settings: Settings;
};

export type Settings = {
  /** Stay connected in the background, to notify. */
  staysConnected: boolean;
  notifiesDone: boolean;
};

const DEFAULT_SETTINGS: Settings = { staysConnected: true, notifiesDone: true };

export type PairedOptions = {
  tools: ConnectionTools;
  loadDevice: () => Promise<KeyPair>;
  /** One vault for the list itself, and one for each computer. */
  openVault: (id: string | null) => Promise<Vault>;
  deleteVaultKey: (id: string) => Promise<void>;
  appVersion: string;
  /** Gets back what `saveAll` was given, before the computers are shown. */
  restoreInputs?: (inputs: Record<string, unknown>) => void;
  onRevoked: (name: string) => void;
};

/** The computers this device is paired with. Lives as long as the app. */
export class PairedComputers {
  private state: PairedState = { isReady: false, computers: [], selectedId: null, lastSessions: {}, opened: 0, settings: DEFAULT_SETTINGS };
  private readonly listeners = new Set<() => void>();
  private vault: Vault | null = null;
  private device: KeyPair | null = null;
  private isForeground = true;
  private isKeptAlive = false;
  private hasNetwork = true;

  constructor(private readonly options: PairedOptions) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getState = (): PairedState => this.state;

  /** Shows the local copies first and connects after that. */
  async load(): Promise<void> {
    this.device = await this.options.loadDevice();
    this.vault = await this.options.openVault(null);
    const saved = (await this.vault.get('computers')) as (Partial<Omit<PairedState, 'computers' | 'isReady'>> & { computers: SavedComputer[] }) | null;
    const computers = await Promise.all((saved?.computers ?? []).map((computer) => this.create(computer)));
    await Promise.all(computers.map(({ computer }) => computer.restore()));
    const inputs = await this.vault.get('inputs');
    if (inputs) {
      this.options.restoreInputs?.(inputs as Record<string, unknown>);
      void this.vault.remove('inputs').catch(() => undefined);
    }
    this.update({ isReady: true, computers, selectedId: saved?.selectedId ?? null, lastSessions: saved?.lastSessions ?? {}, settings: { ...DEFAULT_SETTINGS, ...saved?.settings } });
    for (const { computer } of computers) computer.start();
  }

  async pair(link: PairingLink, deviceName: string, platform: 'android' | 'ios'): Promise<PairResult> {
    if (!this.device) throw new Error('Not loaded yet');
    const result = await pairWith(link, this.device, { name: deviceName, platform }, this.options.tools);
    if (!result.ok) return result;
    const id = toBase64Url(link.publicKey);
    const known = this.state.computers.find((candidate) => candidate.id === id);
    known?.computer.stop();
    const paired = await this.create({ id, name: known?.name ?? '', addresses: link.addresses });
    if (known) await paired.computer.restore();
    this.update({ computers: [...this.state.computers.filter((candidate) => candidate.id !== id), paired], selectedId: id });
    await this.save();
    paired.computer.start(result.channel);
    return result;
  }

  /** Deletes everything this device knows about the computer. */
  async forget(id: string): Promise<void> {
    const paired = this.state.computers.find((candidate) => candidate.id === id);
    if (!paired) return;
    const computers = this.state.computers.filter((candidate) => candidate.id !== id);
    const { [id]: _, ...lastSessions } = this.state.lastSessions;
    this.update({ computers, lastSessions, selectedId: computers[0]?.id ?? null });
    // The key goes first: without it nothing left behind could be read.
    await this.options.deleteVaultKey(id);
    await paired.computer.destroy();
    await this.save();
  }

  select(id: string): void {
    this.update({ selectedId: id });
    void this.save();
  }

  rememberSession(id: string, sessionKey: string): void {
    if (this.state.lastSessions[id] === sessionKey) return;
    this.update({ lastSessions: { ...this.state.lastSessions, [id]: sessionKey } });
    void this.save();
  }

  /** From a notification. The session may be gone by now; its computer is shown all the same. */
  openSession(id: string, sessionKey: string): void {
    if (!this.state.computers.some((candidate) => candidate.id === id)) return;
    const lastSessions = { ...this.state.lastSessions, [id]: sessionKey };
    this.update({ selectedId: id, lastSessions, opened: this.state.opened + 1 });
    void this.save();
  }

  /** Before the app is ended by an update: what waits to be saved, and what was typed into cards. */
  async saveAll(inputs: Record<string, unknown>): Promise<void> {
    await Promise.all([
      this.save(),
      this.vault?.set('inputs', inputs).catch(() => undefined),
      ...this.state.computers.map(({ computer }) => computer.saveAll()),
    ]);
  }

  changeSettings(change: Partial<Settings>): void {
    this.update({ settings: { ...this.state.settings, ...change } });
    void this.save();
  }

  setForeground(isForeground: boolean, keepAlive = false): void {
    this.isForeground = isForeground;
    this.isKeptAlive = keepAlive;
    for (const { computer } of this.state.computers) computer.setForeground(isForeground, keepAlive);
  }

  setNetwork(hasNetwork: boolean): void {
    if (this.hasNetwork === hasNetwork) return;
    this.hasNetwork = hasNetwork;
    for (const { computer } of this.state.computers) computer.setNetwork(hasNetwork);
  }

  private async create(saved: SavedComputer): Promise<PairedComputer> {
    const computerKey = fromBase64Url(saved.id);
    if (!computerKey || !this.device) throw new Error('Damaged computer');
    const computer = new Computer({
      addresses: saved.addresses,
      computerKey,
      device: this.device,
      name: saved.name,
      vault: await this.options.openVault(saved.id),
      tools: this.options.tools,
      appVersion: this.options.appVersion,
      onRevoked: () => {
        this.options.onRevoked(computer.getState().name);
        void this.forget(saved.id);
      },
    });
    computer.setForeground(this.isForeground, this.isKeptAlive);
    computer.setNetwork(this.hasNetwork);
    return { ...saved, computer };
  }

  private async save(): Promise<void> {
    const { computers, selectedId, lastSessions, settings } = this.state;
    const saved = computers.map(({ id, addresses, computer }): SavedComputer => ({ id, addresses, name: computer.getState().name }));
    await this.vault?.set('computers', { computers: saved, selectedId, lastSessions, settings }).catch(() => undefined);
  }

  private update(change: Partial<PairedState>): void {
    this.state = { ...this.state, ...change };
    for (const listener of [...this.listeners]) listener();
  }
}
