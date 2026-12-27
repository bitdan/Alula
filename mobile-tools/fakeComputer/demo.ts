import { randomBytes } from 'node:crypto';

import { demoQuotas } from './brief';
import type { FakeCard, FakeComputer, FakeSession, FakeSetup } from './fakeComputer';
import { demoFiles } from './files';
import { addFinishing } from './finishing';
import { addPictures } from './pictures';
import { demoProgress, demoPulls } from './progress';
import { createRandom } from './random';
import { makeReply } from './replies';

const TICK_MS = 100;
let transferLimits: FakeComputer['transfers']['limits'] = null;
const HELP = `这是假电脑端。发这些字可以看不同的情况：

- **命令、文件、权限、工具、委托、计划、提问、电脑**：对应的卡片
- **长回答**：一段很长的流式回答
- **断线、休眠、重启、退出、关闭、撤销**：连接的各种情况
- **只读、操作、全自动**：这台设备的权限
- **回退**：退回到前三条
- **剩下的**：先出一组提问，5 秒后电脑上答了第一个，卡片换成剩下的
- **准备**：之后在新工作树里开新对话，会先问要不要运行准备命令。再发一次就换一份内容，已经问着的要重新答
- **长准备**：同上，命令很长
- **进度**：做完一份三步的计划，中间有一个子代理和一个后台任务，「聊天」和「总览」里会写做到第几步
- **额度**：「总览」里没有额度了，再发一次变回来
- **发文字、发文件**：在和电脑的聊天里收到一段文字、三个文件（一个 40 MB，名字里有不能用的字符）
- **慢传**：文件传得很慢，用来看进度和取消，再发一次变回来
- **拒收 no_space**：不收下一个文件，原因是协议里的 why，如 no_folder、unwritable、too_large
- **清理图片**：电脑上的图片都清掉了，手机上缓存着的还能看，再发一次变回来
- **慢图**：每张图片等 3 秒，再发一次变回来
- **旧版**：变成看不了改动、文件、进度和 PR，也不能收尾和互传的旧电脑，再发一次变回来
- **失败 push**：下一步收尾按这个原因没做成。原因是协议里的 why，如 create、gh_missing、busy、trash、left_branch、future_reason，或者 failed
- **Issue**：在「新聊天」里选，自己的仓库里没有，换成上游才有。#98 是 PR，#12 已经关闭；「失败 offline」这类字对它也有用
- **很慢**：收尾的每一步等 12 秒，再发一次变回 1.5 秒
- **变了**：收尾那几段的工作树里又多了一个文件
- **存不下**：之后切到全自动都会失败

别的都会得到一段普通回答。`;

const FILES = `右上角的「改动」列出改过的文件，每种情况各有一个。这里的文件名也能点：

- 链接：[login.rs 第 6 行](src/login.rs#L6)、[完整路径](F:/project/Winc/src/retry.rs)
- 代码：\`src/retry.rs\`、\`docs/notes.md:42\`、\`cargo test\`（不是文件）
- 只有开头一段：\`src/data/huge.json\`；空文件：\`src/empty.rs\`；二进制：\`assets/logo.png\`
- 打不开：[不在了](src/gone.rs)、[在外面](../secret.txt)
- 网页照旧：[example.com](https://example.com)`;

const CARDS: Record<string, Omit<FakeCard, 'id'>> = {
  命令: { kind: 'command', command: 'cargo test -p alula-remote -- --nocapture', folder: 'F:/project/Winc', reason: '跑一遍连接层的测试', decisions: ['allow', 'allow_remember', 'deny'], remember: 'always' },
  文件: {
    kind: 'files',
    reason: '修正重连间隔',
    files: [
      { path: 'src/connection/link.ts', change: 'update', diff: `@@ -10,4 +10,4 @@\n const a = 1;\n-const delay = 100;\n+const delay = 500;\n${Array.from({ length: 30 }, (_, index) => ` line ${index}`).join('\n')}\n` },
      { path: 'src/big.ts', change: 'add', diff: '@@ -0,0 +1,2 @@\n+export {};\n+// …\n', cut: 90210 },
    ],
    decisions: ['allow', 'allow_remember', 'deny', 'cancel'],
    remember: 'session',
  },
  权限: { kind: 'permissions', reason: '需要下载依赖', permissions: [{ kind: 'network' }, { kind: 'write', path: 'C:/temp' }], decisions: ['allow', 'deny'] },
  工具: { kind: 'tool', name: 'WebFetch', detail: '{"url": "https://example.com"}', decisions: ['allow', 'deny'] },
  委托: { kind: 'delegation', title: '交给 Codex', text: '把测试补全，不改接口。', folder: 'Winc', worktree: true, mode: '默认', decisions: ['allow', 'deny'] },
  计划: { kind: 'plan', text: '## 计划\n\n1. 先改 `link.ts` 的间隔\n2. 补测试\n3. 跑一遍全部检查', decisions: ['allow', 'allow_remember', 'deny'], remember: 'session' },
  提问: {
    kind: 'question',
    questions: [
      { header: '范围', question: '先做哪几个平台？', options: [{ label: '安卓', description: '手机优先' }, { label: 'iPad', description: '两栏布局' }, { label: '网页', description: '' }], multi: true, other: true },
      { header: '存储', question: '缓存用什么？', options: [{ label: '文件', description: '每段会话一个' }, { label: '数据库', description: '' }], multi: false, other: true },
    ],
  },
  电脑: { kind: 'computer', text: '内容太长，请到电脑上处理' },
};

