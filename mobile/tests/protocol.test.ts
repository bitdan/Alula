import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

import { fromBase64Url, toBase64Url } from '../src/protocol/bytes';
import { decodeEntries, decodeEntry, decodeHello, decodeMessage, decodeStartOptions } from '../src/protocol/decode';
import { APP_MESSAGE_LIMIT, MAX_SEGMENT_CONTENT, MessageJoiner, splitMessage } from '../src/protocol/framing';
import { initiate, keyPairFrom, respond } from '../src/protocol/noise';
import { isAddress, parsePairingLink } from '../src/protocol/pairing';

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

describe('pairing link', () => {
  const key = toBase64Url(new Uint8Array(32).fill(200));
  const secret = 'AAECAwQFBgcICQoLDA0ODw';

  it('reads addresses, IPv6 and escapes', () => {
    const addresses = encodeURIComponent('192.168.1.5:27866,[fd7a::1]:27866');
    expect(parsePairingLink(` alula://pair?v=1&k=${key}&s=${secret}&a=${addresses}&new=1\n`)).toEqual({
      publicKey: new Uint8Array(32).fill(200),
      secret,
      addresses: ['192.168.1.5:27866', '[fd7a::1]:27866'],
    });
  });

  it('tells apart other codes, newer versions and damage', () => {
    expect(parsePairingLink('https://example.com')).toBe('not_a_link');
    expect(parsePairingLink(`alula://pair?v=2&k=${key}`)).toBe('newer_version');
    expect(parsePairingLink(`alula://pair?v=1&k=${key.slice(1)}&s=${secret}&a=a:1`)).toBe('damaged');
    expect(parsePairingLink(`alula://pair?v=1&k=${key}&s=${secret}&a=${Array(9).fill('a:1').join()}`)).toBe('damaged');
    expect(parsePairingLink(`alula://pair?v=1&k=${key}&s=${secret}&a=%E0%A4%A`)).toBe('damaged');
  });

  it('accepts only host and port', () => {
    expect(['pc.local:1', '10.0.0.1:65535', '[::1]:27866'].every(isAddress)).toBe(true);
    expect(['10.0.0.1', 'a@b:1', 'a/b:1', 'a:0', 'a:70000', '::1:5', 'a:1/x', ''].some(isAddress)).toBe(false);
  });

  it('round-trips base64url', () => {
    for (let length = 0; length < 40; length += 1) {
      const bytes = Uint8Array.from({ length }, (_, index) => (index * 97 + length) % 256);
      expect(toBase64Url(bytes)).toBe(Buffer.from(bytes).toString('base64url'));
      expect(fromBase64Url(toBase64Url(bytes))).toEqual(bytes);
    }
    expect(fromBase64Url('A')).toBeNull();
    expect(fromBase64Url('AB')).toBeNull();
  });
});

describe('example messages', () => {
  type Example = { name: string; from: 'app' | 'computer'; message: { t: string; data?: unknown; ok?: boolean; error?: { code: string } } };
  const examples = ['connect', 'conversation', 'actions', 'cards'].flatMap((file) => read(file) as Example[]);
  const find = (name: string) => {
    const example = examples.find((candidate) => candidate.name === name);
    if (!example) throw new Error(`No example ${name}`);
    return example.message;
  };

  it.each(examples.filter((example) => example.from === 'computer').map((example) => [example.name, example.message] as const))(
    'understands: %s',
    (_, message) => {
      const decoded = decodeMessage(message);
      expect(decoded.type).not.toBe('unknown');
      if (decoded.type === 'response' && !decoded.ok) expect(decoded.error.code).toBe(message.error?.code);
    },
  );

  it('reads hello, entries and versions in full', () => {
    const hello = decodeHello(find('打招呼的答复').data);
    expect(hello).toMatchObject({ epoch: 'b1f0', access: 'operate', computer: { name: 'WORK-PC' } });
    expect(hello.sessions[0]).toMatchObject({ id: 's7', state: 'running', canSteer: true, held: false, branch: 'fix/login' });
    expect(hello.sessions[0]?.queue).toEqual([{ text: '跑一下测试', sent: 'req-queued', cut: null }]);
    const opened = decodeEntries(find('没有缓存，整段重来').data);
    expect(opened).toMatchObject({ gen: 'g3', rev: 110, reset: true, more: true });
    expect(opened.entries.at(-1)).toMatchObject({ took: 42000, tokens: { input: 18200, output: 640 } });
    expect(decodeMessage(find('没有共同的版本'))).toMatchObject({ error: { code: 'unsupported_version', min: 2, max: 3 } });
  });

  it('reads every card and gives unknown ones no buttons', () => {
    const cardOf = (name: string) => {
      const decoded = decodeMessage(find(name));
      return decoded.type === 'sessions' ? decoded.changed[0]?.cards[0] : undefined;
    };
    expect(cardOf('运行命令')).toMatchObject({ kind: 'command', remember: 'always', decisions: ['allow', 'allow_remember', 'deny'] });
    expect(cardOf('改文件')).toMatchObject({ kind: 'files', files: [{ change: 'update', cut: null }, { change: 'add', cut: 90210 }] });
    expect(cardOf('额外权限')).toMatchObject({ kind: 'permissions', permissions: [{ kind: 'network', path: null }, { path: 'C:/temp' }] });
    expect(cardOf('别的工具')).toMatchObject({ kind: 'tool', name: 'WebFetch' });
    expect(cardOf('交给 Codex')).toMatchObject({ kind: 'delegation', worktree: true });
    expect(cardOf('运行准备命令')).toEqual({
      id: 'c21',
      kind: 'setup',
      command: 'npm ci && npm run build',
      folder: '.',
      repo: 'F:/project/Winc',
      env: ['CI=1'],
      decisions: ['allow', 'deny'],
      remember: null,
    });
    expect(cardOf('计划')).toMatchObject({ kind: 'plan' });
    expect(cardOf('提问')).toMatchObject({ kind: 'question', questions: [{ multi: true, other: true }] });
    expect(cardOf('放不下，只能在电脑上答')).toEqual({ id: 'c19', kind: 'computer', text: '内容太长，请到电脑上处理' });
    expect(cardOf('不认识的卡片，不给按钮')).toEqual({ id: 'c20', kind: 'computer', text: '' });
  });

  it('reads how to get an agent that is missing', () => {
    const { agents } = decodeStartOptions({ agents: [{ id: 'codex', missing: true, help: 'npm i -g codex' }, { id: 'claude', missing: true }, { id: 'x', help: 1 }] });
    expect(agents.map(({ help }) => help)).toEqual(['npm i -g codex', '', '']);
  });

  it('downgrades what it does not know and never throws', () => {
    expect(decodeEntry({ kind: 'hologram', text: 'x' })).toMatchObject({ kind: 'note', text: 'x' });
    expect(decodeMessage({ t: 'res', id: '1', ok: false, error: { code: 'new_code' } })).toMatchObject({ error: { code: 'failed' } });
    expect(decodeMessage({ t: 'event', event: 'access', data: { access: 'root' } })).toEqual({ type: 'access', access: 'read' });
    for (const value of [null, 1, 'x', [], { t: 'event', event: 'new' }]) expect(decodeMessage(value)).toEqual({ type: 'unknown' });
    expect(() => decodeMessage({ t: 'event', event: 'sessions', data: { changed: [null, { cards: [3] }] } })).not.toThrow();
  });
});
