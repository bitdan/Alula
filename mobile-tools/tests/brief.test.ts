import { expect, it } from 'vitest';

import { demoQuotas, describeBrief } from '../fakeComputer/brief';
import { FakeComputer } from '../fakeComputer/fakeComputer';
import { Phone, random } from './phone';

it('says in one line what a session waits for, does and said', () => {
  const fake = new FakeComputer(random);
  const session = fake.addSession({ id: 's1' });
  expect(describeBrief(session)).toEqual({});
  fake.addEntry(session, { kind: 'user', text: '看看' });
  expect(describeBrief(session)).toEqual({});
  fake.addEntry(session, { kind: 'agent', text: '\n## **看完了**\n没有问题' });
  fake.addEntry(session, { kind: 'note', text: '已续上' });
  expect(describeBrief(session)).toEqual({ brief: { text: '看完了' } });
  fake.setSession(session, { state: 'running' });
  expect(describeBrief(session)).toEqual({});
  fake.setProgress(session, { plan: [{ text: '改', state: 'done' }, { text: '测', state: 'active' }] });
  expect(describeBrief(session)).toEqual({ brief: { text: '测', step: 2, steps: 2 } });
  fake.setSession(session, { state: 'asking', cards: [{ id: 'c', kind: 'command', command: 'npm i\nnpm test' }] });
  expect(describeBrief(session)).toEqual({ brief: { text: 'npm i' } });
});

it('tells what is left, and that a plan went on', () => {
  const fake = new FakeComputer(random);
  fake.quotas = demoQuotas();
  const session = fake.addSession({ id: 's1', state: 'running' });
  const phone = new Phone(fake);
  phone.start();
  expect(phone.ask('quota.get').data?.agents).toHaveLength(2);
  fake.setProgress(session, { plan: [{ text: '改', state: 'active' }] });
  expect(phone.messages.at(-1)?.data?.changed[0].brief).toEqual({ text: '改', step: 1, steps: 1 });
});
