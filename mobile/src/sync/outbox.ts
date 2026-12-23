import type { ErrorCode } from '../protocol/types';

export type OutgoingMessage = {
  /** Also the request's id: the same on every resend, so the computer carries it out once. */
  id: string;
  sessionKey: string;
  text: string;
  when: 'queue' | 'now';
  createdAt: number;
  state:
    /** Never left this device, so it may be sent at any time. */
    | 'waiting'
    /** Left this device, no answer yet. */
    | 'sent'
    /** The computer has it. Shown until the same message appears in the conversation or the queue. */
    | 'delivered'
    | 'failed'
    /** Left this device, and the computer has restarted since: nobody knows whether it was carried out. */
    | 'unsure';
  /** The computer's `epoch` when the message left this device. */
  epoch: string | null;
  failure: ErrorCode | 'session_gone' | 'too_long' | null;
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
