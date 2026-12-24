import type { ErrorCode } from '../protocol/types';
import type { LocalImage } from './images';

export type OutgoingMessage = {
  /** Also the request's id: the same on every resend, so the computer carries it out once. */
  id: string;
  sessionKey: string;
  text: string;
  /** Absent in what an earlier version saved. */
  images?: readonly LocalImage[];
  when: 'queue' | 'now';
  createdAt: number;
  state:
    /** Never left this device, so it may be sent at any time. Its images may be on their way. */
    | 'waiting'
    /** Left this device, no answer yet. */
    | 'sent'
    /** The computer has it. Shown until the same message appears in the conversation or the queue. */
    | 'delivered'
    | 'failed'
    /** Left this device, and the computer has restarted since: nobody knows whether it was carried out. */
    | 'unsure';
  /** The computer's `epoch` when the message, or all of its images, left this device. */
  epoch: string | null;
  failure: ErrorCode | 'session_gone' | 'too_long' | 'image_refused' | 'image_lost' | null;
};

/** The computer remembers results for at least this long. */
const RESULT_KEPT_MS = 24 * 60 * 60 * 1000;

/** What a new connection means for messages without an answer. */
export function afterReconnect(messages: readonly OutgoingMessage[], epoch: string, now: number): readonly OutgoingMessage[] {
  return messages.map((message) => {
    if (message.state !== 'sent') return message;
    const canResend = message.epoch === epoch && now - message.createdAt < RESULT_KEPT_MS;
    return { ...message, state: canResend ? 'waiting' : 'unsure' };
  });
}

/**
 * The next message to send. Within a session the order is kept: nothing overtakes a message whose
 * images are on their way, or wait for those of another one. Other sessions do not wait.
 */
export function nextToSend(messages: readonly OutgoingMessage[], uploading: string | null, epoch: string): OutgoingMessage | undefined {
  const blocked = new Set<string>();
  return messages.find((message) => {
    if (message.state !== 'waiting' || blocked.has(message.sessionKey)) return false;
    if (message.id !== uploading && (uploading === null || !needsUpload(message, epoch))) return true;
    blocked.add(message.sessionKey);
    return false;
  });
}

/**
 * Not when it left before in the same run of the computer: that has its images, or has even carried
 * it out. Another run may be of a version that would drop the images without a word.
 */
export function needsUpload(message: OutgoingMessage, epoch: string): boolean {
  return message.epoch !== epoch && (message.images?.length ?? 0) > 0;
}

/** Messages that no longer need showing, because the computer's own copy is there. */
export function withoutConfirmed(
  messages: readonly OutgoingMessage[],
  confirmed: ReadonlySet<string>,
): readonly OutgoingMessage[] {
  return messages.some((message) => confirmed.has(message.id)) ? messages.filter((message) => !confirmed.has(message.id)) : messages;
}

export function changeMessage(
  messages: readonly OutgoingMessage[],
  id: string,
  change: Partial<OutgoingMessage>,
): readonly OutgoingMessage[] {
  return messages.map((message) => (message.id === id ? { ...message, ...change } : message));
}
