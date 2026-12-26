import { describe, expect, it } from 'vitest';

import { FakeComputer, type FakeSession } from '../fakeComputer/fakeComputer';
import { demoTree, finish, finishesOf } from '../fakeComputer/finishing';
import { demoPulls } from '../fakeComputer/progress';

type Data = Record<string, unknown> & { mark: string; stop?: { why: string } };

const setUp = (more: Partial<FakeSession> = {}) => {
  const fake = new FakeComputer((length) => new Uint8Array(length).fill(7));
  const session = fake.addSession({ id: 's1', branch: 'fix/login', ...more });
  const ask = (op: string, args: Record<string, unknown> = {}, access = 'operate') => finish(fake, access, session, op, args);
  const ok = (op: string, args: Record<string, unknown> = {}) => (ask(op, args) as { data: Data }).data;
  return { fake, session, ask, ok };
};
const refused = (code: string) => ({ ok: false, error: { code, message: code } });

describe('finishing on the fake computer', () => {
  it('opens one pull request, only from what was seen', () => {
    const { session, ask, ok } = setUp();
    const { mark } = ok('pull.ready');
    const order = { mark, title: 'fix: one', body: '', base: 'main', draft: true };
    expect(ok('pull.create', { ...order, mark: 'other' }).stop?.why).toBe('changed');
    expect(ok('pull.create', { ...order, title: ' ' }).stop?.why).toBe('no_title');
    expect(ok('pull.create', { ...order, base: 'mian' }).stop).toEqual({ why: 'bad_base', name: 'mian' });
    expect(ok('pull.create', order)).toMatchObject({ pull: { title: 'fix: one', state: 'draft' } });
    expect(ok('pull.create', order).stop?.why).toBe('exists');
    expect(session.pulls).toHaveLength(1);
    expect(ask('pull.ready', {}, 'read')).toEqual(refused('forbidden'));
  });

  it('sends the checks only after they were shown, and once', () => {
    const { session, ask, ok } = setUp({ pulls: demoPulls() });
    expect(ask('pull.checks', { url: 'https://github.com/a/b/pull/1' }, 'read')).toEqual(refused('not_found'));
    const { mark } = ok('pull.checks', { url: demoPulls()[0]?.url });
    const { hand, text } = ok('pull.hand', { mark, what: 'checks' });
    expect(session.entries).toHaveLength(0);
    expect(ok('pull.send', { hand })).toEqual({ as: 'sent' });
    expect(session.entries[0]?.text).toBe(text);
    expect(ask('pull.send', { hand })).toEqual(refused('not_found'));
  });

  it('goes back to before a question', () => {
    const { fake, session, ask, ok } = setUp({ agent: 'codex' });
    fake.addEntry(session, { kind: 'user', text: 'one', revert: true });
    fake.addEntry(session, { kind: 'agent', text: 'two' });
    const { gen } = session;
    expect(ask('session.revert', { gen, entry: 'e1' })).toEqual(refused('not_possible'));
    expect(ok('session.revert', { gen, entry: 'e0' })).toEqual({ question: 'one' });
    expect(session.entries).toHaveLength(0);
    expect(ask('session.revert', { gen, entry: 'e0' })).toEqual(refused('not_found'));
  });

  it('removes a worktree only as it was seen', () => {
    const { fake, session, ask, ok } = setUp({ tree: demoTree() });
    const first = ok('tree.check');
    expect(first).toMatchObject({ branch: 'fix/login', changed: 2, trash: true });
    if (session.tree) session.tree.untracked += 1;
    expect(ok('tree.remove', { mark: first.mark, delete_branch: false }).stop?.why).toBe('changed');
    const { mark } = ok('tree.check');
    fake.failure = 'trash';
    expect(ok('tree.remove', { mark, delete_branch: false }).stop?.why).toBe('trash');
    expect(ok('tree.remove', { mark, delete_branch: true })).toEqual({});
    expect(fake.sessions).toHaveLength(0);
    session.state = 'running';
    expect(finishesOf(session)).toEqual(['open_pull', 'remove_tree']);
    expect(ok('tree.check').stop?.why).toBe('busy');
    expect(finishesOf({ ...session, tree: undefined, branch: undefined })).toEqual([]);
    expect(ask('tree.check', {}, 'read')).toEqual(refused('forbidden'));
  });
});
