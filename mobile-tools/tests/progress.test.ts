import { describe, expect, it, vi } from 'vitest';

import { FakeComputer, type FakeSession } from '../fakeComputer/fakeComputer';
import { answerProgress, demoProgress, demoPulls, describeProgress, describePulls } from '../fakeComputer/progress';

const setUp = () => {
  const fake = new FakeComputer((length) => new Uint8Array(length).fill(7));
  const session = fake.addSession({ id: 's1', progress: demoProgress(), pulls: demoPulls() });
  const ask = (op: string, args: Record<string, unknown> = {}) => answerProgress(fake, session, op, args);
  const states = () => (describeProgress(session) as { tasks: { id: string; state: string }[] }).tasks.map((task) => task.state);
  return { session, ask, states };
};
const refused = (code: string) => ({ ok: false, error: { code, message: code } });

describe('progress of the fake computer', () => {
  it('lists what runs first and keeps the output to itself', () => {
    const { session, states } = setUp();
    expect(states().slice(0, 3)).toEqual(['running', 'running', 'paused']);
    expect(JSON.stringify(describeProgress(session))).not.toContain('ready in');
  });

  it('gives the end of a long output, and only once', () => {
    const { ask } = setUp();
    const { data } = ask('task.output', { task: '3' }) as { data: { mark: string; output: string; cut: boolean } };
    expect(data.cut).toBe(true);
    expect(data.output.startsWith('   Compiling')).toBe(true);
    expect(ask('task.output', { task: '3', mark: data.mark })).toEqual({ ok: true, data: { task: '3', mark: data.mark, same: true } });
    expect(ask('task.output', { task: '99' })).toEqual(refused('not_found'));
  });

  it('stops one task', () => {
    vi.useFakeTimers();
    const { session, ask, states } = setUp();
    expect(ask('task.stop', { task: '1' })).toEqual({ ok: true, data: {} });
    vi.runAllTimers();
    vi.useRealTimers();
    expect(session.progress?.tasks[0]?.state).toBe('stopped');
    expect(states()[0]).toBe('running');
    expect(ask('task.stop', { task: '1' })).toEqual(refused('already_handled'));
    expect(ask('task.stop', { task: '2' })).toEqual(refused('failed'));
  });

  it('sums up the pull requests', () => {
    const { session, ask } = setUp();
    expect(describePulls(session)).toEqual({ pulls: { count: 6, state: 'open' } });
    expect(describePulls({ ...session, pulls: [{ number: 1, repo: 'a/b', url: '' }] } as FakeSession)).toEqual({ pulls: { count: 1 } });
    expect(describePulls({ ...session, pulls: undefined })).toEqual({});
    expect(ask('pull.list')).toMatchObject({ ok: true, data: { more: false } });
  });
});
