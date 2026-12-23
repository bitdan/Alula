import { decodeHello } from '../protocol/decode';
import type { KeyPair } from '../protocol/noise';
import type { ComputerMessage, Hello, RemoteError } from '../protocol/types';
import { raceChannels, type Channel, type ConnectionTools } from './channel';

export const PROTOCOL_VERSION = 1;

export type LinkStatus =
  | 'connecting'
  | 'online'
  /** The connection broke a moment ago. */
  | 'reconnecting'
  /** This device has no network. */
  | 'no_network'
  /** There is a network, but no address of the computer answers. */
  | 'unreachable'
  /** The computer said goodbye: Alula was closed, or remote control was switched off. */
  | 'quit'
  | 'disabled'
  /** Final until the user or a return to the foreground tries again. */
  | 'replaced'
  | 'revoked'
  | 'update_app'
  | 'update_computer';

export type Reply = { ok: true; data: unknown } | { ok: false; error: RemoteError };

/** The connection ended before the answer came. The request may or may not have been carried out. */
export class ConnectionLostError extends Error {}

export type LinkOptions = {
  addresses: readonly string[];
  computerKey: Uint8Array;
  device: KeyPair;
  tools: ConnectionTools;
  appVersion: string;
  onOnline: (hello: Hello) => void;
  onMessage: (message: ComputerMessage) => void;
  onStatus: (status: LinkStatus) => void;
};

const RETRY_DELAYS_MS = [500, 1000, 2000, 4000, 8000];
const FAILURES_UNTIL_UNREACHABLE = 3;
const PING_INTERVAL_MS = 15000;
const PING_TIMEOUT_MS = 5000;
/** Relayed connections were seen to take 1.5 s for an answer. */
const FOREGROUND_PING_TIMEOUT_MS = 5000;
/** In the background the device sleeps most of the time, and being woken costs battery. */
const BACKGROUND_PING_INTERVAL_MS = 300000;
const BACKGROUND_PING_TIMEOUT_MS = 30000;
const BACKGROUND_RETRY_DELAYS_MS = [...RETRY_DELAYS_MS, 30000, 60000, 300000];
/** A connection that broke sooner than this counts as a failure, so it cannot cause a tight loop. */
const STABLE_AFTER_MS = 5000;

/** Keeps one computer connected for as long as it is started. */
export class Link {
  private status: LinkStatus = 'connecting';
  private channel: Channel | null = null;
  private attempt: { cancel: () => void } | null = null;
  private waiting = new Map<string, { resolve: (reply: Reply) => void; reject: (error: Error) => void }>();
  private stopRetryTimer: (() => void) | undefined;
  private stopPingTimer: (() => void) | undefined;
  private pingDeadline: { stop: () => void; timeout: number } | null = null;
  private failures = 0;
  private onlineSince = 0;
  private isStarted = false;
  private isForeground = true;
  /** Stays connected in the background. */
  private isKeptAlive = false;
  private hasNetwork = true;
  /** Would be connecting or waiting to, if the app were not asleep. */
  private isPaused = false;

  constructor(private readonly options: LinkOptions) {}

  /** `channel` is a connection that pairing already opened. */
  start(channel?: Channel): void {
    if (this.isStarted) return;
    this.isStarted = true;
    if (channel && !channel.isClosed) this.greet(channel);
    else this.connect();
  }

  stop(): void {
    this.isStarted = false;
    this.disconnect();
  }

  retryNow(): void {
    if (!this.isStarted || this.status === 'online' || this.status === 'revoked') return;
    this.failures = 0;
    this.disconnect();
    this.connect();
  }

