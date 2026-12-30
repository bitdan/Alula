import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { constants, zstdCompressSync, zstdDecompressSync } from 'node:zlib'

const cwd = fileURLToPath(new URL('.', import.meta.url))
const path = new URL('examples/stream.json', import.meta.url)
const check = process.argv.includes('--check')
const samples = check ? JSON.parse(readFileSync(path, 'utf8')) : []
for (const flags of [1, 2, 3]) {
  const text = '追加🌙'.repeat(flags === 1 ? 1 : 110)
  const append = [{ id: 'e1', base: 127, rev: 128, text }]
  const data = { session: 's1', gen: 'g1', rev: 16384, reset: false, entries: [], append }
  const expected = { t: 'event', event: 'entries', data }
  const proto = execFileSync('protoc', ['--encode=alula.v2.TextAppend', 'stream.proto'], {
    cwd, input: 'session:"s1" gen:"g1" rev:16384 id:"e1" base:127 entry_rev:128 text:' + JSON.stringify(text)
  })
  const raw = flags === 2 ? Buffer.from(JSON.stringify(expected)) : proto
  if (!check) {
    const body = flags === 1 ? raw : zstdCompressSync(raw, { params: { [constants.ZSTD_c_compressionLevel]: 1 } })
    samples.push({ frame: Buffer.concat([Buffer.from([255, flags]), body]).toString('hex'), expected })
  }
  const sample = samples[flags - 1]
  const frame = Buffer.from(sample.frame, 'hex')
  assert.deepEqual(sample.expected, expected)
  assert.deepEqual([...frame.subarray(0, 2)], [255, flags])
  const body = frame.subarray(2)
  assert.deepEqual(flags === 1 ? body : zstdDecompressSync(body), raw)
  console.log({ flags, json: Buffer.byteLength(JSON.stringify(expected)), raw: raw.length, frame: frame.length })
}
assert.equal(samples.length, 3)
if (!check) writeFileSync(path, JSON.stringify(samples, null, 2) + '\n')
