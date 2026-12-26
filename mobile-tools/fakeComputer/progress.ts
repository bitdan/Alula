import { done, refuse, type FakeComputer, type FakeSession, type Outcome } from './fakeComputer';

// How far a session is: its plan, subagents and background tasks, and the pull requests it opened.

export type FakeStep = { text: string; state: string };
type Timed = { title: string; state: string; since: number; took?: number };
export type FakeTask = Timed & {
  id: string;
  exit?: number;
  error?: string;
  stopping?: boolean;
  stop_error?: string;
  /** What `task.output` answers; the rest above goes out with the `progress` event. */
  command?: string;
  output: string;
  unreadable?: boolean;
  /** Stopping this one fails, with this reason. */
  refuses?: string;
};
export type FakeProgress = { plan: FakeStep[]; agents: Timed[]; tasks: FakeTask[] };

export type FakePull = { number: number; repo: string; url: string; title?: string; state?: string; added?: number; deleted?: number };

export const PROGRESSING = ['task.output', 'task.stop', 'pull.list'];

const MOST = 16 * 1024;
const PULL_STATES = ['open', 'draft', 'merged', 'closed'];

/** What a `progress` event says about the session. */
export function describeProgress(session: FakeSession): object {
  const { plan = [], agents = [], tasks = [] } = session.progress ?? {};
  const shown = tasks.map(({ command: _, output: _output, unreadable: _unreadable, refuses: _refuses, ...task }) => task);
  const isRunning = (task: { state: string }) => task.state === 'running';
  return { session: session.id, plan, agents, tasks: [...shown.filter(isRunning), ...shown.filter((task) => !isRunning(task)).reverse()], more: false };
}

/** The badge in the list of sessions. */
export function describePulls(session: FakeSession): object {
  const { pulls = [] } = session;
  const state = PULL_STATES.find((candidate) => pulls.some((pull) => pull.state === candidate));
  return pulls.length > 0 ? { pulls: { count: pulls.length, ...(state && { state }) } } : {};
}

/** The last part, from the start of a line. */
function tail(text: string): { output: string; cut?: true } {
  if (text.length <= MOST) return { output: text };
  const last = text.slice(-MOST);
  return { output: last.slice(last.indexOf('\n') + 1), cut: true };
}

function markOf(text: string): string {
  let hash = 0;
  for (const char of text) hash = (hash * 31 + (char.codePointAt(0) ?? 0)) >>> 0;
  return hash.toString(16);
}

export function answerProgress(fake: FakeComputer, session: FakeSession, op: string, args: Record<string, unknown>): Outcome {
  if (op === 'pull.list') return done({ pulls: session.pulls ?? [], more: false });
  const task = session.progress?.tasks.find((candidate) => candidate.id === args.task);
  if (!task) return refuse('not_found');
  if (op === 'task.output') {
    const { command, unreadable } = task;
    const shown = unreadable ? { output: '', unreadable } : tail(task.output);
    const mark = markOf(JSON.stringify([command, shown]));
    return done({ task: task.id, mark, ...(args.mark === mark ? { same: true } : { command, ...shown }) });
  }
  if (task.state !== 'running') return refuse('already_handled');
  if (task.stopping) return done();
  if (task.refuses) {
    fake.changeTask(session, task, { stop_error: task.refuses });
    return refuse('failed');
  }
  fake.changeTask(session, task, { stopping: true, stop_error: undefined });
  setTimeout(() => {
    if (task.state === 'running') fake.changeTask(session, task, { state: 'stopped', stopping: undefined, took: Date.now() - task.since });
  }, 1500);
  return done();
}

const ago = (seconds: number) => Date.now() - seconds * 1000;

/** Something in every state there is, and one state from a later version. */
export const demoProgress = (): FakeProgress => ({
  plan: [
    { text: '查登录超时在哪里', state: 'done' },
    { text: '把请求改成最多发三次', state: 'done' },
    { text: '第一次常在网络刚恢复时丢掉，这一步要等连接真的可用以后再发，说明比较长，用来看换行', state: 'active' },
    { text: '补测试', state: 'pending' },
    { text: '跑一遍全部检查', state: 'pending' },
  ],
  agents: [
    { title: '找出全部调用登录的地方', state: 'running', since: ago(95) },
    { title: '看测试怎么写的', state: 'done', since: ago(140), took: 38_200 },
    { title: '查第三方库的限制', state: 'failed', since: ago(3800), took: 3_671_000 },
  ],
  tasks: [
    { id: '1', title: 'npm run dev', command: 'npm run dev', state: 'running', since: ago(3700), output: '> vite\n\n  ready in 420 ms\n' },
    { id: '2', title: '停不掉的任务', command: 'python -m http.server', state: 'running', since: ago(50), output: '', refuses: 'Agent 没有回应' },
    { id: '3', title: 'cargo build --workspace', command: 'cargo build --workspace --all-features', state: 'done', since: ago(600), took: 61_000, exit: 0, output: Array.from({ length: 900 }, (_, index) => `   Compiling crate-${index} v0.1.0 (F:/project/Winc/crates/crate-${index})`).join('\n') },
    { id: '4', title: 'cargo test -p alula-remote', command: 'cargo test -p alula-remote', state: 'failed', since: ago(500), took: 12_400, exit: 101, error: 'exit code 101', output: 'running 73 tests\ntest flow::progress ... FAILED\n\n<b>不是网页</b> **也不是 Markdown** https://example.com\n' },
    { id: '5', title: '监视文件变化', command: 'watchexec -e rs cargo check', state: 'stopped', since: ago(480), took: 90_000, output: 'waiting for changes\n' },
    { id: '6', title: '下载模型', command: 'curl -L -o model.bin https://example.com/model.bin', state: 'interrupted', since: ago(470), took: 200, output: '' },
    { id: '7', title: '清理缓存', command: 'npm cache clean --force', state: 'unknown', since: ago(460), took: 5000, output: '', unreadable: true },
    { id: '8', title: '新版电脑才有的状态', state: 'paused', since: ago(450), took: 1000, output: '没有命令的任务\n' },
  ],
});

const pull = (number: number, rest: Partial<FakePull> = {}): FakePull => ({ number, repo: 'bitdan/Alula', url: `https://github.com/bitdan/Alula/pull/${number}`, ...rest });

export const demoPulls = (): FakePull[] => [
  pull(95),
  pull(94, { title: 'feat: 手机上看改动和文件。标题很长时要换行，不能把旁边的状态挤出去 **不是粗体** <i>也不是网页</i>', state: 'open', added: 6620, deleted: 107 }),
  pull(93, { title: 'feat: warn before closing a session with background tasks', state: 'draft', added: 12, deleted: 0 }),
  pull(90, { title: 'feat: show pull requests in the list', state: 'merged', added: 662, deleted: 107 }),
  pull(88, { title: 'try another way', state: 'closed', added: 1, deleted: 1 }),
  pull(87, { title: '不是 PR 网页的链接，点了不会打开', state: 'open', added: 1, deleted: 1, url: 'https://example.com/bitdan/Alula/pull/87' }),
];