  /**
   * `keepAlive`: the system lets the app go on in the background, so the connection is kept up.
   * Without it nothing is tried again until the app is back: nobody would see the result.
   */
  setForeground(isForeground: boolean, keepAlive = false): void {
    const isKeptAlive = !isForeground && keepAlive;
    if (this.isForeground === isForeground && this.isKeptAlive === isKeptAlive) return;
    this.isForeground = isForeground;
    this.isKeptAlive = isKeptAlive;
    this.stopPingTimer?.();
    if (!isForeground) {
      this.clearPingDeadline();
      // Tells the computer at once: it would soon give up on a device that has gone quiet.
      if (!isKeptAlive) this.pauseRetrying();
      else if (this.status === 'online') this.ping(BACKGROUND_PING_TIMEOUT_MS);
      else if (this.isPaused && this.isRetrying()) this.connect();
      return;
    }
    if (this.status === 'online') this.ping(FOREGROUND_PING_TIMEOUT_MS);
    else this.retryNow();
  }

  setNetwork(hasNetwork: boolean): void {
    this.hasNetwork = hasNetwork;
    if (!this.isStarted) return;
    if (this.status === 'online') this.ping(FOREGROUND_PING_TIMEOUT_MS);
    else if (hasNetwork && !this.isAsleep()) this.retryNow();
    else if (this.isRetrying()) this.setStatus('no_network');
  }

