import { describe, expect, it } from 'vitest';

import type { FakeSession } from '../fakeComputer/fakeComputer';
import { answerFiles, demoFiles } from '../fakeComputer/files';

const session = { project: { path: 'F:\\project\\Winc', name: 'Winc' }, files: demoFiles() } as unknown as FakeSession;
const read = (path: string, access = 'operate') => answerFiles(session, access, 'file.read', { path });
const refused = (code: string) => ({ ok: false, error: { code, message: code } });

describe('files of the fake computer', () => {
  it('reads what is in the folder, however it is written', () => {
    for (const path of ['src/login.rs', './src/../src/login.rs', 'src\\login.rs', 'f:/project/winc/src/login.rs']) {
      expect(read(path)).toMatchObject({ ok: true, data: { path: 'src/login.rs' } });
    }
  });

  it('refuses the rest', () => {
    for (const path of ['../secret.txt', 'src/../../a', '/etc/passwd', 'C:/Users/me/notes.md', '\\\\server\\share\\a', 'src/login.rs:x', 'src/gone.rs', '']) {
      expect(read(path)).toEqual(refused('not_found'));
    }
    expect(read('src/login.rs', 'read')).toEqual(refused('forbidden'));
  });

  it('shows a diff only of what it lists', () => {
    const diff = (path: string) => answerFiles(session, 'read', 'changes.diff', { path });
    expect(diff('src/login.rs')).toMatchObject({ ok: true, data: { change: 'update', added: 4 } });
    expect(diff('assets/logo.png')).toMatchObject({ ok: true, data: { why: 'binary' } });
    expect(diff('C:\\Users\\me\\notes.md')).toEqual(refused('not_found'));
    expect(diff('src/empty.rs')).toEqual(refused('not_found'));
  });
});
