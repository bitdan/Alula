import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { parseArgs } from 'node:util';

import { publicKey, signingKey } from '../../release/common/update-signing.mjs';
import allNotes from '../../mobile-android/release-notes.json';
import { checkTags, createManifest, notesFor, TAG_PREFIX } from './create';
import { openManifest } from './manifest';

/**
 * What .github/workflows/mobile-release.yml needs to know and to make:
 *   version [--tag <pushed tag>] [existing tags...]   checks the version, and prints it for GITHUB_OUTPUT
 *   notes                                             the text of the GitHub release
 *   public-key                                        belongs to WINC_UPDATE_PRIVATE_KEY
 *   manifest --apk <file> --url <url> --out <file>    signed with WINC_UPDATE_PRIVATE_KEY
 *   published --manifest <file> --key <public key>    verifies it, and prints its version code
 */
const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { tag: { type: 'string' }, apk: { type: 'string' }, url: { type: 'string' }, out: { type: 'string' }, manifest: { type: 'string' }, key: { type: 'string' } },
});
const [command, ...rest] = positionals;
const version = readFileSync(new URL('../../mobile-android/version.txt', import.meta.url), 'utf8').trim();

function required(name: 'apk' | 'url' | 'out' | 'manifest' | 'key'): string {
  const value = values[name];
  if (!value) throw new Error(`--${name} is missing`);
  return value;
}

switch (command) {
  case 'version': {
    const versionCode = checkTags(version, rest, values.tag);
    notesFor(version, allNotes);
    console.log(`version=${version}\nversion_code=${versionCode}\ntag=${TAG_PREFIX}${version}`);
    break;
  }
  case 'notes': {
    const { zh, en } = notesFor(version, allNotes);
    console.log(`${zh}\n\n${en}`);
    break;
  }
  case 'public-key':
    console.log(publicKey(signingKey()));
    break;
  case 'manifest': {
    const apk = readFileSync(required('apk'));
    const sha256 = createHash('sha256').update(apk).digest('hex');
    const notes = notesFor(version, allNotes);
    writeFileSync(required('out'), createManifest({ version, notes, url: required('url'), size: apk.length, sha256 }, signingKey()));
    break;
  }
  case 'published': {
    const release = openManifest(readFileSync(required('manifest'), 'utf8'), required('key'));
    if (!release) throw new Error('The manifest is not signed with this key');
    console.log(release.versionCode);
    break;
  }
  default:
    throw new Error(`Unknown command: ${command}`);
}