const SETUP: FakeSetup = { command: 'npm ci && npm run build', folder: '.', repo: 'F:/project/Winc', env: [] };
const LONG_SETUP: FakeSetup = {
  command: `${Array.from({ length: 12 }, (_, index) => `npm run prepare:package-${index} -- --with-a-rather-long-option=${index}`).join(' && \\\n  ')} && echo the-end`,
  folder: 'packages/a-folder-with-quite-a-long-name/app',
  repo: 'F:/project/a-repository-with-a-long-name/Winc',
  env: ['CI=1', 'NODE_OPTIONS=--max-old-space-size=4096 --no-warnings --enable-source-maps'],
};
/** Makes each setup differ from the one before. */
let builds = 0;

/** Sessions and answers to look at while trying the app. */
export function startDemo(fake: FakeComputer): void {
  const random = createRandom(7);
  const long = fake.addSession({ id: 'long', record: 'claude:long', title: '重构同步层，消息不丢不重', branch: 'feat/sync', touched: Date.now() - 60_000 });
  for (let index = 0; index < 150; index += 1) {
    fake.addEntry(long, { kind: 'user', text: `第 ${index + 1} 个问题：断线以后怎么补齐？` });
    const detail = Array.from({ length: 12 }, (_, line) => `test case_${index}_${line} ... ok`).join('\n');
    const isCut = index === 149;
    const tool = fake.addEntry(long, {
      kind: 'tool',
      tool: { title: '$ cargo test', result: '12 passed', state: 'ok', detail, format: 'output', ...(isCut ? { cut: 200_000 } : {}) },
    });
    if (isCut) long.full.set(tool.id, Array.from({ length: 6000 }, (_, line) => `line ${line}: running the whole suite again`).join('\n'));
    fake.addEntry(long, { kind: 'agent', text: makeReply(random, 1 + (index % 3)), took: 42_000, tokens: { input: 18_200, output: 640 }, ended: Date.now() - (200 - index) * 60_000 });
  }
  const changed = fake.addSession({ id: 'changed', record: 'claude:changed', title: '登录失败时重试：看改动和文件', branch: 'agent/login', touched: Date.now() - 30_000, files: demoFiles() });
  fake.addEntry(changed, { kind: 'user', text: '登录失败时重试' });
  fake.addEntry(changed, { kind: 'tool', tool: { title: '修改 src/login.rs', result: '+4 −1', state: 'ok', detail: '@@ -5 +7 @@\n-    send(&account)\n+    retry(3, || send(&account))\n', format: 'diff', file: 'src/login.rs' } });
  fake.addEntry(changed, { kind: 'agent', text: FILES, took: 42_000, tokens: { input: 18_200, output: 640 }, ended: Date.now() - 30_000 });
  const doing = fake.addSession({ id: 'doing', record: 'claude:doing', title: '每种状态各一个：计划、子代理、后台任务和 PR', branch: 'agent/login-retry', background: true, touched: Date.now() - 20_000, progress: demoProgress(), pulls: demoPulls() });
  fake.addEntry(doing, { kind: 'user', text: '登录失败时重试，边做边开着开发服务器' });
  fake.addEntry(doing, { kind: 'agent', text: '输入框上面能看计划、子代理和后台任务，`npm run dev` 的输出一直在变，“停不掉的任务”停不掉。', took: 42_000, tokens: { input: 18_200, output: 640 }, ended: Date.now() - 20_000 });
  let line = 0;
  setInterval(() => {
    const server = doing.progress?.tasks.find((task) => task.id === '1' && task.state === 'running');
    if (server) server.output += `GET /page/${(line += 1)} 200\n`;
  }, 700).unref();
  const asking = fake.addSession({ id: 'asking', record: 'codex:1', title: '清理旧的日志文件', agent: 'codex', can: [], touched: Date.now() - 3_600_000 });
  fake.addEntry(asking, { kind: 'user', text: '把三十天前的日志删掉' });
  fake.setSession(asking, { state: 'asking', cards: [cardOf(fake, '命令')], touched: Date.now() - 3_600_000 });
  const auto = fake.addSession({ id: 'auto', record: 'claude:auto', title: 'Full auto: bump dependencies', mode: 'bypassPermissions', state: 'done' });
  fake.addEntry(auto, { kind: 'user', text: '升级依赖' });
  fake.addEntry(auto, { kind: 'error', text: 'API Error: overloaded' });
  const unsure = fake.addSession({ id: 'unsure', record: 'agy:1', title: '还没启动的 Agent：权限模式未知', agent: 'antigravity', mode: '', modes: [], full_auto: true, can: [], touched: 0 });
  fake.addEntry(unsure, { kind: 'note', text: '' });
  fake.addEntry(unsure, { kind: 'user', text: '上面有一条空的分隔，不应该看到' });
  const pinned = fake.addSession({ id: 'pinned', record: 'codex:pinned', title: '发布清单', agent: 'codex', folder: 'alula-mobile', project: { path: 'F:\\project\\alula-mobile', name: 'alula-mobile' }, can: [], pinned: true, touched: Date.now() - 86_400_000 });
  fake.addEntry(pinned, { kind: 'user', text: '列出发布前要检查的' });
  const unread = fake.addSession({ id: 'unread', record: 'claude:unread', title: '回头再看的方案', unread: true, touched: Date.now() - 7_200_000, pulls: demoPulls().filter((pull) => pull.state === 'merged') });
  fake.addEntry(unread, { kind: 'user', text: '比较两种缓存方案' });
  const background = fake.addSession({ id: 'background', record: 'claude:background', title: '后台跑着开发服务器', background: true, touched: Date.now() - 1_800_000, pulls: demoPulls().slice(0, 1) });
  fake.addEntry(background, { kind: 'user', text: '把开发服务器跑起来' });
  for (const [index, agent] of ['claude', 'codex', 'claude'].entries()) {
    const old = fake.addSession({ id: `old${index}`, record: `${agent}:old${index}`, title: `去年的第 ${index + 1} 件事`, agent, branch: index === 0 ? 'fix/old' : undefined, touched: Date.now() - (index + 20) * 86_400_000 });
    fake.addEntry(old, { kind: 'user', text: old.title });
    fake.archive.push({ session: old });
    fake.removeSession(old.id);
  }
  addFinishing(fake);
  fake.quotas = demoQuotas();
  addPictures(fake);
  transferLimits = fake.transfers.limits;
  fake.transfers.onReceived = (device, item) => {
    if (item.text !== undefined) setTimeout(() => fake.transfers.sendText(device, `收到：${item.text}`), 1000);
    else console.log(`Received ${item.data.length} bytes`);
  };
  fake.finishDelay = 1500;
  const help = fake.addSession({ id: 'help', record: 'claude:help', title: '试试这里：怎么用这个假电脑端' });
  fake.addEntry(help, { kind: 'agent', text: HELP });

  fake.onMessage = (session, text) => react(fake, session, text.trim(), random);
  fake.onAnswer = (session, card, answer) => {
    fake.addEntry(session, { kind: 'note', text: `${card.kind}: ${JSON.stringify(answer)}` });
    stream(fake, session, '好的，继续。');
  };
}

