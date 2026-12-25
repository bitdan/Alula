import { concatBytes } from './bytes';

const LAST = 0;
const MORE = 1;
/** A Noise message holds 65535 bytes, 16 of them the tag, and ours start with a flag. */
export const MAX_SEGMENT_CONTENT = 65535 - 16 - 1;
export const APP_MESSAGE_LIMIT = 1024 * 1024;
export const COMPUTER_MESSAGE_LIMIT = 4 * 1024 * 1024;

export class MessageTooLongError extends Error {}

export function splitMessage(message: unknown, limit: number, contentSize = MAX_SEGMENT_CONTENT): Uint8Array[] {
  const bytes = new TextEncoder().encode(JSON.stringify(message));
  if (bytes.length > limit) throw new MessageTooLongError(`${bytes.length} bytes`);
  const segments: Uint8Array[] = [];
  for (let offset = 0; offset < bytes.length; offset += contentSize) {
    const end = Math.min(offset + contentSize, bytes.length);
    segments.push(concatBytes(Uint8Array.of(end < bytes.length ? MORE : LAST), bytes.subarray(offset, end)));
  }
  return segments;
}

/** Puts segments together again. Throws on anything the protocol says to disconnect for. */
export class MessageJoiner {
  private parts: Uint8Array[] = [];
  private length = 0;

  constructor(private readonly limit: number) {}

  /** Returns the message once it is complete. */
  add(segment: Uint8Array): { message: unknown } | null {
    const flag = segment[0];
    const content = segment.subarray(1);
    if (flag !== LAST && flag !== MORE) throw new Error('Unknown segment flag');
    if (flag === MORE && content.length === 0) throw new Error('Empty segment');
    this.length += content.length;
    if (this.length > this.limit) throw new MessageTooLongError(`${this.length} bytes`);
    this.parts.push(content);
    if (flag === MORE) return null;
    const bytes = concatBytes(...this.parts);
    this.parts = [];
    this.length = 0;
    return { message: JSON.parse(new TextDecoder('utf-8', { fatal: true }).decode(bytes)) as unknown };
  }
}
