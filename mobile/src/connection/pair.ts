import { decodeAccess } from '../protocol/decode';
import type { KeyPair } from '../protocol/noise';
import type { PairingLink } from '../protocol/pairing';
import type { Access, ComputerMessage, ErrorCode } from '../protocol/types';
import { raceChannels, type Channel, type ConnectionTools } from './channel';

export type PairResult = { ok: true; access: Access; channel: Channel } | { ok: false; reason: ErrorCode | 'unreachable' };

const ANSWER_TIMEOUT_MS = 10000;
/** An answer that got lost may be asked for again: the computer then answers without the secret. */
const ATTEMPTS = 2;

/** Connects to the addresses of a pairing link the user has confirmed. */
export async function pairWith(
  link: PairingLink,
  device: KeyPair,
  about: { name: string; platform: 'android' | 'ios' },
  tools: ConnectionTools,
): Promise<PairResult> {
  const id = tools.createId();
  for (let attempt = 1; attempt <= ATTEMPTS; attempt += 1) {
    let channel: Channel;
    try {
      channel = await raceChannels(link.addresses, link.publicKey, device, tools).result;
    } catch {
      return { ok: false, reason: 'unreachable' };
    }
    const answer = await ask(channel, { t: 'req', id, op: 'pair', args: { secret: link.secret, ...about } });
    if (answer?.ok) {
      const access = typeof answer.data === 'object' && answer.data !== null && 'access' in answer.data ? answer.data.access : null;
      return { ok: true, access: decodeAccess(access), channel };
    }
    channel.close();
    if (answer) return { ok: false, reason: answer.error.code };
  }
  return { ok: false, reason: 'unreachable' };
}

function ask(channel: Channel, request: { t: 'req'; id: string; op: string; args: object }): Promise<Extract<ComputerMessage, { type: 'response' }> | null> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve(null), ANSWER_TIMEOUT_MS);
    channel.listen({
      onMessage: (message) => {
        if (message.type !== 'response' || message.id !== request.id) return;
        clearTimeout(timer);
        resolve(message);
      },
      onActivity: () => undefined,
      onClose: () => {
        clearTimeout(timer);
        resolve(null);
      },
    });
    channel.send(request);
  });
}
