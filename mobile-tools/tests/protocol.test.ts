import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { fromBase64Url, toBase64Url } from '../protocol/bytes';
import { APP_MESSAGE_LIMIT, MAX_SEGMENT_CONTENT, MessageJoiner, splitMessage } from '../protocol/framing';
import { initiate, keyPairFrom, respond } from '../protocol/noise';

const read = (name: string) => JSON.parse(readFileSync(new URL(`../../crates/alula-remote/protocol/examples/${name}.json`, import.meta.url), 'utf8'));
const hex = (text: string) => Uint8Array.from(Buffer.from(text, 'hex'));
const toHex = (bytes: Uint8Array) => Buffer.from(bytes).toString('hex');

describe('noise.json', () => {
  const vector = read('noise');
  const app = keyPairFrom(hex(vector.app.private));
  const computer = keyPairFrom(hex(vector.computer.private));

  it('reproduces keys, handshake and every segment', () => {
    expect(toHex(app.publicKey)).toBe(vector.app.public);
    expect(toHex(computer.publicKey)).toBe(vector.computer.public);
    const initiator = initiate(app, keyPairFrom(hex(vector.app.ephemeral_private)), computer.publicKey);
    expect(toHex(initiator.message)).toBe(vector.handshake[0]);
    const responder = respond(computer, keyPairFrom(hex(vector.computer.ephemeral_private)), initiator.message);
    expect(toHex(responder.answer)).toBe(vector.handshake[1]);
    expect(toHex(responder.remotePublicKey)).toBe(vector.app.public);
    const transport = initiator.finish(responder.answer);
    expect(toHex(transport.handshakeHash)).toBe(vector.handshake_hash);

    for (const { from, json, segments } of vector.messages) {
      const [sender, receiver] = from === 'app' ? [transport.sending, responder.transport.receiving] : [responder.transport.sending, transport.receiving];
      const joiner = new MessageJoiner(APP_MESSAGE_LIMIT);
      let bytes = new Uint8Array(0);
      let joined: ReturnType<MessageJoiner['add']> = null;
      for (const segment of segments as string[]) {
        const plain = receiver.decrypt(hex(segment));
        bytes = Uint8Array.from([...bytes, ...plain.subarray(1)]);
        expect(toHex(sender.encrypt(plain))).toBe(segment);
        joined = joiner.add(plain);
      }
      expect(new TextDecoder().decode(bytes)).toBe(json);
      expect(joined).toEqual({ message: JSON.parse(json) });
    }
  });

  it('rejects a changed, replayed or foreign message', () => {
    const initiator = initiate(app, keyPairFrom(hex(vector.app.ephemeral_private)), computer.publicKey);
    const { answer, transport } = respond(computer, keyPairFrom(hex(vector.computer.ephemeral_private)), initiator.message);
    const flipped = answer.slice();
    flipped[40] = (flipped[40] ?? 0) ^ 1;
    expect(() => initiate(app, keyPairFrom(hex(vector.app.ephemeral_private)), computer.publicKey).finish(flipped)).toThrow();
    const { receiving } = initiator.finish(answer);
    const sealed = transport.sending.encrypt(Uint8Array.of(0, 1));
    receiving.decrypt(sealed);
    expect(() => receiving.decrypt(sealed)).toThrow();
    const stranger = keyPairFrom(new Uint8Array(32).fill(9));
    expect(() => respond(stranger, app, initiator.message)).toThrow();
  });
});

describe('segments', () => {
  it('splits and joins across characters', () => {
    const message = { text: '分段😀'.repeat(40000) };
    const segments = splitMessage(message, APP_MESSAGE_LIMIT);
    expect(segments.length).toBeGreaterThan(1);
    expect(Math.max(...segments.map((segment) => segment.length))).toBe(MAX_SEGMENT_CONTENT + 1);
    const joiner = new MessageJoiner(APP_MESSAGE_LIMIT);
    expect(segments.map((segment) => joiner.add(segment)).at(-1)).toEqual({ message });
  });

  it('refuses what the protocol says to disconnect for', () => {
    const add = (...bytes: number[]) => () => new MessageJoiner(4).add(Uint8Array.from(bytes));
    expect(add(2, 0x7b)).toThrow();
    expect(add()).toThrow();
    expect(add(1)).toThrow();
    expect(add(0, 0x7b)).toThrow();
    expect(add(1, 1, 2, 3, 4, 5)).toThrow();
    expect(() => splitMessage('x'.repeat(APP_MESSAGE_LIMIT), APP_MESSAGE_LIMIT)).toThrow();
  });
});

describe('base64url', () => {
  it('round-trips', () => {
    for (let length = 0; length < 40; length += 1) {
      const bytes = Uint8Array.from({ length }, (_, index) => (index * 97 + length) % 256);
      expect(toBase64Url(bytes)).toBe(Buffer.from(bytes).toString('base64url'));
      expect(fromBase64Url(toBase64Url(bytes))).toEqual(bytes);
    }
    expect(fromBase64Url('A')).toBeNull();
    expect(fromBase64Url('AB')).toBeNull();
  });
});
