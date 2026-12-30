import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { expect, it } from 'vitest';
import { FakeComputer } from '../fakeComputer/fakeComputer';
import { Phone, random } from './phone';

it('keeps all three clients in sync with the wire contract', () => {
  const generator = new URL('../../crates/alula-remote/protocol/generate.mjs', import.meta.url);
  execFileSync(process.execPath, [fileURLToPath(generator), '--check']);
});

it('pairs with a new code and refuses a different protocol', () => {
  const fake = new FakeComputer(random);
  expect(fake.pairingLink(['x'])).toMatch(/^alula:\/\/pair\?v=3&/);
  const phone = new Phone(fake);
  expect(phone.start().data?.protocol).toBe(3);
  const agreed = phone.ask('hello', { protocol: 3, capabilities: { eventBatch: 32 } });
  expect(agreed.data?.capabilities).toEqual({ eventBatch: 1 });
  for (const protocol of [1, 2, 4, '3', null]) {
    expect(phone.ask('hello', { protocol }).error).toMatchObject({ code: 'unsupported_version', min: 3, max: 3 });
  }
});
