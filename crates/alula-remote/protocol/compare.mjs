// Compare uncompressed payload sizes for the same append event, excluding transport framing.
import { readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const examples = JSON.parse(readFileSync(new URL('examples/conversation.json', import.meta.url)));
const event = examples.find(({ message }) => message.data?.append?.length)?.message;
const { session, gen, rev, append: [change] } = event.data;

// MessagePack size for the subset of values used in this fixture, with unchanged map keys.
function packed(value) {
  if (typeof value === 'boolean') return 1;
  if (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0) {
    return value < 128 ? 1 : value < 256 ? 2 : value < 65536 ? 3 : value < 2 ** 32 ? 5 : 9;
  }
  if (typeof value === 'string') {
    const n = Buffer.byteLength(value);
    return n + (n < 32 ? 1 : n < 256 ? 2 : n < 65536 ? 3 : 5);
  }
  if (Array.isArray(value) && value.length < 16) return 1 + value.reduce((n, v) => n + packed(v), 0);
  if (value?.constructor === Object && Object.keys(value).length < 16) {
    return 1 + Object.entries(value).reduce((n, [k, v]) => n + packed(k) + packed(v), 0);
  }
  throw new Error('Unsupported fixture value');
}

const quote = JSON.stringify;
const cwd = fileURLToPath(new URL('.', import.meta.url));
for (const copies of [1, 16, 256]) {
  const text = change.text.repeat(copies);
  const sample = structuredClone(event);
  sample.data.append[0].text = text;
  const input = `t: "event" event: "entries" data {
    session: ${quote(session)} gen: ${quote(gen)} rev: ${rev}
    append { id: ${quote(change.id)} base: ${change.base} rev: ${change.rev} text: ${quote(text)} }
  }`;
  const encoded = execFileSync('protoc', ['--encode=sample.Event', 'append-sample.proto'], { cwd, input });
  console.log({ text: Buffer.byteLength(text), json: Buffer.byteLength(quote(sample)),
    messagePack: packed(sample), protobuf: encoded.length });
}
