# Alula 远程协议 v1

手机、平板（App）和电脑上的 Alula 之间的通信约定。电脑端是 `winc-remote`，App 在
[bitdan/alula-mobile](https://github.com/bitdan/alula-mobile)。

`examples/` 是示例消息，每条写着名字、由谁发出（`app` 或 `computer`）和内容，两个仓库的测试都要用。改格式时先改这里，再改两边的代码。

## 原则

- 会话只有一份，在电脑上。App 显示的是副本，断线后以电脑为准。
- App 和电脑可以同时用同一段会话，没有「谁在控制」的切换。
- 不直接暴露到公网。连接方式（局域网、Tailscale，以后的中继）不影响消息格式。
- 看不懂的字段忽略；看不懂的种类按本文说的方式降级，不能报错断开。

## 1. 连接

- WebSocket，路径 `/v1`，默认端口 27866，可以在设置里改。端口被占用时启动失败并说明，不自动换：
  配过对的设备记着端口。
- 电脑只接受来自这些地址的连接，其他的在握手前关闭：回环、`10/8`、`172.16/12`、`192.168/16`、
  `169.254/16`、`100.64/10`（Tailscale）、`fc00::/7`、`fe80::/10`。IPv4 映射的 IPv6 地址按 IPv4 判断。
- 带 `Origin` 头的升级请求一律拒绝，网页不能连。
- App 记着电脑的几个地址，同时去连，谁先完成加密握手就用谁，关掉其余的。
- 所有 WebSocket 消息都是二进制消息。收到文本消息就断开。

## 2. 加密

`Noise_IK_25519_ChaChaPoly_SHA256`，App 是发起方，电脑是响应方。

- 序言（prologue）是 ASCII 的 `alula-remote/1`。
- 电脑的静态公钥来自二维码；App 的静态密钥第一次启动时生成。**设备的身份就是它的静态公钥**，
  没有另外的令牌。
- 两边的私钥都要存在系统的安全存储里，不能进日志、备份和普通配置文件。
- 两条握手消息各占一个 WebSocket 消息，载荷都为空。握手 10 秒没完成就断开。
- 第一条握手消息可以被重放，所以电脑**收到第一条能解密的传输消息以前，不做任何事**：不回会话内容，
  不算设备上线，不顶掉同一设备的旧连接。
- 握手后，每个 WebSocket 消息是一条 Noise 传输消息，最长 65535 字节（含 16 字节校验）。解密失败就断开。

### 分段

解密后的第一个字节是标志，后面是内容：

| 标志 | 含义 |
|---|---|
| `0` | 一条 JSON 的最后一段，或唯一一段 |
| `1` | 后面还有 |

各段按顺序拼起来是一条 UTF-8 的 JSON。同一方向上不同消息的分段不交错。拼好后的上限：App 发出的
1 MiB，电脑发出的 4 MiB。超过就断开。没配对的连接只能发 4 KiB。

## 3. 配对

二维码的内容，也可以复制后粘贴到 App：

```text
alula://pair?v=1&k=<公钥>&s=<一次性密码>&a=<地址>,<地址>
```

- `k`：电脑的 32 字节静态公钥。`s`：16 字节随机数。都是不带填充的 base64url。
- `a`：`主机:端口`，按推荐顺序，IPv6 加方括号，最多 8 个。整体按 URL 规则转义。
- `s` 五分钟后过期，只能成功用一次；连续输错 5 次作废。关掉二维码窗口也作废。

App 扫到后先显示要连的地址，用户确认后才连接。握手后发 `pair`，成功后接着发 `hello`，不用重连。
没配对的公钥除了 `pair` 什么都不能发，否则回 `not_paired` 并断开。

设备的权限在**电脑上**决定，默认 `operate`：

| 权限 | 能做什么 |
|---|---|
| `read` | 看会话 |
| `operate` | 再加上发消息、停止、答复卡片、切换到不是全自动的权限模式 |
| `full_auto` | 再加上切换到全自动 |

撤销设备时，电脑立刻断开它，并把由它开启、还在全自动的会话切回各自的默认模式。

## 4. 消息

```json
{"t": "req", "id": "…", "op": "message.send", "args": {}}
{"t": "res", "id": "…", "ok": true, "data": {}}
{"t": "res", "id": "…", "ok": false, "error": {"code": "forbidden", "message": "…"}}
{"t": "event", "event": "entries", "data": {}}
```

- 请求只由 App 发出，事件只由电脑发出。
- 时间都是 Unix 毫秒。编号都是不透明的字符串，App 不解析。
- `error.message` 给开发者看，界面按 `code` 显示自己的文字。

### 不丢、不重

`id` 是 App 生成的 UUID。**重发时用原来的 `id`**。电脑按设备记着会改变状态的请求的结果（至少最近
200 条，且至少 24 小时内的），再收到同一个 `id` 时直接回上次的结果，不再执行；还在执行时等它做完再回。
这份记录只在内存里。

`hello` 返回的 `epoch` 在每次启动 Alula 时改变。App 对发出去但没收到答复的请求：

- `epoch` 没变：用原来的 `id` 重发。
- `epoch` 变了：不知道执行过没有，**不自动重发**，显示「可能没送达」，由用户决定重发还是删掉。

从来没发出去过的可以直接发。

### 先后

电脑按收到的顺序处理同一设备的请求。请求改变了会话时，先回答复还是先发事件不作保证。

## 5. 请求

标「改」的会改变状态，适用上面的去重。

| `op` | 改 | 权限 | `args` | `data` |
|---|---|---|---|---|
| `pair` | 改 | 未配对 | `secret` `name` `platform` | `access` |
| `hello` | | `read` | `protocol` `app` | 见下 |
| `ping` | | `read` | | |
| `session.open` | | `read` | `session` `gen`? `rev`? | 见「对话的同步」 |
| `session.close` | | `read` | `session` | |
| `session.before` | | `read` | `session` `gen` `before` | `entries` `more` |
| `entry.get` | | `read` | `session` `gen` `entry` | `entry` |
| `message.send` | 改 | `operate` | `session` `text` `when` | `as` |
| `turn.stop` | 改 | `operate` | `session` | |
| `card.answer` | 改 | `operate` | `session` `card` `answer` | |
| `mode.set` | 改 | 见第 3 节 | `session` `mode` | `mode` |
| `session.seen` | 改 | `read` | `session` | |
| `session.mute` | 改 | `read` | `session` `muted` | |

- `platform`：`android`、`ios`（含 iPad）。
- 没有的 `op` 回 `unknown_op`，连接保持。
- `session.mute` 只对这台设备生效。

### `hello`

配过对的连接第一条必须是它。`protocol` 是 App 支持的最高版本，电脑回两边都支持的最高版本；没有共同
版本时回 `unsupported_version`，带上 `min`、`max`，App 据此说明该更新哪一边。

```json
{"protocol": 1, "epoch": "…", "access": "operate",
 "computer": {"name": "WORK-PC", "version": "0.3.1030", "platform": "windows"},
 "sessions": []}
```

### `message.send`

- `when` 是 `queue`：空闲时马上发，正在回答时排队。是 `now`：正在回答时追加到这一轮。
- `as` 是实际的结果：`sent`、`queued` 或 `steered`。这家 Agent 不能追加时回 `not_possible`，不悄悄
  改成排队。
- 不影响电脑上输入框里的草稿和附件。
- 电脑上需要先确认一件事（例如没同意过的准备命令）时回 `needs_computer`。

### `card.answer`

`answer` 是下面之一，要和卡片的种类对得上：

```json
{"decision": "allow"}
{"decision": "deny", "feedback": "先别动数据库"}
{"answers": [{"options": [0, 2], "text": ""}]}
{"skip": true}
```

- `decision` 只能是卡片的 `decisions` 里列出的。`feedback` 只用于计划的 `deny`。
- `answers` 和卡片的 `questions` 一一对应，`options` 是选项的序号。
- 卡片已经处理过、换成了别的，回 `already_handled`。App 撤掉卡片，不当成出错。

## 6. 事件

| `event` | `data` | 什么时候 |
|---|---|---|
| `sessions` | `changed`：会话；`removed`：编号 | 列表里有变化 |
| `entries` | 见「对话的同步」 | 打开着的会话有变化 |
| `access` | `access` | 电脑上改了这台设备的权限 |
| `bye` | `reason`：`quit`、`disabled`、`revoked`、`replaced` | 电脑主动断开之前 |

- `replaced`：同一设备有了新连接，旧的让位。
- 收到 `revoked` 时，App 删掉这台电脑的全部本地内容。
- 没收到 `bye` 就断开，说明是网络问题或电脑休眠了，App 不能说成「Alula 已退出」。

## 7. 会话

```json
{"id": "s7", "record": "claude:3f0c…", "title": "修登录超时", "agent": "claude",
 "folder": "Winc", "branch": "fix/login", "state": "asking",
 "since": 1798012800000, "touched": 1798012860000,
 "mode": "default", "full_auto": false,
 "modes": [{"id": "default", "name": "默认", "full_auto": false}],
 "can": ["steer"], "queue": [{"text": "跑一下测试", "sent": "0d5c…"}], "cards": [], "muted": false}
```

- `id` 只在一个 `epoch` 里有效。`record` 跨启动不变，会话还没有记录时没有这一项。`epoch` 变了以后，
  App 用 `record` 把本地缓存和新的 `id` 对上，对不上的缓存删掉。
- `state`：`asking`、`failed`、`preparing`、`running`、`done`（答完还没看）、`idle`。不认识的按 `idle`。
- `agent`：`claude`、`codex`、`antigravity`。不认识的照原文显示。
- `since`：这一轮的开始时间，只在运行中有。`branch`：只有工作树任务有。
- `can`：这家 Agent 会的，现在只有 `steer`（途中追加）。`queue` 是排队的消息，`sent` 见第 8 节。
- `full_auto` 为真时，App 必须在列表和对话里都标出来。
- 打开的会话和没打开的，`cards` 都会随 `sessions` 事件送到，所以列表里能直接答。

### 卡片

```json
{"id": "c12", "kind": "command", "command": "cargo test", "folder": "F:/project/Winc", "reason": "",
 "decisions": ["allow", "allow_remember", "deny"], "remember": "always"}
```

| `kind` | 其他字段 |
|---|---|
| `command` | `command` `folder` `reason` |
| `files` | `reason` `files`：`path` `change`（`add`、`update`、`delete`）`diff` `cut` |
| `permissions` | `reason` `permissions`：`kind`（`network`、`read`、`write`）`path` |
| `tool` | `name` `detail` |
| `delegation` | `title` `text` `folder` `worktree` `mode` |
| `plan` | `text` |
| `question` | `questions`：`header` `question` `options`（`label` `description`）`multi` `other` |

- `decisions` 是 `allow`、`allow_remember`、`deny`、`cancel` 的子集，按显示顺序。`question` 没有。
- `remember`：`session`（这次会话）或 `always`（以后都允许），按钮上要写清是哪一种。
- **除了 `files` 的 `diff`，卡片的内容从不截断。** `diff` 每个文件最多 16 KiB，截断时 `cut` 是原来的字节数。
  放不下的卡片以 `kind` 为 `computer` 送出，只有 `text`，不能在 App 上答。
- 不认识的 `kind`：显示「请到电脑上处理」，不给按钮。

## 8. 对话的同步

一段对话是一串条目。电脑给每段会话一个递增的 `rev`，条目新增或改动时记下当时的 `rev`。

```json
{"id": "e41", "rev": 108, "kind": "agent", "text": "找到原因了……"}
{"id": "e42", "rev": 109, "kind": "tool", "text": "",
 "tool": {"title": "$ cargo test", "result": "退出码 0", "state": "ok", "detail": "…", "format": "output"}}
```

- `kind`：`user`、`agent`、`plan`、`note`、`tool`、`error`。不认识的按 `note` 显示 `text`。
- `tool.state`：`running`、`ok`、`failed`。`tool.format`：`output`、`diff`、`thinking`。
- `took`（毫秒）和 `tokens`（`input`、`output`）只在一轮的最后一条上有。
- `text` 最多 64 KiB，`tool.detail` 最多 16 KiB，按字符边界截断。截断时 `cut` 是原来的字节数，
  全文用 `entry.get` 取；全文超过 2 MiB 时仍会截断。
- 从 App 发出的提问带 `sent`，是那次 `message.send` 的 `id`。App 先显示自己发的，收到带同样 `sent` 的条目
  或排队项时换成它，不会显示两遍。
- 条目按 `id` 出现的顺序排列，新条目只加在末尾。

`gen` 标识这一串条目。回退、换成另一段历史等不只是「末尾新增或原地改动」的变化，都会换新的 `gen`。

### 打开

`session.open` 带上本地缓存的 `gen` 和 `rev`，电脑回：

```json
{"gen": "g3", "rev": 109, "reset": false, "more": true, "entries": []}
```

- `gen` 对得上：`reset` 为假，`entries` 是 `rev` 比 App 新的条目，按对话中的顺序。
- 对不上、没带，或落后太多：`reset` 为真，`entries` 是最后 50 条，App 丢掉这段会话原来的条目。
- `more` 表示前面还有，用 `session.before` 往前取，每次最多 50 条。

同时可以打开多段。打开后有变化就收到 `entries` 事件，直到 `session.close` 或断开。

### `entries` 事件

```json
{"session": "s7", "gen": "g3", "rev": 111, "reset": false,
 "entries": [], "append": [{"id": "e41", "base": 110, "rev": 111, "text": "再补一个测试。"}]}
```

- `append` 只用在流式回答：App 手里这一条的 `rev` 等于 `base` 时，把 `text` 接在后面。
- `base` 对不上时，用手里的 `gen` 和 `rev` 重新 `session.open`。
- `gen` 和手里的不一样而 `reset` 为假时，也重新打开。

电脑至少隔 80 毫秒才发一次，中间的变化合并。App 收得慢时不排队：等上一次写完，再按那时的状态算差别。

## 9. 保持连接

- App 在前台每 15 秒发一次 `ping`，5 秒没回就当断开，立刻重连。
- App 回到前台时马上 `ping`，2 秒没回就重连，不等退避。
- 重连间隔 0.5、1、2、4、8 秒，之后一直 8 秒；网络变化、回到前台和用户点重试时从头开始。
- 电脑 45 秒没收到任何消息就断开。
- App 进后台不用主动断开，系统会断。

## 10. 错误码

| `code` | 含义 |
|---|---|
| `bad_request` | 参数不对 |
| `unknown_op` | 没有这个请求，通常是版本低 |
| `unsupported_version` | 没有共同的协议版本 |
| `not_paired` | 设备没配对或已撤销 |
| `pair_failed` | 一次性密码不对、过期或用过；不说明是哪一种 |
| `forbidden` | 设备的权限不够 |
| `not_found` | 会话或条目不在了 |
| `already_handled` | 卡片已经处理过 |
| `not_possible` | 现在做不了，例如这家 Agent 不能追加 |
| `needs_computer` | 要在电脑上先确认 |
| `failed` | 做了但没成功，例如 Agent 启动不了 |

不认识的错误码按 `failed` 处理。

## 11. App 必须自己保证的

这几条电脑无法检查：

- 切换到全自动前，用指纹、面容或锁屏密码验证一次。
- 批准前，命令能完整展开看到；`diff` 被截断时说明只显示了一部分。
- 对话、草稿和待发消息的本地缓存要加密或放在系统保护的位置，解除配对时一起删掉。
- 推送以后另行约定，v1 没有。
