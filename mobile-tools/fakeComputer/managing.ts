import { done, refuse, type FakeComputer, type FakeSession, type Outcome } from './fakeComputer';

// Pinning, renaming, archiving and deleting, as the desktop does it.

export type FakeArchived = { session: FakeSession };

export const MANAGING = ['session.pin', 'session.unread', 'session.rename', 'session.archive', 'session.delete', 'archive.restore', 'archive.delete'];

/** A fork without an entry takes the whole session. */
export const isManaging = (op: string, args: Record<string, unknown>) =>
  MANAGING.includes(op) || (op === 'session.fork' && args.gen === undefined && args.entry === undefined);

/** Only Codex has a way to delete what it keeps itself. */
const waysToDelete = (session: FakeSession) => (session.agent === 'codex' ? ['delete', 'delete_forever'] : ['delete']);

/** What can be done with a session now. */
export function abilitiesOf(session: FakeSession): string[] {
  const isBusy = ['running', 'asking', 'preparing'].includes(session.state);
  const isKept = session.record !== undefined;
  return ['rename', ...(isKept ? ['pin'] : []), ...(isKept && !isBusy ? ['fork_all', 'unread', 'archive'] : []), ...(isBusy ? [] : waysToDelete(session))];
}

export const describeArchive = (fake: FakeComputer) => ({
  sessions: fake.archive.map(({ session }) => {
    const { record, title, agent, folder, project, branch, touched } = session;
    return { record, title, agent, folder, project, branch, touched, can: waysToDelete(session) };
  }),
  more: false,
});

export function manage(fake: FakeComputer, access: string, op: string, args: Record<string, unknown>): Outcome {
  if (access === 'read') return refuse('forbidden');
  if (op === 'archive.restore' || op === 'archive.delete') {
    const found = fake.archive.find(({ session }) => session.record === args.record);
    if (!found) return refuse('not_found');
    if (op === 'archive.delete' && args.forever === true && !waysToDelete(found.session).includes('delete_forever')) return refuse('not_possible');
    fake.archive = fake.archive.filter((one) => one !== found);
    if (op === 'archive.delete') return done();
    return done({ session: fake.addSession({ ...found.session, id: fake.nextId('s'), gen: fake.nextId('g') }).id });
  }
  if ((op === 'session.archive' || op === 'session.delete') && typeof args.warned !== 'boolean') return refuse('bad_request');
  const session = fake.sessions.find((candidate) => candidate.id === args.session);
  if (!session) return refuse('not_found');
  const needs = op === 'session.fork' ? 'fork_all' : op === 'session.delete' && args.forever === true ? 'delete_forever' : op.slice('session.'.length);
  if (!abilitiesOf(session).includes(needs)) return refuse('not_possible');
  // Checked last: the App asks the user only about what is possible otherwise.
  if (args.warned === false && session.background) return refuse('background_running');
  // None of this counts as something that happened in the session.
  const change = (what: Partial<FakeSession>) => fake.setSession(session, { ...what, touched: session.touched });
  switch (op) {
    case 'session.fork':
      return done({ session: fake.fork(session, session.entries.length).id });
    case 'session.pin':
      change({ pinned: args.pinned === true });
      return done();
    case 'session.unread':
      change({ unread: args.unread === true, state: session.state === 'done' ? 'idle' : session.state });
      return done();
    case 'session.rename': {
      const name = String(args.name).trim().split('\n')[0]?.trim().slice(0, 100);
      const first = session.entries.find((entry) => entry.kind === 'user')?.text;
      change({ title: name || first || '新会话' });
      return done();
    }
    case 'session.archive':
      fake.archive = [{ session }, ...fake.archive];
      fake.removeSession(session.id);
      return done();
    default:
      fake.removeSession(session.id);
      return done();
  }
}
