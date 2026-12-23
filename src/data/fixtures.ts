import { createRandom, pick } from './random';
import type { ChatItem, Session } from './types';

const QUESTIONS = [
  '重连以后偶尔会多出一条一样的消息，帮我看看为什么。',
  '把 `formatDuration` 改成支持小时，顺便补测试。',
  '这个报错是什么意思？\n\nthread main panicked at index out of bounds',
  '先别改代码，说说你打算怎么做。',
  'Why does the second request reuse the old session id?',
  '好，继续。',
  '列表滚动的时候有点卡，先量一下再改。\n\n我这边是 1200 段的会话，滚到中间开始掉帧，往上翻历史时更明显。',
  '测试过了吗？把失败的那条贴给我。',
];

const PARAGRAPHS = [
  '问题出在重连之后的补发：客户端把**没收到确认**的消息重新发了一遍，而服务端没有按编号去重，所以同一条会出现两次。',
  '我先看了调用链。`sendMessage` 在断线时把消息放进队列，重连后整个队列重放，但确认可能已经在路上了。',
  'The retry path never checks whether the acknowledgement arrived while the socket was closing, so the *same* message can be delivered twice.',
  '这里有两种改法：一种是服务端记住最近的编号，另一种是客户端重连后先问一遍状态。前一种改动小，也不会多一次往返。',
  '改完以后跑了相关测试，全部通过。没有动公开接口，所以调用的地方不用改。更多背景见 [重连说明](https://example.com/reconnect)。',
  '需要注意的是，窗口大小变化时会重新测量每一行，如果在这时插入新内容，滚动位置可能会偏一点点。',
];

const LISTS = [
  '- 给每条指令一个唯一编号\n- 服务端保留最近 256 个编号\n- 重复的直接返回上一次的结果',
  '1. 先复现问题\n2. 加一条会失败的测试\n3. 改 `queue.ts`，再跑一遍\n   - 只跑相关的测试\n   - 然后跑类型检查',
  '- [x] 断线重连\n- [x] 重复发送\n- [ ] 切到后台超过一小时',
];

const CODE = [
  '```ts\nexport function acknowledge(id: string): boolean {\n  if (seen.has(id)) return false;\n  seen.add(id);\n  if (seen.size > LIMIT) seen.delete(seen.values().next().value!);\n  return true;\n}\n```',
  '```rust\nfn apply(&mut self, command: Command) -> Result<Reply, Error> {\n    if let Some(reply) = self.recent.get(&command.id) {\n        return Ok(reply.clone()); // Already handled: answer again, run nothing. This line is long on purpose.\n    }\n    self.run(command)\n}\n```',
  '```bash\npnpm test -- queue\npnpm typecheck\n```',
];

const EXTRAS = [
  '> 这条规则只对同一台设备生效，换一台设备会重新编号。',
  '| 情况 | 以前 | 现在 |\n| --- | --- | --- |\n| 断线重发 | 两条 | 一条 |\n| 切后台 | 丢失 | 补齐 |',
];

const TOOLS = [
  { name: 'Bash', title: 'pnpm test -- queue', line: '✓ tests/queue.test.ts > keeps order after reconnect (3 ms)' },
  { name: 'Read', title: 'src/transport/queue.ts', line: '  const pending = this.queue.filter((entry) => !entry.acknowledged);' },
  { name: 'Edit', title: 'src/transport/queue.ts', line: '+  if (this.seen.has(entry.id)) return this.replies.get(entry.id);' },
  { name: 'Grep', title: 'acknowledge\\(', line: 'src/transport/socket.ts:118:    this.queue.acknowledge(message.id);' },
];

export function makeReply(random: () => number, sections: number): string {
  const parts: string[] = [];
  for (let index = 0; index < sections; index += 1) {
    if (random() < 0.35) parts.push(`${random() < 0.5 ? '##' : '###'} ${pick(random, ['原因', '改动', '接下来', 'What changed', '验证'])}`);
    parts.push(pick(random, PARAGRAPHS));
    const roll = random();
    if (roll < 0.3) parts.push(pick(random, LISTS));
    else if (roll < 0.55) parts.push(pick(random, CODE));
    else if (roll < 0.65) parts.push(pick(random, EXTRAS));
  }
  return parts.join('\n\n');
}

export function makeToolFields(random: () => number) {
  const tool = pick(random, TOOLS);
  const lines = 3 + Math.floor(random() * 60);
  const output = Array.from({ length: lines }, (_, index) => `${String(index + 1).padStart(3)}  ${tool.line}`).join('\n');
  return { name: tool.name, title: tool.title, output };
}

export function makeItems(sessionId: string, count: number, seed: number): ChatItem[] {
  const random = createRandom(seed);
  const items: ChatItem[] = [];
  const nextId = () => `${sessionId}:h${items.length}`;
  while (items.length < count) {
    items.push({ id: nextId(), kind: 'user', text: pick(random, QUESTIONS), quotes: [] });
    const rounds = 1 + Math.floor(random() * 3);
    for (let round = 0; round < rounds; round += 1) {
      const tools = Math.floor(random() * 3);
      for (let index = 0; index < tools; index += 1) {
        items.push({ id: nextId(), kind: 'tool', ...makeToolFields(random), status: random() < 0.1 ? 'error' : 'ok' });
      }
      items.push({
        id: nextId(),
        kind: 'assistant',
        text: `${makeReply(random, 1 + Math.floor(random() * 3))}`,
        status: 'done',
      });
    }
  }
  return items;
}

export function makeSessions(): Session[] {
  const make = (id: string, title: string, repo: string, agent: Session['agent'], count: number, seed: number): Session => ({
    id,
    title,
    repo,
    agent,
    status: 'idle',
    items: makeItems(id, count, seed),
    quotes: [],
    queue: [],
  });
  return [
    make('long', '重连后消息重复（1200 段）', 'alula', 'Claude', 1200, 1),
    make('medium', '整理设置页的保存逻辑', 'alula-mobile', 'Codex', 120, 2),
    make('short', '解释一段报错', 'playground', 'Antigravity', 6, 3),
  ];
}