/** Whoever has not removed itself gets it, connected or not. */
function eachDevice(fake: FakeComputer, action: (key: string) => void): void {
  for (const key of fake.devices.keys()) action(key);
}

function cardOf(fake: FakeComputer, name: string): FakeCard {
  const card = CARDS[name];
  if (!card) throw new Error(`No card ${name}`);
  return { ...card, id: fake.nextId('c') } as FakeCard;
}

function react(fake: FakeComputer, session: FakeSession, text: string, random: () => number): void {
  const later = (action: () => void) => void setTimeout(action, 500);
  const finish = () => fake.setSession(session, { state: 'done', since: undefined });
  if (CARDS[text]) {
    later(() => fake.setSession(session, { state: 'asking', cards: [cardOf(fake, text)] }));
    return;
  }
  const actions: Record<string, () => void> = {
    断线: () => fake.cutConnections(),
    重启: () => fake.restart(),
    退出: () => fake.pause(20_000, 'quit'),
    关闭: () => fake.pause(20_000, 'disabled'),
    休眠: () => fake.pause(60_000, null),
    撤销: () => fake.revoke(),
    只读: () => {
      fake.setAccess('read');
      setTimeout(() => fake.setAccess('operate'), 15_000);
    },
    操作: () => fake.setAccess('operate'),
    全自动: () => fake.setAccess('full_auto'),
    准备: () => (fake.setup = { ...SETUP, env: [`BUILD=${(builds += 1)}`] }),
    长准备: () => (fake.setup = LONG_SETUP),
    存不下: () => (fake.failsFullAuto = true),
    剩下的: () => {
      const card = cardOf(fake, '提问');
      fake.setSession(session, { state: 'asking', cards: [card] });
      const rest = { ...card, id: fake.nextId('c'), questions: (card.questions as unknown[]).slice(1) };
      setTimeout(() => session.cards.includes(card) && fake.setSession(session, { cards: [rest] }), 5000);
    },
    回退: () => fake.rewind(session, 3),
    进度: () => walkThrough(fake, session),
    额度: () => (fake.quotas = fake.quotas.length > 0 ? [] : demoQuotas()),
    很慢: () => (fake.finishDelay = fake.finishDelay > 1500 ? 1500 : 12_000),
    变了: () => {
      for (const { tree } of fake.sessions) if (tree) tree.untracked += 1;
    },
    发文字: () => eachDevice(fake, (key) => fake.transfers.sendText(key, '会议室改到 302，下午三点。\nhttps://example.com')),
    发文件: () =>
      eachDevice(fake, (key) => {
        fake.transfers.sendFile(key, '说明.txt', new TextEncoder().encode('这是假电脑发来的文件。\n'));
        fake.transfers.sendFile(key, '../..\\a:b?.txt', new TextEncoder().encode('名字里的路径和特殊字符要去掉。\n'));
        fake.transfers.sendFile(key, '大文件.bin', new Uint8Array(randomBytes(40 * 1024 * 1024)));
      }),
    慢传: () => (fake.transfers.delay = fake.transfers.delay ? 0 : 60),
    清理图片: () => (fake.pictures.lost = fake.pictures.lost === null ? 'gone' : null),
    慢图: () => (fake.pictures.delay = fake.pictures.delay ? 0 : 3000),
    旧版: () => {
      fake.transfers.limits = fake.canShowFiles ? null : transferLimits;
      fake.canShowFiles = !fake.canShowFiles;
      fake.canShowProgress = fake.canShowFiles;
      fake.canFinish = fake.canShowFiles;
      fake.cutConnections();
    },
  };
  const why = /^失败 (\w+)$/.exec(text)?.[1];
  const loss = /^拒收 (\w+)$/.exec(text)?.[1];
  const action = why ? () => (fake.failure = why) : loss ? () => (fake.transfers.failure = loss) : actions[text];
  if (action) {
    finish();
    later(action);
    return;
  }
  // A predictable streaming reply for UI regression tests.
  const answer = text === '流式验证'
    ? `STREAMBEGIN ${'update '.repeat(500)}STREAMEND`
    : makeReply(random, text === '长回答' ? 40 : 2);
  stream(fake, session, answer);
}