  /** Rejects with ConnectionLostError when there is no answer. Throws MessageTooLongError at once. */
  request(op: string, args: object, id = this.options.tools.createId()): Promise<Reply> {
    const channel = this.channel;
    if (!channel || channel.isClosed) return Promise.reject(new ConnectionLostError(op));
    return new Promise((resolve, reject) => {
      this.waiting.set(id, { resolve, reject });
      try {
        channel.send({ t: 'req', id, op, args });
      } catch (error) {
        this.waiting.delete(id);
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  /** In the background, and not allowed to go on there. */
  private isAsleep(): boolean {
    return !this.isForeground && !this.isKeptAlive;
  }

  private pauseRetrying(): void {
    if (!this.isStarted || this.status === 'online' || !this.isRetrying()) return;
    this.disconnect();
    this.isPaused = true;
  }

  private isRetrying(): boolean {
    return !['online', 'replaced', 'revoked', 'update_app', 'update_computer'].includes(this.status);
  }

  private connect(): void {
    this.stopRetryTimer?.();
    this.isPaused = this.isAsleep();
    if (this.isPaused) return;
    const { addresses, computerKey, device, tools } = this.options;
    const attempt = raceChannels(addresses, computerKey, device, tools);
    this.attempt = attempt;
    attempt.result.then(
      (channel) => {
        if (this.attempt !== attempt) channel.close();
        else {
          this.attempt = null;
          this.greet(channel);
        }
      },
      () => {
        if (this.attempt !== attempt) return;
        this.attempt = null;
        this.failed();
      },
    );
  }

  private greet(channel: Channel): void {
    this.channel = channel;
    channel.listen({
      onMessage: (message) => this.receive(message),
      onActivity: () => this.extendPingDeadline(),
      onClose: () => this.lost(channel),
    });
    this.startPingDeadline(PING_TIMEOUT_MS * 2);
    this.request('hello', { protocol: PROTOCOL_VERSION, app: this.options.appVersion }).then(
      (reply) => {
        if (this.channel !== channel) return;
        this.clearPingDeadline();
        if (!reply.ok) {
          this.refused(reply.error);
          return;
        }
        this.onlineSince = Date.now();
        if (this.isKeptAlive) this.ping(BACKGROUND_PING_TIMEOUT_MS);
        else this.schedulePing();
        this.options.onOnline(decodeHello(reply.data));
        this.setStatus('online');
      },
      () => undefined,
    );
  }

  private refused(error: RemoteError): void {
    if (error.code === 'not_paired') this.end('revoked');
    else if (error.code === 'unsupported_version') {
      this.end((error.min ?? 0) > PROTOCOL_VERSION ? 'update_app' : 'update_computer');
    } else this.channel?.close();
  }

  private receive(message: ComputerMessage): void {
    if (message.type === 'response') {
      const waiting = this.waiting.get(message.id);
      this.waiting.delete(message.id);
      waiting?.resolve(message.ok ? { ok: true, data: message.data } : { ok: false, error: message.error });
      return;
    }
    if (message.type === 'bye') {
      if (message.reason === 'revoked' || message.reason === 'replaced') this.end(message.reason);
      else {
        // The status is set first, so losing the connection does not turn it into "reconnecting".
        if (message.reason) this.setStatus(message.reason);
        this.channel?.close();
      }
      return;
    }
    this.options.onMessage(message);
  }

  private end(status: LinkStatus): void {
    this.disconnect();
    this.setStatus(status);
  }

  private lost(channel: Channel): void {
    if (this.channel !== channel) return;
    const wasStable = this.onlineSince > 0 && Date.now() - this.onlineSince >= STABLE_AFTER_MS;
    const saidGoodbye = this.status === 'quit' || this.status === 'disabled';
    this.disconnect();
    if (!this.isStarted) return;
    if (wasStable) this.failures = 0;
    if (wasStable && !saidGoodbye) {
      this.setStatus(this.hasNetwork ? 'reconnecting' : 'no_network');
      this.connect();
    } else this.failed();
  }

  private failed(): void {
    if (!this.isStarted) return;
    const delays = this.isKeptAlive ? BACKGROUND_RETRY_DELAYS_MS : RETRY_DELAYS_MS;
    const delay = delays[Math.min(this.failures, delays.length - 1)] ?? 0;
    this.failures += 1;
    if (this.status !== 'quit' && this.status !== 'disabled') {
      if (!this.hasNetwork) this.setStatus('no_network');
      else if (this.failures >= FAILURES_UNTIL_UNREACHABLE) this.setStatus('unreachable');
      else if (this.status === 'online') this.setStatus('reconnecting');
    }
    this.stopRetryTimer?.();
    this.isPaused = this.isAsleep();
    if (!this.isPaused) this.stopRetryTimer = this.options.tools.after(delay, () => this.connect());
  }

  /** Drops whatever is open or being opened, without deciding what happens next. */
  private disconnect(): void {
    this.stopRetryTimer?.();
    this.stopPingTimer?.();
    this.clearPingDeadline();
    const { attempt, channel, waiting } = this;
    this.attempt = null;
    this.channel = null;
    this.waiting = new Map();
    this.onlineSince = 0;
    attempt?.cancel();
    channel?.close();
    for (const { reject } of waiting.values()) reject(new ConnectionLostError());
  }

  private schedulePing(): void {
    this.stopPingTimer?.();
    const { after } = this.options.tools;
    if (this.isForeground) this.stopPingTimer = after(PING_INTERVAL_MS, () => this.ping(PING_TIMEOUT_MS));
    else if (this.isKeptAlive) this.stopPingTimer = after(BACKGROUND_PING_INTERVAL_MS, () => this.ping(BACKGROUND_PING_TIMEOUT_MS));
  }

  private ping(timeout: number): void {
    this.stopPingTimer?.();
    this.startPingDeadline(timeout);
    this.request('ping', this.isKeptAlive ? { background: true } : {}).then(
      () => {
        this.clearPingDeadline();
        this.schedulePing();
      },
      () => undefined,
    );
  }

  private startPingDeadline(timeout: number): void {
    this.clearPingDeadline();
    this.pingDeadline = { timeout, stop: this.options.tools.after(timeout, () => this.channel?.close()) };
  }

  /** Any data proves the connection alive: the answer may be queued behind a very long message. */
  private extendPingDeadline(): void {
    if (this.pingDeadline) this.startPingDeadline(this.pingDeadline.timeout);
  }

  private clearPingDeadline(): void {
    this.pingDeadline?.stop();
    this.pingDeadline = null;
  }

  private setStatus(status: LinkStatus): void {
    if (this.status === status) return;
    this.status = status;
    this.options.onStatus(status);
  }
}
