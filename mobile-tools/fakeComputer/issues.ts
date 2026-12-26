import { done, refuse, type Outcome } from './fakeComputer';

// Starting from an issue on GitHub. Nothing is asked for real.

type FakeIssue = { number: number; title: string; labels: string[]; hoursAgo?: number; author: string; state?: 'closed'; text: string; comments: number };

export const ISSUING = ['issue.list', 'issue.get'];

const OWN = 'bitdan/Alula';
const UPSTREAM = 'DEEIX-AI/Winc';
const LONG = Array.from({ length: 60 }, (_, index) => `${index + 1}. 打开设置，改一次行高，再切回编辑器看一眼。`).join('\n');

/** The own repository has no open issues, so that the others get tried too. */
const ISSUES: Record<string, FakeIssue[]> = {
  [OWN]: [],
  [UPSTREAM]: [
    { number: 2933, title: '支持指定 UI 的行高', labels: ['area: settings', 'enhancement'], hoursAgo: 2, author: 'li', text: '现在的行高太小。\n\n- 设置里加一项\n- **不是** Markdown，<b>也不是网页</b>', comments: 2 },
    { number: 2931, title: '标题很长的一个：总是新建独立窗口，而不是在已有的窗口里打开，用来看换行时会不会把别的挤出去', labels: [], hoursAgo: 50, author: 'wang', text: LONG, comments: 0 },
    { number: 2890, title: 'Crash when the window closes', labels: ['bug'], author: 'zoe', text: '', comments: 14 },
  ],
};
/** Not listed, because it is closed. */
const CLOSED: FakeIssue = { number: 12, title: '已经修好的闪退', labels: [], author: 'li', state: 'closed', text: '打开就闪退。', comments: 1 };
const PULL = 98;

const stop = (why: string, name?: string): Outcome => done({ stop: { why, ...(name !== undefined && { name }) } });
const repos = Object.keys(ISSUES);

function list(repo: string, search: string): Outcome {
  const found = (ISSUES[repo] ?? []).filter((issue) => `${issue.title} ${issue.text}`.toLowerCase().includes(search.toLowerCase()));
  const issues = found.map(({ number, title, labels, hoursAgo }) => ({ number, title, labels, ...(hoursAgo !== undefined && { at: Date.now() - hoursAgo * 3_600_000 }) }));
  return done({ repos, repo, issues, more: repo === UPSTREAM && search === '' });
}

function get(typed: string, chosen: string): Outcome {
  const [, named, digits] = /^(?:https:\/\/github\.com\/)?(?:([^\s/#]+\/[^\s/#]+)(?:\/issues\/|#))?#?([1-9]\d*)$/.exec(typed) ?? [];
  if (!digits) return stop('bad_issue');
  const repo = named ?? chosen;
  if (!repos.includes(repo)) return stop('other_repo', repo);
  const number = Number(digits);
  if (number === PULL) return stop('is_pull', digits);
  const issue = [...(ISSUES[repo] ?? []), CLOSED].find((candidate) => candidate.number === number);
  if (!issue) return stop('gh_not_found');
  const { title, author, state = 'open', text, comments } = issue;
  return done({
    mark: `${repo}#${number}`, repo, number, url: `https://github.com/${repo}/issues/${number}`, title, author, state, text, comments,
    ask: '处理这个 Issue。先读相关代码，弄清原因再改；拿不准的先问我。', branch: `agent/issue-${number}`,
  });
}

/** What an issue is asked for. `why` is the reason it goes wrong this time. */
export function answerIssues(op: string, args: Record<string, unknown>, why?: string): Outcome {
  if (why !== undefined) return why === 'failed' ? refuse('failed') : stop(why);
  const repo = typeof args.repo === 'string' ? args.repo : OWN;
  if (!repos.includes(repo)) return stop('other_repo', repo);
  return op === 'issue.list' ? list(repo, String(args.search ?? '')) : get(String(args.issue ?? '').trim(), repo);
}

/** Why a session cannot start from this issue, or what it would be called and work on. */
export function startFrom(issue: unknown, why?: string): Outcome | { title: string; branch: string } {
  const { mark = '', branch = '' } = issue as { mark?: string; branch?: string };
  const [repo = '', number] = mark.split('#');
  const found = [...(ISSUES[repo] ?? []), CLOSED].find((candidate) => candidate.number === Number(number));
  if (why !== undefined || !found) return stop(why ?? 'changed');
  if (!/^[\w/.-]+$/.test(branch) || branch.includes('..')) return stop('bad_branch', branch);
  return { title: `#${found.number} ${found.title}`, branch };
}
