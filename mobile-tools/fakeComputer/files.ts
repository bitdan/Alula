import { done, refuse, type FakeSession, type Outcome } from './fakeComputer';

// What a session changed, and the files in its folder. Nothing is read from this computer.

export type FakeChange = {
  path: string;
  from?: string;
  change: 'add' | 'update' | 'delete';
  added?: number;
  deleted?: number;
  guess?: boolean;
  outside?: boolean;
  /** What `changes.diff` answers besides that. */
  shows: Shown<'diff'>;
};
type Shown<Field extends string> = ({ [field in Field]: string } & { cut?: number }) | { why: string };

export type FakeFiles = {
  /** What a worktree is compared with. */
  base?: string;
  changes: FakeChange[];
  more?: boolean;
  /** The text of each file in the folder, by its path from there. */
  texts: Map<string, Shown<'text'>>;
};

export const FILING = ['changes.list', 'changes.diff', 'file.read'];

const sizeOf = (shown: Shown<'text'>) => ('why' in shown ? 4096 : (shown.cut ?? Buffer.byteLength(shown.text)));

/** The path from the folder of the session, or nothing when it leads out of it. */
function inside(session: FakeSession, path: string): string | undefined {
  const folder = `${session.project?.path ?? ''}/`.replaceAll('\\', '/').toLowerCase();
  let plain = path.replaceAll('\\', '/');
  if (folder !== '/' && plain.toLowerCase().startsWith(folder)) plain = plain.slice(folder.length);
  if (plain.startsWith('/') || plain.includes(':')) return undefined;
  const parts: string[] = [];
  for (const part of plain.split('/')) {
    if (part === '' || part === '.') continue;
    if (part !== '..') parts.push(part);
    else if (parts.pop() === undefined) return undefined;
  }
  return parts.join('/');
}

export function answerFiles(session: FakeSession, access: string, op: string, args: Record<string, unknown>): Outcome {
  const { base, changes = [], more = false, texts = new Map<string, Shown<'text'>>() } = session.files ?? {};
  if (op === 'changes.list') return done({ base, files: changes.map(({ shows: _, ...change }) => change), more });
  const path = String(args.path);
  if (op === 'changes.diff') {
    const found = changes.find((change) => change.path === path && !change.outside);
    if (!found) return refuse('not_found');
    const { shows, ...change } = found;
    return done({ ...change, ...shows });
  }
  if (access === 'read') return refuse('forbidden');
  const name = inside(session, path);
  const text = name === undefined ? undefined : texts.get(name);
  return name === undefined || text === undefined ? refuse('not_found') : done({ path: name, size: sizeOf(text), ...text });
}

const LOGIN = `use crate::retry::retry;

pub fn login(name: &str) -> Result<Session, Error> {
    let account = find(name)?;
    // Sent up to three times: the first one is often lost while the network comes back, and this line is long enough to wrap.
    retry(3, || send(&account))
}
`;

const RETRY = `pub fn retry<T>(times: usize, mut run: impl FnMut() -> Result<T, Error>) -> Result<T, Error> {
    for _ in 1..times {
        if let Ok(value) = run() {
            return Ok(value);
        }
    }
    run()
}
`;

const NOTES = `# 登录重试\n\n${Array.from({ length: 60 }, (_, index) => `${index + 1}. 第 ${index + 1} 条说明`).join('\n')}\n`;

/** Every kind of change and file there is to look at. */
export const demoFiles = (): FakeFiles => ({
  base: 'main',
  changes: [
    { path: 'assets/logo.png', change: 'add', shows: { why: 'binary' } },
    { path: 'docs/notes.md', change: 'update', added: 62, deleted: 0, shows: { diff: `@@ -0,0 +1,62 @@\n${NOTES.trimEnd().split('\n').map((line) => `+${line}`).join('\n')}\n`, cut: 400_000 } },
    { path: 'src/data/huge.json', change: 'update', shows: { why: 'large' } },
    {
      path: 'src/login.rs',
      change: 'update',
      added: 4,
      deleted: 1,
      shows: {
        diff: `@@ -1,5 +1,7 @@\n+use crate::retry::retry;\n+\n pub fn login(name: &str) -> Result<Session, Error> {\n     let account = find(name)?;\n-    send(&account)\n+    // Sent up to three times: the first one is often lost while the network comes back, and this line is long enough to wrap.\n+    retry(3, || send(&account))\n }\n`,
      },
    },
    { path: 'src/old.rs', change: 'delete', added: 0, deleted: 2, guess: true, shows: { diff: '@@ -1,2 +0,0 @@\n-pub fn once() {}\n-pub fn twice() {}\n' } },
    { path: 'src/retry.rs', from: 'src/again.rs', change: 'update', added: 0, deleted: 0, shows: { diff: '' } },
    { path: 'C:\\Users\\me\\notes.md', change: 'update', added: 1, deleted: 0, outside: true, shows: { why: 'unknown' } },
  ],
  texts: new Map<string, Shown<'text'>>([
    ['assets/logo.png', { why: 'binary' }],
    ['docs/notes.md', { text: NOTES }],
    ['src/data/huge.json', { text: `${Array.from({ length: 5000 }, (_, index) => `{"id": ${index}, "name": "row ${index}"}`).join('\n')}\n`, cut: 9_000_000 }],
    ['src/empty.rs', { text: '' }],
    ['src/login.rs', { text: LOGIN }],
    ['src/retry.rs', { text: RETRY }],
  ]),
});
