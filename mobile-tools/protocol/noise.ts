import { chacha20poly1305 } from '@noble/ciphers/chacha.js';
import { x25519 } from '@noble/curves/ed25519.js';
import { hmac } from '@noble/hashes/hmac.js';
import { sha256 } from '@noble/hashes/sha2.js';

import { concatBytes } from './bytes';

/**
 * Noise_IK_25519_ChaChaPoly_SHA256, written from the Noise specification on top of audited
 * primitives. Checked byte for byte against protocol/examples/noise.json.
 */
const PROTOCOL_NAME = ascii('Noise_IK_25519_ChaChaPoly_SHA256');
const PROLOGUE = ascii('alula-remote/1');
const KEY_LENGTH = 32;
const TAG_LENGTH = 16;
const EMPTY = new Uint8Array(0);

export type KeyPair = { privateKey: Uint8Array; publicKey: Uint8Array };

export type Transport = { sending: CipherState; receiving: CipherState; handshakeHash: Uint8Array };

/** `privateKey` must be 32 bytes from the system's secure random source. */
export function keyPairFrom(privateKey: Uint8Array): KeyPair {
  if (privateKey.length !== KEY_LENGTH) throw new Error('A private key has 32 bytes');
  return { privateKey, publicKey: x25519.getPublicKey(privateKey) };
}

/** One direction of an encrypted connection. Every call uses up a nonce, also a failed one. */
export class CipherState {
  private counter = 0;

  constructor(private readonly key: Uint8Array) {}

  encrypt(plaintext: Uint8Array, associated: Uint8Array = EMPTY): Uint8Array {
    return chacha20poly1305(this.key, this.nextNonce(), associated).encrypt(plaintext);
  }

  /** Throws when the message was tampered with or is out of order. */
  decrypt(ciphertext: Uint8Array, associated: Uint8Array = EMPTY): Uint8Array {
    return chacha20poly1305(this.key, this.nextNonce(), associated).decrypt(ciphertext);
  }

  private nextNonce(): Uint8Array {
    if (this.counter >= Number.MAX_SAFE_INTEGER) throw new Error('Nonces are used up');
    const nonce = new Uint8Array(12);
    const view = new DataView(nonce.buffer);
    view.setUint32(4, this.counter % 0x100000000, true);
    view.setUint32(8, Math.floor(this.counter / 0x100000000), true);
    this.counter += 1;
    return nonce;
  }
}

class SymmetricState {
  hash: Uint8Array = PROTOCOL_NAME;
  private chainingKey: Uint8Array = PROTOCOL_NAME;
  private cipher: CipherState | null = null;

  mixHash(data: Uint8Array): void {
    this.hash = sha256(concatBytes(this.hash, data));
  }

  mixKey(input: Uint8Array): void {
    const [chainingKey, key] = deriveTwo(this.chainingKey, input);
    this.chainingKey = chainingKey;
    this.cipher = new CipherState(key);
  }

  encryptAndHash(plaintext: Uint8Array): Uint8Array {
    if (!this.cipher) throw new Error('No key yet');
    const ciphertext = this.cipher.encrypt(plaintext, this.hash);
    this.mixHash(ciphertext);
    return ciphertext;
  }

  decryptAndHash(ciphertext: Uint8Array): Uint8Array {
    if (!this.cipher) throw new Error('No key yet');
    const plaintext = this.cipher.decrypt(ciphertext, this.hash);
    this.mixHash(ciphertext);
    return plaintext;
  }

  split(): [CipherState, CipherState] {
    const [first, second] = deriveTwo(this.chainingKey, EMPTY);
    return [new CipherState(first), new CipherState(second)];
  }
}

function start(responderPublicKey: Uint8Array): SymmetricState {
  const state = new SymmetricState();
  state.mixHash(PROLOGUE);
  state.mixHash(responderPublicKey);
  return state;
}

/** The app's side. Call `finish` with the computer's answer. */
export function initiate(
  local: KeyPair,
  ephemeral: KeyPair,
  remotePublicKey: Uint8Array,
): { message: Uint8Array; finish: (answer: Uint8Array) => Transport } {
  const state = start(remotePublicKey);
  state.mixHash(ephemeral.publicKey);
  state.mixKey(x25519.getSharedSecret(ephemeral.privateKey, remotePublicKey));
  const encryptedStatic = state.encryptAndHash(local.publicKey);
  state.mixKey(x25519.getSharedSecret(local.privateKey, remotePublicKey));
  const message = concatBytes(ephemeral.publicKey, encryptedStatic, state.encryptAndHash(EMPTY));

  const finish = (answer: Uint8Array): Transport => {
    if (answer.length !== KEY_LENGTH + TAG_LENGTH) throw new Error('Unexpected handshake length');
    const remoteEphemeral = answer.subarray(0, KEY_LENGTH);
    state.mixHash(remoteEphemeral);
    state.mixKey(x25519.getSharedSecret(ephemeral.privateKey, remoteEphemeral));
    state.mixKey(x25519.getSharedSecret(local.privateKey, remoteEphemeral));
    state.decryptAndHash(answer.subarray(KEY_LENGTH));
    const [sending, receiving] = state.split();
    return { sending, receiving, handshakeHash: state.hash };
  };
  return { message, finish };
}

/** The computer's side. The app never needs it; the fake computer and the tests do. */
export function respond(
  local: KeyPair,
  ephemeral: KeyPair,
  message: Uint8Array,
): { answer: Uint8Array; remotePublicKey: Uint8Array; transport: Transport } {
  if (message.length !== 2 * KEY_LENGTH + 2 * TAG_LENGTH) throw new Error('Unexpected handshake length');
  const state = start(local.publicKey);
  const remoteEphemeral = message.subarray(0, KEY_LENGTH);
  state.mixHash(remoteEphemeral);
  state.mixKey(x25519.getSharedSecret(local.privateKey, remoteEphemeral));
  const remotePublicKey = state.decryptAndHash(message.subarray(KEY_LENGTH, 2 * KEY_LENGTH + TAG_LENGTH));
  state.mixKey(x25519.getSharedSecret(local.privateKey, remotePublicKey));
  state.decryptAndHash(message.subarray(2 * KEY_LENGTH + TAG_LENGTH));

  state.mixHash(ephemeral.publicKey);
  state.mixKey(x25519.getSharedSecret(ephemeral.privateKey, remoteEphemeral));
  state.mixKey(x25519.getSharedSecret(ephemeral.privateKey, remotePublicKey));
  const answer = concatBytes(ephemeral.publicKey, state.encryptAndHash(EMPTY));
  const [receiving, sending] = state.split();
  return { answer, remotePublicKey, transport: { sending, receiving, handshakeHash: state.hash } };
}

function deriveTwo(chainingKey: Uint8Array, input: Uint8Array): [Uint8Array, Uint8Array] {
  const secret = hmac(sha256, chainingKey, input);
  const first = hmac(sha256, secret, Uint8Array.of(1));
  const second = hmac(sha256, secret, concatBytes(first, Uint8Array.of(2)));
  return [first, second];
}

function ascii(text: string): Uint8Array {
  return Uint8Array.from(text, (character) => character.charCodeAt(0));
}
