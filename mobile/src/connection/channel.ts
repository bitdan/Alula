import { decodeMessage } from '../protocol/decode';
import { APP_MESSAGE_LIMIT, COMPUTER_MESSAGE_LIMIT, MessageJoiner, splitMessage } from '../protocol/framing';
import { initiate, keyPairFrom, type KeyPair, type Transport } from '../protocol/noise';
import type { ComputerMessage } from '../protocol/types';

/** The part of a WebSocket this app uses. `null` data stands for a text message. */
export type Socket = { send: (data: Uint8Array) => void; close: () => void };

export type SocketEvents = { onOpen: () => void; onData: (data: Uint8Array | null) => void; onClose: () => void };

export type OpenSocket = (url: string, events: SocketEvents) => Socket;

export type ConnectionTools = {
  openSocket: OpenSocket;
  /** Must come from the system's secure random source. */
  randomBytes: (length: number) => Uint8Array;
  createId: () => string;
  /** Runs once after `delay` and returns how to call it off. Must also work while the app is in the background. */
  after: (delay: number, run: () => void) => () => void;
};

/** Covers opening the socket and the handshake. The computer gives up after 10 seconds. */
const HANDSHAKE_TIMEOUT_MS = 8000;

type ChannelEvents = { onMessage: (message: ComputerMessage) => void; onActivity: () => void; onClose: () => void };

/** One encrypted connection. Once closed it stays closed. */
export class Channel {
  private readonly joiner = new MessageJoiner(COMPUTER_MESSAGE_LIMIT);
  private events: ChannelEvents | null = null;
  private closed = false;

  constructor(
    private readonly socket: Socket,
    private readonly transport: Transport,
  ) {}

  get isClosed(): boolean {
    return this.closed;
  }

  listen(events: ChannelEvents): void {
    this.events = events;
  }

  /** Throws MessageTooLongError before anything is sent. */
  send(message: unknown): void {
    const segments = splitMessage(message, APP_MESSAGE_LIMIT);
    if (this.closed) return;
    for (const segment of segments) this.socket.send(this.transport.sending.encrypt(segment));
  }

  receive(data: Uint8Array | null): void {
    if (this.closed) return;
    let decoded: ComputerMessage | null = null;
    try {
      if (!data) throw new Error('Text message');
      const joined = this.joiner.add(this.transport.receiving.decrypt(data));
      if (joined) decoded = decodeMessage(joined.message);
    } catch {
      this.close();
      return;
    }
    this.events?.onActivity();
    if (decoded) this.events?.onMessage(decoded);
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.socket.close();
    this.events?.onClose();
  }
}

type Attempt = { result: Promise<Channel>; cancel: () => void };

function openChannel(address: string, computerKey: Uint8Array, device: KeyPair, tools: ConnectionTools): Attempt {
  let cancel = () => {};
  const result = new Promise<Channel>((resolve, reject) => {
    let channel: Channel | null = null;
    let finish: ((answer: Uint8Array) => Transport) | null = null;
    const fail = (reason: string) => {
      stopTimer();
      if (channel) channel.close();
      else {
        socket.close();
        reject(new Error(`${address}: ${reason}`));
      }
    };
    const stopTimer = tools.after(HANDSHAKE_TIMEOUT_MS, () => fail('timed out'));
    const socket = tools.openSocket(`ws://${address}/v1`, {
      onOpen: () => {
        const handshake = initiate(device, keyPairFrom(tools.randomBytes(32)), computerKey);
        finish = handshake.finish;
        socket.send(handshake.message);
      },
      onData: (data) => {
        if (channel) {
          channel.receive(data);
          return;
        }
        try {
          if (!data || !finish) throw new Error('Unexpected data');
          channel = new Channel(socket, finish(data));
        } catch {
          fail('handshake failed');
          return;
        }
        stopTimer();
        resolve(channel);
      },
      onClose: () => fail('closed'),
    });
    cancel = () => fail('cancelled');
  });
  return { result, cancel: () => cancel() };
}

/** Tries every address at once and keeps the first that proves to be the computer. */
export function raceChannels(
  addresses: readonly string[],
  computerKey: Uint8Array,
  device: KeyPair,
  tools: ConnectionTools,
): Attempt {
  const attempts = addresses.map((address) => openChannel(address, computerKey, device, tools));
  const result = new Promise<Channel>((resolve, reject) => {
    let failures = 0;
    attempts.forEach((attempt) => {
      attempt.result.then(
        (channel) => {
          resolve(channel);
          attempts.filter((other) => other !== attempt).forEach((other) => other.cancel());
        },
        () => {
          failures += 1;
          if (failures === attempts.length) reject(new Error('No address answered'));
        },
      );
    });
  });
  return { result, cancel: () => attempts.forEach((attempt) => attempt.cancel()) };
}
