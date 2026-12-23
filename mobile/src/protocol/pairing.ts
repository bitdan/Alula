import { fromBase64Url } from './bytes';

export type PairingLink = { publicKey: Uint8Array; secret: string; addresses: readonly string[] };

export type PairingLinkError = 'not_a_link' | 'newer_version' | 'damaged';

const MAX_ADDRESSES = 8;

/** Reads `alula://pair?v=1&k=…&s=…&a=…`. By hand, because React Native's URL support is partial. */
export function parsePairingLink(text: string): PairingLink | PairingLinkError {
  const query = /^alula:\/\/pair\/?\?(.+)$/i.exec(text.trim())?.[1];
  if (!query) return 'not_a_link';
  const values = new Map<string, string>();
  for (const pair of query.split('&')) {
    const equals = pair.indexOf('=');
    if (equals < 0) continue;
    try {
      values.set(pair.slice(0, equals), decodeURIComponent(pair.slice(equals + 1)));
    } catch {
      return 'damaged';
    }
  }
  if (values.get('v') !== '1') return values.has('v') ? 'newer_version' : 'damaged';
  const publicKey = fromBase64Url(values.get('k') ?? '');
  const secret = values.get('s') ?? '';
  const addresses = (values.get('a') ?? '').split(',').filter((address) => address !== '');
  const valid =
    publicKey?.length === 32 &&
    fromBase64Url(secret)?.length === 16 &&
    addresses.length > 0 &&
    addresses.length <= MAX_ADDRESSES &&
    addresses.every(isAddress);
  return valid ? { publicKey, secret, addresses } : 'damaged';
}

/** `host:port`, IPv6 in brackets. Nothing that could smuggle a path or user name into the URL. */
export function isAddress(address: string): boolean {
  const match = /^(\[[0-9a-f:.]+(?:%[0-9a-z_.-]+)?\]|[0-9a-z](?:[0-9a-z.-]*[0-9a-z])?):([1-9]\d{0,4})$/i.exec(address);
  return match !== null && Number(match[2]) <= 65535;
}