/** A plan of three steps, one after the other, with a subagent and a background task. */
function walkThrough(fake: FakeComputer, session: FakeSession): void {
  fake.setSession(session, { state: 'running', since: Date.now() });
  const steps = ['看代码', '改代码', '跑测试'];
  const since = Date.now();
  const show = (at: number) => {
    const isOver = at === steps.length;
    const [state, took] = isOver ? ['done', Date.now() - since] : ['running', undefined];
    fake.setProgress(session, {
      plan: steps.map((text, index) => ({ text, state: index < at ? 'done' : index === at ? 'active' : 'pending' })),
      agents: [{ title: '找出要改的地方', state, since, took }],
      tasks: [{ id: 'walk', title: 'pnpm test', command: 'pnpm test', state, since, took, output: `${steps.slice(0, at).join('\n')}\n`, ...(isOver && { exit: 0 }) }],
    });
    if (isOver) fake.setSession(session, { state: 'done', since: undefined });
    else setTimeout(() => show(at + 1), 3000);
  };
  show(0);
}

/** Grows an answer the way an agent does, until it is done or the turn was stopped. */
function stream(fake: FakeComputer, session: FakeSession, answer: string): void {
  const entry = fake.addEntry(session, { kind: 'agent', text: '' });
  const startedAt = Date.now();
  const timer = setInterval(() => {
    const current = fake.sessions.find((candidate) => candidate.record === session.record);
    if (!current || current.state !== 'running' || !current.entries.includes(entry)) {
      clearInterval(timer);
      return;
    }
    const text = answer.slice(0, entry.text.length + 24);
    if (text.length < answer.length) {
      fake.changeEntry(current, entry, { text });
      return;
    }
    clearInterval(timer);
    fake.changeEntry(current, entry, { text, took: Date.now() - startedAt, ended: Date.now(), tokens: { input: 18_200, output: 640 } });
    const [next, ...queue] = current.queue;
    fake.setSession(current, { state: 'done', since: undefined, queue: current.held ? current.queue : queue });
    if (next && !current.held) fake.startTurn(current, next.text, next.sent, next.images);
  }, TICK_MS);
}
