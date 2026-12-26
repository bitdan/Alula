import { describe, expect, it } from 'vitest';

import { answerIssues, startFrom } from '../fakeComputer/issues';

const ok = (op: string, args: Record<string, unknown>) => (answerIssues(op, args) as { data: Record<string, unknown> }).data;
const UPSTREAM = 'DEEIX-AI/Winc';

describe('issues on the fake computer', () => {
  it('lists those of one repository of the project', () => {
    expect(ok('issue.list', {})).toMatchObject({ repo: 'bitdan/Alula', issues: [], more: false });
    expect(ok('issue.list', { repo: UPSTREAM }).issues).toHaveLength(3);
    expect(ok('issue.list', { repo: UPSTREAM, search: '行高' }).issues).toMatchObject([{ number: 2933 }, { number: 2931 }]);
    expect(ok('issue.list', { repo: 'li/secret' })).toEqual({ stop: { why: 'other_repo', name: 'li/secret' } });
  });

  it('reads one by its number, its name or its link', () => {
    for (const issue of ['2933', '#2933', `${UPSTREAM}#2933`, `https://github.com/${UPSTREAM}/issues/2933`]) {
      expect(ok('issue.get', { repo: UPSTREAM, issue })).toMatchObject({ number: 2933, branch: 'agent/issue-2933' });
    }
    expect(ok('issue.get', { issue: 'x' })).toEqual({ stop: { why: 'bad_issue' } });
    expect(ok('issue.get', { issue: '98' })).toEqual({ stop: { why: 'is_pull', name: '98' } });
    expect(ok('issue.get', { issue: 'li/app#1' })).toEqual({ stop: { why: 'other_repo', name: 'li/app' } });
  });

  it('starts only from what was seen, on a branch that can be', () => {
    const mark = `${UPSTREAM}#2933`;
    expect(startFrom({ mark, branch: 'fix/height' })).toEqual({ title: '#2933 支持指定 UI 的行高', branch: 'fix/height' });
    expect(startFrom({ mark, branch: 'a..b' })).toMatchObject({ data: { stop: { why: 'bad_branch', name: 'a..b' } } });
    expect(startFrom({ mark: 'gone', branch: 'x' })).toMatchObject({ data: { stop: { why: 'changed' } } });
  });
});
