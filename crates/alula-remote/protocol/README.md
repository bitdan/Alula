# Alula 远程协议 v3

手机、平板（App）和电脑上的 Alula 之间的通信约定。电脑端是 `alula-remote`，App 是
[`mobile-android/`](../../../mobile-android/README.md) 和 [`mobile-ios/`](../../../mobile-ios/README.md)。

`examples/` 是示例消息，每条写着名字、由谁发出（`app` 或 `computer`）和内容，两边的测试都要用。
`examples/noise.json` 不一样，是用固定密钥算出来的握手和分段，见第 2 节。改格式时先改这里，再改两边的代码。

`behavior/` 是 App 的行为用例：断线、重连、重发、合并条目这些规则，写成一步一步的操作和应该得到的结果，安卓和 iOS
原生版的测试读同一份，见 [`behavior/README.md`](behavior/README.md)。电脑端不用它。

## v3 下行二进制消息

hello 请求和成功答复的 capabilities 可分别声明 protobufAppend 和 zstd，值为 true 才启用，按当前控制连接独立取交集。握手本身、上行、文件通道及媒体字节保持原格式。能力未协商时收到对应编码须断开。分段和 Noise 不变，先编码、按需压缩，再分段加密。

- 拼接后的首字节为 FF 时，第二字节为标志。01 为 [TextAppend](stream.proto)，02 为 Zstd 压缩的 JSON，03 为 Zstd 压缩的 TextAppend。其他值非法。无 FF 前缀仍为 JSON。
- TextAppend 只表示 entries 的单条普通正文追加。外层 session、gen、rev 原样，reset=false，entries=[]，append 只有 id、base、rev（取 entry_rev）、text。所有字段按编号升序各一次，整数为最短 varint，最大 2^53−1，字符串为严格 UTF-8。附带截断、工具详情、完整条目或合批时仍用 JSON。
- 原始负载至少 1024 字节才试 Zstd 等级 1，含头至少节省 32 字节才发送。每条独立一个带内容长度、无字典的标准帧。拒绝尾随数据、未知长度、解压长度不符或超过 4 MiB。批量 JSON 解压后仍限单段。握手、心跳、文件内容不压缩。
- 两个手机端通过相同的共享样例检查字节。字段修改后运行 generate.mjs 更新三端。

## 桌面应用更新

`desktop.update` 是当前连接的一次性请求，不进离线队列。参数 action 为 status（读取）、check（检查）、prepare（下载并校验）、restart（退出安装并重启应用）。target 为用户确认的版本号，前两项传空串。仅可开全自动的设备能 prepare、restart。电脑只接受自身更新器找到的版本，重启前重新核对版本、权限、前后台任务和退出条件。忙时拒绝，不预约。

答复 current、target、state、progress（百分比字符串）、notes 均为字符串。state 为 off、idle、checking、latest、found、downloading、ready、busy、restarting、failed 或 manual。检查和下载期间查询 status。只在本次确认的版本准备好时发一次 restart。断线按原有连接策略自动重连，重新读取 current 与目标核对，断线本身不代表成功。

## 原则

- 会话只有一份，在电脑上。App 显示的是副本，断线后以电脑为准。
- App 和电脑可以同时用同一段会话，没有「谁在控制」的切换。
- 不直接暴露到公网。连接方式（局域网、Tailscale，以后的中继）不影响消息格式。
- 同一协议版本内，忽略未知的可选字段。未知种类按各节约定处理。

## 版本策略

只维护 [wire.json](wire.json) 定义的当前协议。配对和握手拒绝其他版本，提示更新对应的一端。协议变更直接更新三端和共享样例，不保留旧路径、字段别名或跨版本回退。破坏性变更同步提升协议版本。

同一版本内仍要按连接协商编码和批量能力，按设备权限、Agent 能力和会话状态显示入口。未声明的能力不能使用，也不能静默丢弃图片、工作树或 Issue 等用户输入。

改格式先改本目录的约定和示例，改重连、重发或合并规则先更新 [行为用例](behavior/README.md)。在同一个 PR 中同步 Rust、Kotlin 和 Swift。两个 App 的测试都要覆盖每条共享示例。

三端需同步更新。升级通信版本不清空本地配对、回执和互传记录。

## 生成协议常量

版本、连接路径、配对前缀、协商能力名及批量上限由 [wire.json](wire.json) 统一定义。在仓库根目录运行 `node crates/alula-remote/protocol/generate.mjs` 更新 Rust、Kotlin、Swift，附加 `--check` 检查生成结果。同一脚本从 stream.proto 生成 TextAppend 的 Rust 编码和双端读取代码。其他消息字段仍由各端编码。

## 流式追加事件的编码比较

在仓库根目录运行 `node crates/alula-remote/protocol/compare.mjs`（需要 protoc）。样本取自 conversation.json 的第一条非空 append，重复正文 1、16、256 次，其他字段不变。单位为字节。

| UTF-8 正文 | 紧凑 JSON | MessagePack | Protobuf |
| ---: | ---: | ---: | ---: |
| 21 | 179 | 122 | 62 |
| 336 | 494 | 439 | 380 |
| 5376 | 5534 | 5479 | 5420 |

MessagePack 按原键名和最短整数编码计算长度。Protobuf 用 protoc 编码，省略默认值与空数组。短消息节省的比例更大。这里只比较未压缩的单事件大小，不含分段和加密开销，未测编解码耗时。append-sample.proto 仅用于对比。实际下行追加使用 stream.proto。

在仓库根目录用 Node 24 和 protoc 运行 `node crates/alula-remote/protocol/stream-vectors.mjs --check`，核对 [三种编码样例](examples/stream.json) 解压后的内容。去掉 `--check` 重新生成样例。短追加的紧凑 JSON 为 169 字节，带标志的 Protobuf 为 35 字节。重复 110 次的正文对应 JSON 为 1259 字节，压缩 JSON 为 151 字节，压缩 Protobuf 为 55 字节。均不含分段和加密开销。

## 1. 连接

- WebSocket，路径 `/v3`（互传的文件和对话里的图片是 `/v3/files`，见第 12、14 节），默认端口 27866，可以在设置里改。端口被占用时启动失败并说明，不自动换：
  配过对的设备记着端口。
- 电脑只接受来自这些地址的连接，其他的在握手前关闭：回环、`10/8`、`172.16/12`、`192.168/16`、
  `169.254/16`、`100.64/10`（Tailscale）、`fc00::/7`、`fe80::/10`。IPv4 映射的 IPv6 地址按 IPv4 判断。
- 网页不能连：升级请求带 `Origin` 时，只有它正好是 `http://` 加上 `Host`、而且 `Host` 是「IP:端口」才接受，其他
  一律拒绝。App 用 IP 地址连接。
- App 记着电脑的几个地址，同时去连，谁先完成加密握手就用谁，关掉其余的。地址先来自配对链接，连上以后由电脑更新，
  见第 3 节的「地址的更新」。
- 所有 WebSocket 消息都是二进制消息。收到文本消息就断开。
- 还没打招呼的连接，每个来源地址最多 8 个、一共最多 32 个，再多的直接关闭。

## 2. 加密

`Noise_IK_25519_ChaChaPoly_SHA256`，App 是发起方，电脑是响应方。

- 序言（prologue）是 ASCII 的 `alula-remote/1`。
- 电脑的静态公钥来自二维码；App 的静态密钥第一次启动时生成。**设备的身份就是它的静态公钥**，
  没有另外的令牌。
- 两边的私钥都要存在系统的安全存储里，不能进日志、备份和普通配置文件。
- 两条握手消息各占一个 WebSocket 消息，载荷都为空，不为空就断开。从连上到电脑收到第一条传输消息，
  超过 10 秒就断开。
- 第一条握手消息可以被重放，所以电脑**收到第一条能解密的传输消息以前，不做任何事**：不回会话内容，
  不算设备上线，不顶掉同一设备的旧连接。
- 握手后，每个 WebSocket 消息是一条 Noise 传输消息，最长 65535 字节（含 16 字节校验）。解密失败就断开。

### 分段

解密后的第一个字节是标志，后面是内容：

| 标志 | 含义 |
|---|---|
| `0` | 一条消息的最后一段，或唯一一段 |
| `1` | 后面还有 |

各段按顺序拼起来是 UTF-8 JSON 或已协商的下行二进制消息。一段可能在一个字的中间断开，要拼完再解码。同一方向上不同消息的
分段不交错。拼好后的上限：App 发出的 1 MiB，电脑发出的 4 MiB。没配对的连接只能发 4 KiB。

这些情况直接断开：超过上限、标志不认识、标志是 `1` 而内容为空、拼好后无法按协商格式解码。

`examples/noise.json` 里有两边的私钥、临时私钥、两条握手消息、握手哈希，和加密好的几条消息，字节都写成
十六进制。照着它的密钥重算一遍，结果应该完全一样。里面的私钥是公开的，只能用在测试里。

## 3. 配对

二维码的内容，也可以复制后粘贴到 App：

```text
alula://pair?v=3&k=<公钥>&s=<一次性密码>&a=<地址>,<地址>
```

- `k`：电脑的 32 字节静态公钥。`s`：16 字节随机数。都是不带填充的 base64url。
- `a`：`主机:端口`，按推荐顺序，IPv6 加方括号，最多 8 个。按 URL 规则转义，App 先还原再按逗号分开。
- `v`：链接的版本，只接受 3。遇到更低版本提示更新电脑，遇到更高版本提示更新 App，不看其他参数对不对；没有 `v` 时当成损坏的链接。
- `s` 五分钟后过期，只能成功用一次；一共输错 5 次作废，不管是谁输的。关掉二维码窗口也作废。

App 扫到后先显示要连的地址，用户确认后才连接。握手后发 `pair`，成功后接着发 `hello`，不用重连。
没配对的公钥除了 `pair` 什么都不能发，否则回 `not_paired` 并断开。没配对的连接最多留 60 秒，输错 5 次
也断开。

- 配过对的设备再发 `pair`，不看 `secret`，直接回它现在的权限。App 没收到配对的答复时，可以重连再发一次。
- 最多配对 32 台。超过或电脑没能存下设备时回 `failed`，这时 `s` 还能用。

设备的权限在**电脑上**决定，默认 `full_auto`，配对时可以改小：

| 权限 | 能做什么 |
|---|---|
| `read` | 看会话、剩余额度和对话里的图片，它改了哪些文件、改了什么，做到哪一步，后台任务的输出，开过的 PR 和它的检查结果、评审意见，以及和电脑互传（第 12 节） |
| `operate` | 再加上看会话目录里的文件、看电脑上有哪些文件夹、在里面新建对话、从 Issue 新建、发消息和图片、停止回答和后台任务、答复卡片、换模型、切换到不是全自动的权限模式，推送分支和开 PR、把检查结果和评审意见交给 Agent、回退对话、移除工作树 |
| `full_auto` | 再加上切换到全自动 |

App 收到不认识的权限时按 `read`。

看差异只要 `read`：改动是会话的一部分，对话里的工具块本来就带着差异。看文件要 `operate`：目录里有对话从没提到过的
内容，例如 `.env`，而能发消息的设备本来就能让 Agent 把它读出来，所以没有多给什么。

看计划、子代理、后台任务的输出和 PR 也只要 `read`：它们说的是这段会话在做什么，后台任务的输出和对话里工具块的 `detail` 是同一类
内容，PR 的链接也是从对话里认出来的。停止后台任务要 `operate`，和停止回答一样：它结束电脑上正在运行的程序。

撤销设备时，电脑立刻断开它，并把由它开启、还在全自动的会话切回各自的默认模式。已经选着那个全自动模式、它又
选了一次的不算它开启的；后来在电脑上或由别的设备换过模式的也不算。哪台设备开的和会话的权限模式存在一起，重启、
关掉再打开远程控制以后撤销，以及会话没有打开、只在历史记录里时，也一样切回。

- 切换到全自动时先存下是谁开的，存不下就不切换，回 `failed`。
- **降低设备的权限不会切回它以前开的全自动**，只是以后不能再开；要切回就撤销设备，或者逐段换模式。电脑上会
  说明还有几段。
- 撤销时会话的权限存不下，电脑先不撤销，把设备改成 `read`，由用户再撤销一次。

### 地址的更新

电脑换了地址不用重新扫码：`hello` 的答复里有电脑现在的 `addresses`，连着的时候变了再发 `addresses` 事件。写法、次序和上限
与配对链接的 `a` 相同，是现在的全部地址，不是差别。

- 电脑一个地址也没找到、只监听回环，或刚启动还没查好时，不带这个字段，也不发事件；从不发空的。
- App 只从握手过的连接上收地址，格式和配对链接一样检查，不合格的去掉。没有这个字段，或去掉以后一个不剩时，存着的地址不变。
- 新列表里的都存下，按列表的次序排在前面。这次连通用的地址一定留着：它可能是电脑自己不知道的，例如代理软件内置的
  Tailscale。
- 以前有、列表里没有的也留着，不因为没列出就删：电脑可能不知道自己的这个地址，在外面又只有它能用。用不了的地址只是多试
  一次，不碍事。
- 一共最多 8 个，超过时才丢。先从不在新列表里的开始：先丢局域网的，再丢 Tailscale 的（`100.64.0.0/10`、
  `fd7a:115c:a1e0::/48`）；同类里先丢没连通过的，再丢最旧的。还放不下才从新列表的末尾丢。
- 重新扫同一台电脑的码时也是合并：链接里的排在前面，原来的留着。

## 4. 消息

```json
{"t": "req", "id": "…", "op": "message.send", "args": {}}
{"t": "res", "id": "…", "ok": true, "data": {}}
{"t": "res", "id": "…", "ok": false, "error": {"code": "forbidden", "message": "…"}}
{"t": "event", "event": "entries", "data": {}}
```

- 请求只由 App 发出，事件只由电脑发出。
- v3 控制连接在每次 hello 时协商能力。App 在 args 中发送 `"capabilities":{"eventBatch":32}`，电脑在成功答复的 data 中返回同名对象，取双方上限的较小值。
  eventBatch 为正整数，1 表示只发单条。缺失或非法值按 1 处理，App 收到超出报价的答复也按 1 处理。未知能力忽略。只对当前控制连接生效，重连重新协商，不改变 v3 版本要求。
  电脑可把同一轮的 `sessions`、`progress`、`entries` 按原顺序封装成
  `{"t":"batch","messages":[{"t":"event","event":"sessions","data":{}},{"t":"event","event":"entries","data":{}}]}`。
  每包至少 2 条，最多为协商上限（最高 32 条），整个 JSON 放在单个分段内（最多 65518 字节）。放不下的大事件单独按原规则分段。
  手机先校验整包，只允许事件，不允许嵌套或夹带答复，违规断开。未知事件仍按原规则忽略。
  请求、答复、权限变化、撤销与文件传输不入包。流式变化按最新状态计算增量，不跳过有顺序依赖的追加。
- 绝对时间统一用 UTC Unix 毫秒整数，显示时才转换为系统本地时间。时长按字段注明的单位传递，连接和重试超时用单调时钟计时。编号都是不透明的字符串，App 不解析。
- `error.message` 给开发者看，界面按 `code` 显示自己的文字。
- 电脑忽略 `t` 不是 `req` 的消息，和 `id` 缺失、为空或超过 128 字节的请求。

### 不丢、不重

`id` 是 App 生成的 UUID。**重发时用原来的 `id`**。电脑按设备记着会改变状态的请求的结果（至少最近
完成的 200 条，以及过去 24 小时完成的结果，按完成顺序最多留 10000 条），再收到同一个 `id` 时直接回上次的结果，不再执行；还在
执行时等它做完再回。正在执行的请求单独保留，不占已完成结果的名额。除以下消息回执外，这份记录只在内存里。

`message.send` 另按配对设备和请求编号保存回执。交给 Agent 前先落盘，写不进去就拒绝；
结束后更新为接收方式或错误码，再答复。只存编号、时间和状态，不存正文、路径和图片。
同一编号重复请求返回已知结果，即使服务重启或原会话已关闭也不再次执行。
只有开始记录时无法判断是否已执行，重复请求返回 `already_handled`。每台设备保留最近 200 条及
24 小时内的记录，最多 10000 条，撤销设备时清除。回执代表电脑已接收，不保证 Agent 已完成。

`hello` 的答复新增可选的 `accepted`、`rejected` 字符串数组，分别是本设备最近 200 条记录中已接收、
已拒绝的消息编号。App 在重发前按原编号核对已发消息，已接收的移出发件箱，已拒绝的标为失败。
缺少字段或编号不能推断未执行。下面的重发规则只适用于尚未核实的请求。

- 交给会话以前就拒绝的（权限不够、参数不对、会话不在了、卡片已经没了、图片不全）没有执行，不记。
- 收到过答复的请求已经结束，出错的也一样。用户点「重试」是新的请求，用新的 `id`。

`hello` 返回的 `epoch` 在每次启动远程服务时改变：重启 Alula，或关掉远程控制再打开。App 对发出去但没收到
答复的请求：

- `epoch` 没变时，已发出的 `message.send` 只在创建后的 24 小时内用原来的 `id` 自动重发。
  按发件箱保存的 UTC 毫秒判断，创建时间无效、系统时间回拨到创建之前或已满 24 小时，都按「可能没送达」处理。
  停止、卡片答复等即时操作从首次请求按单调时钟计时，只在 30 秒内重发，已发出的请求仍可等待答复。
- `epoch` 变了：不知道执行过没有，**不自动重发**，显示「可能没送达」，由用户决定重发还是删掉。

从来没发出去过的可以直接发。

### 先后

电脑按收到的顺序处理同一设备的请求，但不等上一个做完，所以答复的先后不一定和请求一样，按 `id` 对应。请求
改变了会话时，先回答复还是先发事件不作保证。同一设备等着答复的请求最多 32 个，再多的电脑先不读。

## 5. 请求

标「改」的会改变状态，适用上面的去重。

| `op` | 改 | 权限 | `args` | `data` |
|---|---|---|---|---|
| `pair` | 改 | 未配对 | `secret` `name` `platform` | `access` |
| `hello` | | `read` | `protocol` `app` `address`? `transfer`? `capabilities`? | 见下 |
| `ping` | | `read` | `background`? | |
| `desktop.update` | | `read`，安装需 `full_auto` | `action` `target` | 见「桌面应用更新」 |
| `session.open` | | `read` | `session` `gen`? `rev`? `progress`? | 见「对话的同步」和「进度」 |
| `session.close` | | `read` | `session` | |
| `session.before` | | `read` | `session` `gen` `before` | `entries` `more` |
| `entry.get` | | `read` | `session` `gen` `entry` | `entry` |
| `image.put` | | `operate` | `image` `size` `at` `data` | `have` |
| `message.send` | 改 | `operate` | `session` `text` `when` `images`? | `as` |
| `turn.stop` | 改 | `operate` | `session` | |
| `queue.next` | 改 | `operate` | `session` | |
| `card.answer` | 改 | `operate` | `session` `card` `answer` | |
| `mode.set` | 改 | 见第 3 节 | `session` `mode` | `mode` |
| `session.options` | | `read` | `session` | 见「选项」 |
| `model.set` | 改 | `operate` | `session` `model`? `effort`? | |
| `start.options` | | `operate` | | 见「选项」 |
| `folder.list` | | `operate` | `path`? | 见下 |
| `issue.list` | | `operate` | `project` `repo`? `search`? | 见「从 Issue 新建」 |
| `issue.get` | | `operate` | `project` `repo`? `issue` | 同上 |
| `changes.list` | | `read` | `session` | 见「改动和文件」 |
| `changes.diff` | | `read` | `session` `path` | 同上 |
| `file.read` | | `operate` | `session` `path` | 同上 |
| `task.output` | | `read` | `session` `task` `mark`? | 见「后台任务」 |
| `task.stop` | 改 | `operate` | `session` `task` | |
| `pull.list` | | `read` | `session` | 见「PR」 |
| `pull.ready` | | `operate` | `session` | 见「开 PR」 |
| `pull.write` | 改 | `operate` | `session` `mark` | 同上 |
| `pull.create` | 改 | `operate` | `session` `mark` `title` `body` `base` `draft` | 同上 |
| `pull.checks` | | `read` | `session` `url` | 见「检查结果和评审意见」 |
| `pull.hand` | | `operate` | `session` `mark` `what` | 同上 |
| `pull.send` | 改 | `operate` | `session` `hand` | 同上 |
| `session.start` | 改 | `operate`，见下 | `project` `agent` `text` `model`? `effort`? `mode`? `worktree`? `images`? `issue`? `reuse`? | `session` |
| `session.carry` | 改 | `operate` | `session` `agent` | `session` |
| `session.fork` | 改 | `operate` | `session` `gen`? `entry`? | `session` |
| `session.revert` | 改 | `operate` | `session` `gen` `entry` | 见「回退对话」 |
| `tree.check` | | `operate` | `session` | 见「移除工作树」 |
| `tree.remove` | 改 | `operate` | `session` `mark` `delete_branch` | 同上 |
| `session.pin` | 改 | `operate` | `session` `pinned` | |
| `session.unread` | 改 | `operate` | `session` `unread` | |
| `session.rename` | 改 | `operate` | `session` `name` | |
| `session.archive` | 改 | `operate` | `session` `warned` | |
| `session.delete` | 改 | `operate` | `session` `forever` `warned` | |
| `quota.get` | | `read` | | 见「剩余额度」 |
| `archive.list` | | `read` | | 见「已归档的会话」 |
| `archive.preview` | | `read` | `record` | 见「已归档的会话」 |
| `archive.restore` | 改 | `operate` | `record` | `session` |
| `archive.delete` | 改 | `operate` | `record` `forever` | |
| `session.seen` | 改 | `read` | `session` | |
| `session.mute` | 改 | `read` | `session` `muted` | |
| `transfer.list` | | `read` | `peer`? `before`? | 这几个见第 12 节 |
| `transfer.text` | | `read` | `item` `to` `text` `replyTo`? | `item` |
| `transfer.offer` | | `read` | `item` `to` `name` `size` `sha256` `asFile`? | `item` |
| `transfer.cancel` | | `read` | `item` | `item` |
| `transfer.finish` | | `read` | `item` `why`? | `item` |
| `transfer.put` | | `read` | `item` | `have` |
| `transfer.get` | | `read` | `item` `at` | `have` |
| `media.get` | | `read` | `session` `gen` `entry` `image` `size` | 见第 14 节 |

- `platform`：`android`、`ios`（含 iPad）。
- `media.get` 只能在单独的连接上发，见第 14 节。
- 没有的 `op` 回 `unknown_op`，连接保持。
- `session.mute` 只对这台设备生效。
- `transfer.` 开头的会改变状态，但有自己的去重办法，所以没有标「改」。

### `hello`

配过对的连接第一条必须是它，在它之前发别的（除了 `pair`）回 `bad_request`。双方只接受整数 3。App 必须在进入在线状态前检查成功答复的 protocol，低于 3 提示更新电脑，高于 3 提示更新 App。电脑遇到其他版本时回 `unsupported_version`，带上 `min`、`max`，App 据此说明该更新哪一边。回 `not_paired` 说明这台设备
已经撤销，和收到 `bye` 的 `revoked` 一样处理。

`address` 是 App 这次连通用的地址，写法和配对链接的 `a` 里的一个相同。电脑只用它显示这台设备经局域网还是 Tailscale 连着：代理软件
转发进来的连接，电脑看到的来源都是 `127.0.0.1`，分不出来。没有或看不懂时按来源地址判断，来源是回环就不写。

```json
{"protocol": 3, "capabilities": {"eventBatch": 32, "protobufAppend": true, "zstd": true}, "epoch": "…", "access": "operate",
 "computer": {"name": "WORK-PC", "version": "0.3.1030", "platform": "windows"},
 "addresses": ["192.168.1.20:27866", "100.101.2.3:27866"],
 "present": false, "images": {"count": 6, "bytes": 2097152}, "archive": true,
 "files": true, "progress": true, "finish": true,
 "transfer": {"bytes": 2147483648, "text": 65536, "window": 8388608}, "sessions": []}
```

- `addresses`：电脑现在的地址，见第 3 节的「地址的更新」。可能没有。

- `images`：能随消息发图片，一条消息最多 `count` 张，每张最多 `bytes` 字节。
- `archive` 为真时能看已归档的会话（`archive.list`）。
- `files` 为真时能看改动和文件（`changes.list`、`changes.diff`、`file.read`）。
- `progress` 为真时能看进度（`session.open` 的 `progress`、`task.output`、`task.stop`）和 PR（`pull.list`）。
- `finish` 为真时能做收尾：开 PR、看检查结果和评审意见、回退对话、移除工作树。
- `transfer`：能互相发文字和文件，见第 12 节。
- `present`：有人正在用电脑上的 Alula，见第 11 节。没有时按假。
- `sessions` 是全部会话，先后没有含义：开着的，和历史记录里最近用过、没归档的最多 100 段，收藏的都在。`computer.platform`：`windows`、`macos`、`linux`。
- 会话加起来太大时，放不下的 `cards` 和 `queue` 先是空的，紧接着用 `sessions` 事件补上。

### `message.send`

- `when` 是 `queue`：空闲时马上发，正在回答时排队。是 `now`：正在回答时追加到这一轮。
- `as` 是实际的结果：`sent`、`queued`、`held`（排进了队伍，但队伍停着，见第 7 节的 `held`）或 `steered`。
  不认识的按 `queued` 处理。这家 Agent 不能追加时回 `not_possible`，不悄悄
  改成排队。
- 不影响电脑上输入框里的草稿和附件。
- 电脑上需要先确认一件事（例如没同意过的准备命令）时回 `needs_computer`。
- `images` 是用 `image.put` 传完的图片的编号，按显示的顺序，不能重复。`text` 不能为空，只发图片时 App 替用户写一句。
- 有一张电脑上没有或没传完时回 `image_missing`，什么都没发。App 把图片重新传完，再用**原来的 `id`** 发一次。
- 由它产生的条目带着 `images`，见第 14 节。

### `image.put`

把一张图片分块传给电脑，传完再用 `message.send` 或 `session.start` 发出。

```json
{"image": "5f0e…", "size": 48213, "at": 0, "data": "/9j/4AAQ…"}
```

- 只收 JPEG。App 先缩小、压缩，去掉位置等 EXIF 信息；电脑会核对内容，长和宽最多 8192 像素。
- `image` 是 App 生成的编号，和请求的 `id` 一样最长 128 字节。`size` 是整张的字节数，`at` 是这一块从第几个字节开始，
  `data` 是带填充的 base64，一块最多 256 KiB（解码后）。
- `have` 是电脑现在有这张图片开头的多少字节，等于 `size` 就是传完了。`at` 正好接在后面的才收下，别的不收，只回
  `have`，App 从那里接着传。所以同一块可以重发，断线重连后先从 0 发一块，就知道该从哪里继续。
- 可以不等答复就接着发下一块，但不要一次发太多：后面的停止、答复卡片要排在它们之后。建议每块 30 KiB，最多 4 块
  没答复。
- 太大、`size` 和以前说的不一样、传完了却不是完整的 JPEG 时回 `bad_request`，这张图片作废。
- 电脑只在内存里留着还没发出的图片：每台设备最多 `count` 张，再传新的就丢掉最早的；10 分钟没有动静、撤销设备、
  重启时也丢掉。随消息发出时才写成文件，文件名由电脑定。

### 选项

`session.options` 说这段会话能换成哪些模型：

```json
{"models": [{"id": "opus", "name": "Opus", "detail": "适合复杂的工作",
             "efforts": [{"id": "high", "name": "高"}]}],
 "model": "opus", "effort": "high"}
```

- `model`、`effort` 是现在选的，不知道时没有。`efforts` 是这个模型能选的思考强度，不能选时是空的。
- `models` 可能是空的：Agent 启动以后才给出列表。App 说明正在加载，过一会儿再问。

`start.options` 说新建对话时能选什么：

```json
{"projects": [{"path": "F:\\project\\Winc", "name": "Winc"}],
 "agents": [{"id": "claude", "missing": false, "models": [], "model": "opus", "effort": "high",
             "modes": [{"id": "default", "name": "默认", "full_auto": false}], "mode": "default"}],
 "agent": "claude", "worktree": true, "images": true, "issues": true}
```

- `projects` 是电脑上开着的和以前用过的文件夹，最近用过的在前，最多 50 个。`agent` 是平时用的那家，各家的 `model`、
  `effort` 和 `mode` 也是平时用的。
- `missing` 为真时电脑上没装这家 Agent，不能选。这时 `help` 是一句说明，写着要在哪台电脑上做什么，照原文显示。
- `worktree` 为真时，`session.start` 能选在新工作树里做。
- `reuse` 为真时，`session.start` 可以传 `reuse`（已有工作树对话的会话编号字符串），`project` 仍传原项目路径。新对话共享文件和分支，不复制消息。与 `worktree: true`、`issue` 互斥。源会话失效、工作树已变或有任务在运行时拒绝，不回退到项目目录。旧电脑不声明能力时不可发送。
- `images` 为真时，`session.start` 能带图片，张数和大小的上限在 `hello` 的 `images` 里。
- `issues` 为真时能从 Issue 新建，见「从 Issue 新建」。
- `models`、`modes` 是空的：要启动以后才知道，用它的默认，开始以后再换。

### `folder.list`

选在哪个文件夹里新建对话时，逐层列出子文件夹：

```json
{"path": "F:\\project", "parent": "F:\\",
 "folders": [{"path": "F:\\project\\Winc", "name": "Winc"}], "more": false}
```

- 没有 `path` 时列最上面一层：主目录和各个盘，答复里也没有 `path`。有 `path` 而没有 `parent` 时，上一层就是它。
- `path` 原样用收到过的，App 不自己拼。只有文件夹，没有文件，不含隐藏的；最多 500 个，没列全时 `more` 为真。
- 只能看电脑本机盘上的。不在了、读不了或不是本机的回 `not_found`。

### 从 Issue 新建

选一个 GitHub 上的 Issue，看过内容、写好要求，在新工作树里让 Agent 处理。都要 `operate`：它们只在新建对话时有用。电脑用自己的 `gh` 去查，
可能要几秒，App 要有进行中的样子。只读，不评论也不关闭。

`issue.list` 列出项目 `project`（写法和 `session.start` 的一样）的 GitHub 仓库和其中一个里开着的 Issue：

```json
{"repos": ["bitdan/Alula", "DEEIX-AI/Winc"], "repo": "DEEIX-AI/Winc",
 "issues": [{"number": 2933, "title": "支持指定 UI 的行高", "labels": ["area: settings"], "at": 1798278933000}],
 "more": false}
```

- `repo` 只能是 `repos` 里的，没说时是自己的那个。App 让用户在 `repos` 里选，不自己换。
- `search` 不空时去 GitHub 上搜，没有时是最新的。最多 50 个，没列全时 `more` 为真。`at` 是最近更新的时刻，不知道时没有。
- 这个仓库没列出来时没有 `issues` 和 `more`，有 `stop`，用户仍能换一个仓库；连有哪些仓库都不知道时只有 `stop`。

`issue.get` 读一个，`issue` 是编号、`#编号` 或 `https://github.com/<owner>/<repo>/issues/<数字>`，链接里的仓库也要是这个项目的：

```json
{"mark": "9a0c…", "repo": "DEEIX-AI/Winc", "number": 2933, "url": "https://github.com/DEEIX-AI/Winc/issues/2933",
 "title": "支持指定 UI 的行高", "author": "li", "state": "open", "text": "现在的行高太小。", "comments": 2,
 "ask": "处理这个 Issue。……", "branch": "agent/issue-2933-ui"}
```

- **标题、正文和标签是别人写的，只当文字显示**，不解析 Markdown 和里面的链接。看不见的字符电脑已经去掉，太长的已经截断并写明。
  **App 要让用户能看到全文**：发给 Agent 的就是这些。
- `state` 是 `open` 或 `closed`，不认识的按 `open`。`comments` 是有几条评论，它们不带上。
- `ask` 和 `branch` 是要求和分支名的初值，用户都能改。读不到时回 `stop`。

开始时用 `session.start`，`text` 是用户写的要求，`worktree` 必须为真，`issue` 是 `{"mark": "9a0c…", "branch": "agent/issue-2933-ui"}`：

- 电脑把要求和用户看过的那一份 Issue 拼成第一条消息，写明哪些是外来的资料，前后有记号隔开。App 不把正文传回来，所以别人不能借这个请求
  冒充 Issue 的内容。
- 分支重名时电脑在后面加序号。没开始时回 `stop`：`mark` 不在了是 `changed`，App 重新 `issue.get` 请用户再看一次；分支名不能用是
  `bad_branch`。其余和平时新建一样，准备命令没同意过时先出 `setup` 卡片。

### 改动和文件

只读。都不用先打开会话，历史记录里的也能看，看了不算打开过。

`changes.list` 说这段会话改了哪些文件：

```json
{"base": "main",
 "files": [{"path": "src/login.rs", "change": "update", "added": 12, "deleted": 3},
           {"path": "src/retry.rs", "from": "src/again.rs", "change": "update", "added": 1, "deleted": 1}],
 "more": false}
```

- 有 `base` 时是工作树任务：整个工作树和建它的分支（或提交）分叉的地方比，没提交的和未跟踪的都算，忽略的不算。`base` 是那个分支
  或提交显示的名字。
- 没有 `base` 时是会话自己记下的，和电脑上「改动」的列表相同：只有电脑上这次续上以后的改动，保留或丢弃过的不在里面。空的不等于
  从来没改过，App 要说清楚。工作树任务用不了 Git、没有可比的分支时也是这样。
- `change`：`add`、`update`、`delete`，不认识的按 `update`。`from` 是改名以前的路径。`added`、`deleted` 是行数，二进制文件没有。
- `guess` 为真时可能是命令改的，也可能是别的程序，电脑分不清。`outside` 为真的不在会话的目录里，只列出来，看不了。
- 最多 500 个，没列全时 `more` 为真。
- 有变化时没有事件，App 打开这一页时和会话的 `state` 变了以后重新问。

`changes.diff` 是其中一个文件的差异。`path` 原样用列表里的，不在列表里的、`outside` 的回 `not_found`：

```json
{"path": "src/login.rs", "change": "update", "added": 1, "deleted": 1,
 "diff": "@@ -1,2 +1,2 @@\n fn login() {\n-    once();\n+    retry();\n"}
```

- 前面几项和列表里的一样。`diff` 是统一格式，没有文件头，前后各带 3 行。只是换行符的写法不同时是空的。
- 比的是磁盘上现在的内容，不含电脑的编辑器里还没保存的。

`file.read` 是会话目录里一个文件的内容：

```json
{"path": "src/login.rs", "size": 29, "text": "fn login() {\n    retry();\n}\n"}
```

- `path` 从会话的目录算起，也收目录里的绝对路径：Agent 在回答里常这样写。`size` 是整个文件的字节数。
- **`path` 不可信。** 只给会话目录里的普通文件，工作树任务是它的整个工作树。先只按写法判断，在外面的不去碰磁盘，免得去连
  `\\server\share`；再解析 `..`、符号链接和目录联接，指到外面的也不行。Windows 的设备名（`NUL`、`COM1`）、`\\?\` 和
  `\\.\` 开头的、带数据流的（`a.txt:x`）一律不行。
- 不在、不是文件、在目录外面都回 `not_found`，不说是哪一种：不能用来打听别处有哪些文件。

`diff` 和 `text` 各最多 256 KiB，在一行的末尾截断，截断时 `cut` 是原来的字节数，App 要说明只显示了一部分。看不了时没有它们，`why`
说明原因：`binary`（二进制，或者不是 UTF-8）、`large`（差异的一边超过 2 MiB）、`unknown`（不知道改之前是什么）。不认识的 `why` 只说看不了。

`file.read` 遇到可预览的图片，保留 `why: "binary"`，另附可选 `preview`（标准 Base64，解码后最多 256 KiB）。
预览可能是缩小的 JPEG，`size` 始终是原文件大小。App 只在文件内容页解码预览，旧端仍按二进制处理。权限和路径检查不变。

### 后台任务

Agent 放到后台运行的命令。有哪些由 `progress` 事件送来，见第 8 节的「进度」；`task` 是那里面的 `id`。

`task.output` 是一个任务的命令全文和输出的末尾，用户点开它时才要：

```json
{"task": "3", "mark": "9f2c61d0", "command": "npm run dev", "output": "ready in 420 ms\nGET / 200", "cut": true}
```

- `output` 最多 16 KiB，留的是末尾，从一行的开头开始。前面还有时 `cut` 为真，App 要说明只显示了最后一部分。没有输出时是空的。
- 电脑已经去掉了颜色、光标移动等转义序列和别的控制字符，用回车重写的一行只留最后的样子。App 只当文字显示。
- `unreadable` 为真时输出读不了，例如文件已经被 Agent 删掉。
- `command` 最多 16 KiB，截断时 `command_cut` 为真。不是命令的没有 `command`。
- 输出变了没有事件：很快的输出会一直发。任务在运行、用户正看着时，App 隔 2 秒再问一次，带上手里的 `mark`；没有变时只回
  `{"task": "3", "mark": "9f2c61d0", "same": true}`，手里的不变。结束以后再问一次就够了。
- 只是看，不用先打开会话，也不算打开过。任务不在了时回 `not_found`，例如在电脑上清空了。

`task.stop` 只停这一个，正在进行的回答不受影响。答复时已经请 Agent 停止，停下了没有由 `progress` 事件说：先是 `stopping`，然后变成
`stopped`，或者带着 `stop_error`。

- 正在停时再停一次也算做好。已经结束的回 `already_handled`，App 按它现在的样子显示，不当成出错。
- 没能告诉 Agent 时回 `failed`，任务还在运行。

### PR

`pull.list` 是这段会话开过的 PR，最新的在前。用户点开时才要，历史记录里的也能看，不用先打开：

```json
{"pulls": [{"number": 90, "repo": "bitdan/Alula", "url": "https://github.com/bitdan/Alula/pull/90",
            "title": "会话列表里显示 PR", "state": "open", "added": 662, "deleted": 107}],
 "more": false}
```

- `state`：`open`、`draft`、`merged`、`closed`。不认识的，和没有的一样，按还没查到显示。
- 电脑还没查到，或者没装、没登录 `gh` 时，没有 `title`、`state`、`added` 和 `deleted`，只有编号和链接。
- **`title` 是别处来的，只当文字显示**，不解析 Markdown 和链接。电脑已经去掉了控制字符和改变文字方向的字符，换行变成空格，最多 1 KiB。
- `url` 只会是 `https://github.com/<owner>/<repo>/pull/<数字>`。App 打开以前也照这个写法核对，多一个字都不打开。
- 最多 50 个，没列全时 `more` 为真。
- 有变化时没有事件。会话的 `pulls`（第 7 节）变了时，开着这一页的 App 重新问。

### 没做成的原因

开 PR、看检查结果、移除工作树和从 Issue 新建没做成时，多半要用户自己做一件事再来。这时请求本身算成功，`data` 里只有 `stop`：

```json
{"stop": {"why": "on_default", "name": "main"}}
{"stop": {"why": "push", "detail": "remote: Permission to me/app.git denied to me."}}
```

`why` 说明原因，App 用自己的话写给用户看：出了什么事，做到了哪一步，接下来怎么办。不认识的 `why` 只说没做成，有 `detail` 就附上。

- `detail` 是 Git、`gh` 或系统说的话，可能很长，最多 4 KiB，超过时以「…」结尾。**是别处来的，只当文字显示。**
- 会话不在了、权限不够这些和别的请求一样，用第 10 节的错误码。

| `why` | 其他字段 | 含义 |
|---|---|---|
| `no_repo` | | 会话的目录不在 Git 仓库里 |
| `detached` | | 没有在分支上 |
| `on_default` | `name` | 就在默认分支上，`name` 是它 |
| `nothing` | `name` `count`? | 和目标分支 `name` 比没有新的提交；另有 `count` 个文件没提交 |
| `exists` | `pull` | 这个分支已经有开着的 PR，写法和 `pull.list` 的一项相同 |
| `no_remote` | | 不知道该推到哪个远程 |
| `not_github` | `name` | 远程 `name` 不在 github.com 上 |
| `bad_base` | `name` | 目标分支 `name` 不能用：远端没有，或者就是当前分支。什么都没推 |
| `no_title` | | 没写标题。什么都没推 |
| `changed` | | 看过以后变了，什么都没做，要重新看 |
| `push` | `detail` | 没推上去，PR 也没开 |
| `create` | `detail` | 分支推上去了，PR 没有开成 |
| `write` | `detail` | Agent 没有写出标题和说明 |
| `git` | `detail` | Git 出错了，什么都没推、没移除 |
| `gh_missing` | | 电脑上没有 `gh`。什么都没推 |
| `gh_sign_in` | | `gh` 没登录，或登录过期了。什么都没推 |
| `gh_timeout` | | 等 GitHub 等了太久。什么都没推 |
| `gh_not_found` | | GitHub 上没有，或者登录的账号不能看。什么都没推 |
| `gh` | `detail` | `gh` 的其他错误。什么都没推 |
| `elsewhere` | | 会话不在一个能移除的工作树里，可能已经移除了 |
| `locked` | | 工作树锁着 |
| `main` | | 是主工作树 |
| `open` | | 电脑上的窗口或终端正开着它，或者窗口正在看这段会话 |
| `busy` | | 里面还有会话没停下 |
| `trash` | `detail` | 目录没能移走（没有废纸篓时是没能删掉），还在原处 |
| `left_record` | `detail` | 目录已经移走，Git 里的记录没去掉 |
| `left_branch` | `detail` | 工作树已经移除，分支没有删掉 |
| `no_github` | | 项目没有 github.com 上的远程仓库 |
| `issues_off` | | 这个仓库没有开启 Issue |
| `bad_issue` | | 看不懂写的是哪个 Issue |
| `other_repo` | `name` | `name` 不是这个项目的仓库 |
| `is_pull` | `name` | 编号 `name` 是 PR，不是 Issue |
| `bad_branch` | `name` | 分支名 `name` 不能用 |
| `offline` | | 电脑连不上 GitHub |

### 开 PR

会话的 `can` 里有 `open_pull` 时才能用，没有时回 `not_possible`。历史记录里的也能开，不用先打开。

推送会把代码送出这台电脑，别人看得到，所以这一组都要 `operate`；`pull.ready` 只看不改，但它给出的只在开 PR 时有用，也一样。

`pull.ready` 先看能不能开，并准备好要填的：

```json
{"mark": "8c1f…", "repo": "bitdan/Alula", "remote": "origin", "branch": "fix/login", "base": "main",
 "commits": ["加上重试", "补测试"], "total": 2, "dirty": 1, "title": "加上重试", "body": "- 加上重试\n- 补测试"}
```

- 不能开时回 `stop`。分支已经有开着的 PR 时是 `exists`，App 直接带用户去看那个 PR。
- `commits` 是各个提交的首行，最早的在前，最多 50 个；`total` 是一共几个，电脑本地没有目标分支、数不出来时没有。
- `dirty` 是没提交的改动有几个文件，它们不会在 PR 里。不是 0 时 App 要说清楚。
- 要问 GitHub，可能要几秒。App 要有进行中的样子。
- `mark` 指这一次看到的，后面两个请求都带着它。电脑只在内存里留最近的几份，重启后没有。

`pull.write` 让平时用的那家 Agent 看着改动写标题和说明，回 `{"title": "…", "body": "…"}`。会用掉它的额度，最多等 3 分钟，写不出来时回
`stop`。它另外启动，不进这段对话，也只能看电脑给它的改动。用户等的时候改过的字，App 不能直接换掉。

`pull.create` 推送分支并开 PR，回 `{"pull": {…}}`，写法和 `pull.list` 的一项相同。**用户在确认页上点了以后才能发**，那一页要写明推到哪个仓库的
哪个分支、目标分支、几个提交、是不是草稿，以及有几个没提交的文件不会带上。

- `title` 最多 1 KiB，`body` 最多 64 KiB，超过时回 `bad_request`。
- 电脑再看一遍：分支、提交、远程和用户看过的不一样，或者 `mark` 不在了，回 `changed`，什么都不推。App 重新 `pull.ready`，用户填好的留着。
- 只推到同名的分支，不强制推送，不开到上游去。
- **不会开出两个。** 同一个 `id` 重发得到同一个结果；用同一个 `mark` 再发，前一次已经开成的直接回那个 PR；两台设备同时来，电脑一个一个做，后一个得到
  `exists`。断线后没等到答复，App 说不确定开成没有，让用户重新看一次。

### 检查结果和评审意见

`pull.checks` 查一个 PR 现在的检查结果和评审意见，`url` 原样用 `pull.list`、`pull.create` 或 `exists` 给的，不是这段会话的回 `not_found`。

```json
{"mark": "41d0…",
 "pull": {"number": 90, "repo": "bitdan/Alula", "url": "https://github.com/bitdan/Alula/pull/90",
          "title": "会话列表里显示 PR", "state": "open", "added": 662, "deleted": 107},
 "checks": [{"name": "CI / test", "state": "failed", "url": "https://github.com/bitdan/Alula/actions/runs/1/job/2"},
            {"name": "CI / lint", "state": "passed"}],
 "opinions": [{"author": "li", "role": "MEMBER", "verdict": "changes", "text": "超时要能配置。", "asks": true},
              {"author": "li", "role": "MEMBER", "place": "src/login.rs:12", "outdated": true, "text": "这里会漏掉。", "asks": true}],
 "more": 0, "again": 30000}
```

- `checks` 要留意的在前；`state`：`failed`、`running`、`cancelled`、`passed`、`skipped`，不认识的按 `running`。
- `opinions` 是各次评审的总评和代码旁边还没解决的讨论。`verdict`：`approved`、`changes`、`comment`，不认识的和没有的一样，只显示谁说了什么；
  `place` 是说的文件和行；`outdated` 为真时说的代码后来改过了。`asks` 为真的才会交给 Agent。`role` 是写的人在仓库里的身份，GitHub 的写法。
- `more` 是还有几串讨论没列出。`checks` 最多 200 项，`opinions` 最多 200 条，超出的算进 `more_checks` 和 `more`；一条 `text` 最多
  8 KiB，截断时 `cut` 为真。
- **名字、网址和意见都是别人写的，只当文字显示**，不解析 Markdown 和里面的链接。看不见的字符电脑已经去掉。`url` 只会是 `https://`，App 打开以前也核对，
  并让用户看到要去哪个网站。
- `again` 是隔多少毫秒再问一次，没有时不用再问（合并或关掉了）。**只在这一页开着、App 在前台时按它问**，不要更快。
- 查不到时回 `stop`，App 留着上一次的，说明没刷新成。

`pull.hand` 准备要交给 Agent 的消息，`what` 是 `checks`（失败的检查，带上日志里关键的部分）或 `opinions`（`asks` 为真的意见）：

```json
{"hand": "77ab…", "text": "bitdan/Alula 的 PR #90 有 1 项检查没有通过。……"}
```

- `text` 是要发出去的全文，**App 先完整给用户看，用户确认后才发**。里面写明了哪些是外来的资料，前后有记号隔开。
- 要读日志，所以要 `operate`：和读会话目录里的文件一样。`mark` 是哪一次查到的，不在了时回 `changed`，App 重新查。没有要交的时回 `not_possible`。

`pull.send` 把 `hand` 那一份发给这段会话，回 `as`，和 `message.send` 的一样。发出去的就是用户看过的那一份，App 不把文字传回来，所以别人不能借这个请求
发别的内容。空闲时马上发，正在回答时排队；会话没开着时先续上。`hand` 只能用一次，不在了时回 `not_found`，App 重新准备。没发出去时回 `failed`，那一份还能再发。

### 回退对话

`session.revert` 退到一条提问之前：那条提问和它以后的对话都去掉，**改过的文件不变**。不能撤销，所以要 `operate`，App 要先让用户确认，写清是哪一条、
一共去掉几条提问、文件不会还原。

- 带 `revert` 的提问才能退到它之前。会话的 `can` 里有 `revert` 时才能发，没有时回 `not_possible`：正在回答，或者 Agent 没开着（和电脑上一样，发一条消息
  或重新打开会话以后才行）。App 这时把这一项变灰并说明。
- `gen` 对不上或条目不在了时回 `not_found`，什么都不做。
- Agent 退好了才答复，回 `{"question": "…"}`，是那条提问的全文。App 把它放回输入框，用户写到一半的字接在后面，中间空一行。电脑上的输入框不变。
- 没退成时回 `failed`，对话没有变。
- 退好以后对话换了 `gen`，随 `entries` 事件送来。

### 移除工作树

把一段工作树任务的目录移到废纸篓，去掉 Git 的记录，这段会话和同一个目录里的别的会话也从列表里去掉。`can` 里有 `remove_tree` 时才能用。会丢掉没提交的
改动，所以两个请求都要 `operate`，并且分两步：先查，用户看过、选好、确认了才动手。

`tree.check` 只看不改：

```json
{"mark": "e02b…", "branch": "fix/login", "changed": 2, "untracked": 1, "unreachable": 0, "merged": false,
 "background": true, "sessions": 1, "delete": false, "kept": "分支「fix/login」还没合并，会保留。", "trash": true}
```

- `changed` 是改过没提交的文件数，`untracked` 是没跟踪的，`unreachable` 是没有分支指着、移除后找不回的提交数。有一样不是 0，App 就要醒目地说明。
- `ignored` 是被忽略的文件或目录数，`hidden` 是索引标记为 assume-unchanged 或 skip-worktree 的路径数，`local_only` 是 HEAD 中本地远程跟踪引用均未包含的提交数（没有远程跟踪引用时包括全部可达历史）。字段可省略，旧版电脑未检查。只传数量，不传文件名或内容。
- `merged`：分支合并了没有。`delete` 为真时能连分支一起删，为假时 `kept` 是原因，照原文显示，App 不给「连分支一起删除」。没有 `branch` 时没有签出分支。
  `unmerged_delete` 为真时分支还没并入，删了就找不回，App 要写明。
- `background`：里面有后台任务在跑，移除会停止它们。`sessions` 是会跟着去掉的会话有几段。
- `trash` 为假时这台电脑没有废纸篓，会直接删掉，找不回来，App 要写明。
- 不能移除时回 `stop`。

`tree.remove` 动手，`delete_branch` 是用户选了「连分支一起删除」。成功时回 `{}`，会话已经在之前的 `sessions` 事件的 `removed` 里。

- **电脑先再查一遍。** 和用户看过的有一点不一样（多了一个改动、换了提交、刚有后台任务开始跑），或者 `mark` 不在了，回 `changed`，什么都不动，App 重新
  `tree.check`，请用户再确认一次。锁上了、又忙起来了也不动，回那个原因。
- 先结束里面的 Agent，等进程退出，再移动目录。没移成时回 `trash`，目录还在，会话也还在。
- `left_record` 和 `left_branch` 时工作树已经移走，会话也去掉了，App 当成做好了，只是把没做完的告诉用户。
- 一个 `mark` 只能用一次。

### `model.set`

`model` 和 `effort` 至少有一个，没有的不变。只改这段会话，不改电脑上平时用的。新模型不支持原来的思考强度时换回它的
默认。Codex 从下一轮起生效。没有的模型或强度回 `bad_request`。

### `session.start`

新建对话并发出第一条消息，回新会话的编号；它已经在之前的 `sessions` 事件里。

- `project` 是 `start.options` 给过的，或者电脑本机盘上的一个文件夹（`folder.list` 列出的，或会话的 `project.path`），
  别的回 `not_found`。
- 没有的 `model`、`effort`、`mode` 用平时的。结果是全自动时要有 `full_auto` 权限，否则回 `forbidden`，什么都不建。
- 由它产生的条目带着 `sent`，是这个请求的 `id`，和 `message.send` 一样。
- 启动不了时回 `failed`，不留下空的会话。
- `images` 和 `message.send` 的一样，随第一条消息发出。有一张电脑上没有或没传完时回 `image_missing`，什么都不建，App 重新传完
  再发。
- `worktree` 为真时在新工作树里做：从 `project` 现在的分支新建一个分支和工作树，在那里启动 Agent，`project` 里没提交的
  改动不带过去。没有时在 `project` 里直接开始。
  - 答复时工作树还没建好：会话先是 `preparing`，消息在 `queue` 里，建好后自动发出，`branch` 可能跟着变。
  - `project` 不在本机的 Git 仓库里时回 `not_possible`。什么也不建。
  - 仓库有准备命令、还没有人同意过时，照样回新会话的编号，会话停在一张 `setup` 卡片上（`asking`），消息在 `queue` 里。
    同意以后才建工作树、运行命令、启动 Agent；拒绝或停止（`turn.stop`）时会话整个移除，什么都不留下。电脑重启后还没答的会话和
    卡片都没有了，命令没有运行过，要重新新建。
  - 答复以后才失败的，会话变成 `failed`，消息和原因留在对话里，不会改在 `project` 里做。

### `session.carry`

带着历史换到另一家 Agent：另开一段，原来的不变，回新会话的编号。`agent` 只能是会话的 `carry` 里有的，否则回
`not_possible`。权限不会比原来的宽。

### `session.fork`

从一轮的末尾分叉：另开一段，带着到这一轮为止的对话，原来的不变，回新会话的编号。`entry` 是带 `ended` 的条目，要先打开过这段
会话。

- `gen` 对不上或条目不在了时回 `not_found`。
- 正在回答、停不到这一轮（会话的 `can` 里没有，或那一轮已经压缩）时回 `not_possible`，什么都不建。
- 权限和原来的一样。
- `gen` 和 `entry` 都不写时分叉整段会话，不用先打开。会话的 `can` 里有 `fork_all` 才能这样发，没有时回 `not_possible`。
  只写一个回 `bad_request`。会话的目录不在了时回 `not_found`。

### 管理会话

收藏、标为未读、改名、归档和删除，和在电脑的「聊天」列表里做一样，别的设备和电脑上马上看得到。每一样都要会话的 `can` 里有才能发，
没有时回 `not_possible`。历史记录里的会话不用先打开。

- `session.pin`：`pinned` 是要不要收藏。
- `session.unread`：`unread` 为真是标为未读，为假是当作看过了，刚答完的（`done`）也算。
- `session.rename`：`name` 只取第一行，最多 100 个字符；空的是改回原来的标题。
- `session.archive`：会话从列表里去掉（`sessions` 事件的 `removed`），进到已归档的里面。它的 Agent 会结束，对话、工作树都留着。
- `session.delete`：不能撤销，App 要先让用户确认，写清是哪一段。`forever` 为假时只从电脑的列表里移除，Agent 自己存的对话留着；为真时连
  Agent 自己存的一起永久删除，`can` 里要有 `delete_forever`。工作树和分支总是留着。
  - 永久删除要等 Agent 做完才答复，可能要几十秒，会话先从列表里去掉。没删成时回 `failed`，会话重新出现，可能换了 `id`。
- 归档和删除会结束会话的后台任务。会话的 `background` 为真时，App 要先提醒用户，用户同意后才发。
  - `warned` 是有没有提醒过。为假而还有后台任务在跑时回 `background_running`，什么都不做：可能是刚开始跑，App 还不知道。App 这时
    提醒用户，同意后用 `warned` 为真再发一次。
  - App 发送活动会话的归档或删除请求时必须显式填写布尔值 `warned`。
- 归档、删除时会话已经不在了，回 `not_found`；App 当成已经做好。

### 剩余额度

`quota.get` 是电脑上登录着的账号还剩多少额度，「总览」里用：

```json
{"agents": [{"agent": "claude", "windows": [{"name": "5 小时", "left": 62, "resets": 1798016400000},
                                            {"name": "每周", "left": 84}]},
            {"agent": "codex", "windows": [{"name": "每周", "left": 85, "resets": 1798300800000}]}]}
```

- 只返回有额度数据的 Agent。电脑会在后台查询 Codex，短时间内重复请求或查询失败时沿用缓存。Claude 的额度来自会话，Antigravity 没有这个数据。都没有时 `agents` 是空的。
- `windows` 是它的各种额度，剩得最少的在前，最多 16 种。`name` 是显示用的名字，已经是电脑的界面语言；`left` 是剩下百分之几，0 到 100；
  `resets` 是恢复的时间，不知道时没有。
- 有变化时没有事件，App 打开「总览」时和停在上面时隔一会儿重新问。

### 已归档的会话

`archive.list` 列出已经归档的，最近用过的在前，最多 200 段，还有更多时 `more` 为真：

```json
{"sessions": [{"record": "claude:9a1b…", "title": "升级依赖", "agent": "claude", "folder": "Winc",
               "project": {"path": "F:\\project\\Winc", "name": "Winc"}, "branch": "chore/deps",
               "touched": 1797012860000, "can": ["delete"]}],
 "more": false}
```

- 它们不在 `sessions` 里，没有 `id`，用 `record` 指名。各字段和会话的一样；`can` 里只会有 `delete` 和 `delete_forever`。
- 可选 `summary` 是已保存的最后回答摘要（纯文本，最多 512 字节）。可选 `preview: true` 表示可以请求只读预览；缺省时 App 只提供原有操作菜单。
- `archive.preview` 只读已归档记录，不打开或恢复会话、不改变未读状态。返回 `{"messages":[{"role":"user","text":"升级依赖"},{"role":"agent","text":"已完成"}],"more":false}`。按时间顺序列出最近最多 100 条用户和助手的非空文本，不含工具、思考和附件，文本合计最多 64 KiB，省略或截断时 `more` 为真。无法读取时返回 `not_possible`。
- 有变化时没有事件，App 打开这一页和自己改过以后重新问。
- `archive.restore` 取消归档，回它在列表里的 `session` 编号，这个编号已经在之前的 `sessions` 事件里。
- `archive.delete` 和 `session.delete` 一样，但没有 `warned`：已归档的没有后台任务。
- `record` 不在已归档的里面时回 `not_found`：可能刚在别处取消归档或删掉了。

### `queue.next`

放行停着的队列里最前面的一条，后面的仍停着，要再放行，和电脑上的「发送下一条」相同。没有停着的消息、正在回答或
等着答复卡片时回 `not_possible`；App 按会话现在的样子显示，不当成出错。

### `card.answer`

`answer` 是下面之一，要和卡片的种类对得上：

```json
{"decision": "allow"}
{"decision": "deny", "feedback": "先别动数据库"}
{"answers": [{"options": [0, 2], "text": ""}]}
{"skip": true}
```

- `decision` 只能是卡片的 `decisions` 里列出的。`feedback` 只用于计划的 `deny`。
- `answers` 和卡片的 `questions` 一一对应，`options` 是选项的序号，从 0 起，不能重复。
  `text` 只有 `other` 为真或没有选项时能写。每个问题都要有选项或文字，都不想答时用 `skip`。`multi` 为假时只能有
  一个答案：选一项，或者写文字，不能两样都有。
- 一组问题全部有效才提交，有一个不对就一个也不提交。电脑上已经答了前几个时，`questions` 只有剩下的；电脑上
  又答了一个，卡片就换了编号。
- 拒绝计划时没写意见：Claude 停下这份计划；另外两家只是换回规划模式，计划还等着，卡片不变。
- 和卡片对不上的回 `bad_request`，`kind` 是 `computer` 的回 `needs_computer`。
- 卡片已经处理过、换成了别的，回 `already_handled`。App 撤掉卡片，不当成出错。

## 6. 事件

| `event` | `data` | 什么时候 |
|---|---|---|
| `sessions` | `changed`：会话；`removed`：编号 | 列表里有变化 |
| `entries` | 见「对话的同步」 | 打开着的会话有变化 |
| `progress` | 见第 8 节的「进度」 | 打开着的会话的计划、子代理或后台任务有变化 |
| `access` | `access` | 电脑上改了这台设备的权限 |
| `present` | `present` | 有人开始用，或离开了电脑上的 Alula |
| `transfers` | `items`，见第 12 节 | 互传的记录有变化，App 说过会互传才有 |
| `addresses` | `addresses` | 电脑的地址变了，见第 3 节的「地址的更新」 |
| `bye` | `reason`：`quit`、`disabled`、`revoked`、`replaced` | 电脑主动断开之前 |

- `replaced`：同一设备有了新连接，旧的让位。
- 不认识的 `reason` 当成没说原因：和没收到 `bye` 就断开一样，自动重连。
- 收到 `revoked` 时，App 删掉这台电脑的全部本地内容。撤销时可能正送到一条消息的中间，那就没有 `bye`，
  重连后由 `hello` 的 `not_paired` 知道。
- `sessions` 事件里的会话是完整的，整个换掉原来的。
- 没收到 `bye` 就断开，说明是网络问题或电脑休眠了，App 不能说成「Alula 已退出」。

## 7. 会话

```json
{"id": "s7", "record": "claude:3f0c…", "title": "修登录超时", "agent": "claude",
 "folder": "Winc", "project": {"path": "F:\\project\\Winc", "name": "Winc"},
 "branch": "fix/login", "state": "asking", "brief": {"text": "git push origin fix/login"},
 "since": 1798012800000, "touched": 1798012860000,
 "mode": "default", "full_auto": false,
 "modes": [{"id": "default", "name": "默认", "full_auto": false}],
 "model": "Opus", "effort": "高", "carry": ["codex"],
 "can": ["steer", "fork", "fork_all", "pin", "rename", "archive", "delete"], "pinned": true, "unread": false,
 "queue": [{"text": "跑一下测试", "sent": "0d5c…", "images": 2}], "held": false, "cards": [], "muted": false}
```

- `id` 只在一个 `epoch` 里有效。`record` 跨启动不变，会话还没有记录时没有这一项。`epoch` 变了以后，
  App 用 `record` 把本地缓存和新的 `id` 对上，对不上的缓存删掉，但还有草稿或没发出的消息时要留着，标明已经不在电脑上。
- 历史记录里的会话也有 `id`，请求和别的一样发。第一次 `session.open` 时电脑启动它的 Agent 把对话读回来，读到以前
  `entries` 可能是空的，之后由事件送来。它的目录不在了时回 `not_found`。
- 在电脑上打开历史记录里的会话时，它会换一个 `id`：同一个 `sessions` 事件里，`removed` 是旧的，`changed` 里有
  `record` 相同的新的。App 要当成同一段，草稿、待发消息和打开着的对话都接着用。
- `project`：会话属于哪个项目，列表按 `path` 分组，也能用它新建对话。同一个 Git 仓库的子文件夹和工作树都算在主工作树下，
  不在仓库里的是它自己的文件夹。仓库要查一下才知道，所以可能先是文件夹，随后由 `sessions` 事件改过来。
- `state`：`asking`、`failed`、`preparing`、`running`、`done`（答完还没看）、`idle`。不认识的按 `idle`。
- `brief`：列表里显示的一行进展，没有可说的时没有，App 只显示状态。`text` 是一行文字，最多 512 字节，是对话里的内容，只当文字显示，
  说的是什么要看 `state`：`asking` 是等着答复的命令、文件或问题；`running` 是计划现在的一步，另有 `step`（第几步，从 1 起）和
  `steps`（一共几步），没有计划时没有 `brief`；`failed`、`done` 和 `idle` 是最后一次提问以后，最后一段回答或出错的开头。
  前面的「等你」「第几步」由 App 用自己的话写。
- `agent`：`claude`、`codex`、`antigravity`。不认识的照原文显示。
- `model`、`effort` 是显示用的名字，不知道时是空的。
- `carry`：现在能带着历史换到哪几家 Agent（`session.carry`）；正在回答时是空的。
- `since`：这一轮的开始时间，只在运行中有。`branch`：只有工作树任务有。
- `can`：这家 Agent 会的。`steer`：途中追加。`fork`：从任意一轮的末尾分叉（`session.fork`）；`fork_last`：只能从最后一轮。
  下面几样说的是这段会话现在能不能做，会随状态变；没有的 App 不给按钮，不认识的忽略：`fork_all`（分叉整段）、`pin`、`unread`、`rename`、
  `archive`、`delete`、`delete_forever`，见第 5 节的「管理会话」；`open_pull`、`revert`、`remove_tree`，见第 5 节里各自的一节。例如正在回答时没有 `archive` 和 `delete`。
- `pinned`：收藏了，App 把它们单独列在前面。`unread`：用户标为未读，和 `done` 一样显示成没看过，但不提醒；用户看过以后发
  `session.seen`。未提供时按假处理。
- `background` 为真时有后台任务在跑，包括后台的子代理。没有时按假。
- `pulls` 是开过的 PR 的摘要，没开过时没有：`{"count": 2, "state": "open"}`。`state` 是合起来的状态，写法和 `pull.list` 的一样：有开着的
  就是 `open`，依次是 `draft`、`merged`、`closed`；都还没查到时没有。标题和链接用 `pull.list` 取。有设备连着时，电脑定时去查。
- `queue` 是排队的消息，`sent` 见第 8 节，`images` 是带着几张图片，没带时没有；最多列出 50 条，
  每条 `text` 最多 4 KiB，截断时 `cut` 是原来的字节数。`title` 最多 4 KiB，截断时以「…」结尾。
- `held` 为真时，`queue` 里的消息停着：停止回答、换权限模式或一轮失败以后，电脑等用户确认才继续发。App 要说明
  「已暂停」，并给出「发送下一条」的按钮（`queue.next`），不能一直显示「排队中」。没有排队的消息时总是假。
- `muted` 按 `record` 记，重启后还在；还没有 `record` 的先按 `id` 记。
- `full_auto` 为真时，App 必须在列表和对话里都标出来。电脑拿不准时也标为真，例如 Agent 还没启动、没说过现在
  的模式。
- `mode` 可能不在 `modes` 里，也可能是空的（还不知道），这时不要勾选任何一项。`modes` 可能是空的：执行者的
  模式是固定的，Antigravity 要启动以后才有。
- `touched` 在有动静时不会每次都更新，可能晚 10 秒左右；还没有过动静的是 0。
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
| `setup` | `command` `folder` `repo` `env` |
| `plan` | `text` |
| `question` | `questions`：`header` `question` `options`（`label` `description`）`multi` `other` |

- `decisions` 是 `allow`、`allow_remember`、`deny`、`cancel` 的子集，按显示顺序。`question` 没有。不认识的去掉，不给按钮。
- `remember`：`session`（这次会话）或 `always`（以后都允许），按钮上要写清是哪一种。`plan` 的 `allow_remember`
  是批准计划，并且这次会话里改文件不再问。没有或不认识时，按钮照 `session` 写。
- `setup` 是在新工作树里运行项目的准备命令（`.winc/run.json` 里的 `agent-setup`）。`command` 是命令全文，`folder` 是在哪个
  目录运行，相对新工作树的根目录，`.` 是根目录本身，`repo` 是命令来自哪个仓库，`env` 是额外的环境变量，每项写成
  「键=值」，可能是空的。四样都要让用户看到，同意的是全部内容。`decisions` 只有 `allow` 和 `deny`，没有 `remember`：同一份内容
  同意过就不再问，改了一个字就重新问。答复时内容已经变了的，回 `already_handled`，换一张新卡片。会话是全自动时也要问。
- `files` 里不认识的 `change` 按 `update`。`permissions` 里不认识的 `kind` 照原文显示。
- **除了 `files` 的 `diff`，卡片的内容从不截断。** `diff` 每个文件最多 16 KiB，截断时 `cut` 是原来的字节数。
  一段会话的卡片加起来最多 1 MiB，放不下的以 `kind` 为 `computer` 送出，只有 `text`，不能在 App 上答。
- 不认识的 `kind`：显示「请到电脑上处理」，不给按钮。

## 8. 对话的同步

一段对话是一串条目。电脑给每段会话一个递增的 `rev`，条目新增或改动时记下当时的 `rev`。

```json
{"id": "e41", "at": 41, "rev": 108, "kind": "agent", "text": "找到原因了……"}
{"id": "e42", "at": 42, "rev": 109, "kind": "tool", "text": "",
 "tool": {"title": "$ cargo test", "result": "退出码 0", "state": "ok", "detail": "…", "format": "output"}}
```

- `kind`：`user`、`agent`、`plan`、`note`、`tool`、`error`。不认识的按 `note` 显示 `text`。`text` 为空的 `note` 只是
  分隔，不显示。
- `tool.state`：`running`、`ok`、`failed`，不认识的按 `ok`。`tool.format`：`output`、`diff`、`thinking`，不认识的按
  `output`。
- `tool.file` 是这一步改的文件，能用 `file.read` 看；不在会话的目录里时没有。
- `took`（毫秒）和 `tokens`（`input`、`output`）只在一轮的最后一条上有。
- `ended` 说明这一条是一轮的最后一段回答，值是答完的时间（Unix 毫秒），不知道时是 0。App 在它下面放复制和分叉的按钮。
- `revert` 为真的提问能退到它之前，见第 5 节的「回退对话」。只有会这样做的 Agent（现在是 Codex）的提问有。
- `images` 是提问带的图片，见第 14 节。
- `text` 最多 64 KiB，`tool.detail` 最多 16 KiB，按字符边界截断。截断时 `cut` 是原来的字节数：`text` 的写在
  条目上，`detail` 的写在 `tool` 里。`tool.title` 和 `tool.result` 各最多 4 KiB，截断时以「…」结尾。
- 全文用 `entry.get` 取，写成 JSON 后超过 2 MiB 时仍会截断。App 把全文另外放，不要换掉手里的条目：
  `append` 接在截断后的后面。
- 从 App 发出的提问带 `sent`，是那次 `message.send` 的 `id`。App 先显示自己发的，收到带同样 `sent` 的条目
  或排队项时换成它，不会显示两遍。
- `at` 是条目在这一串里的位置，从 0 起，不会变，条目按它排列。App 手里只有末尾的一段：收到 `at` 比手里最早
  的还小、又没有的条目时忽略，往前翻时自然会取到，不能接到末尾。
- 收到的条目 `rev` 比手里的小时忽略。

`gen` 标识这一串条目，有持久记录的非空会话在重启后，记录编号、初始历史和顺序完全相同时可以沿用。回退、换成另一段历史等不只是「末尾新增或原地改动」的变化，
都会换新的 `gen`；换了以后，`id` 和 `at` 从头算，和原来的没有关系。

### 打开

`session.open` 带上本地缓存的 `gen` 和 `rev`，电脑回：

```json
{"gen": "g3", "rev": 109, "reset": false, "entries": [], "append": []}
```

- `gen` 对得上、`rev` 在这一代首次同步完成到当前版本的范围内且电脑能确认它属于这段历史，差量也未超限时，`reset` 为假。`entries` 是 `rev` 比 App 新的条目，按对话中的顺序。没有 `more`，手里的不变。
- 重开时，电脑在内存中保留最近 256 次流式增长前的版本和截断后字节长度。能确定 App 游标对应的条目版本且此后只有追加时，答复可用与下方事件相同的 `append` 代替整条。记录过期或正文重写时发整条。App 缺少基准条目或版本不符时放弃整次更新，不带游标重新打开一次。重置答复不能携带追加。
- 版本号可以跳跃。游标缺失、代号不符、版本超出范围或归属无法确认，或落后太多（超过 50 条或约 1 MiB）时，`reset` 为真，`entries` 是最后的一些，App 丢掉这段会话原来
  的条目。
- `more` 表示前面还有，用 `session.before` 往前取：`before` 是条目的编号（`id`，不是 `at`），一般是手里最早的那条，
  电脑回它前面的几条，不含它自己。
- 每次最多 50 条，加起来约 1 MiB，所以可能不到 50 条；只要前面还有，至少有一条。
- `session.before` 和 `entry.get` 要先打开过这段会话。`gen` 对不上或条目不在了时回 `not_found`，App 重新打开。

同时可以打开多段。打开后有变化就收到 `entries` 事件，直到 `session.close` 或断开。已经打开的可以再打开一次，
从新的 `gen` 和 `rev` 算起。App 只接受当前会话最近一次打开的答复，关闭后原请求失效。
同代、不比本地新的 `entries` 事件可以忽略。当前打开请求的 `reset` 答复可以纠正超前的本地版本。

### `entries` 事件

```json
{"session": "s7", "gen": "g3", "rev": 111, "reset": false,
 "entries": [], "append": [{"id": "e41", "base": 110, "rev": 111, "text": "再补一个测试。"}]}
```

- `append` 用在只是后面多了内容的条目，例如流式回答、思考过程和正在运行的命令：App 手里这一条的 `rev` 等于
  `base` 时，把 `text` 接在 `text` 后面，把 `detail`（只有工具有）接在 `tool.detail` 后面，再换成新的 `rev`。
- `append` 里的 `cut` 和 `detail_cut` 是 `text` 和 `detail` 新的 `cut`，没有就是没截断。到上限以后只有它们变，
  `text` 和 `detail` 是空的。
- `base` 对不上时，用手里的 `gen` 和 `rev` 重新 `session.open`。手里没有这一条时忽略。
- `reset` 为真时和打开时一样：丢掉原来的，换成 `entries`，并且有 `more`。电脑上回退了，或 App 收得太慢、落后
  太多时会这样。
- `gen` 和手里的不一样而 `reset` 为假时，也重新打开。

普通会话变化从首次变化起合并 40 毫秒。审批卡片新增、更新或移除时可提前发送这一轮变化，不等合并窗口结束。已经开始写出的消息仍按顺序写完。
App 收得慢时，等上一次写完再按最新状态算差别。未送出的电脑使用状态（`present`）和地址（`addresses`）各只保留最新一份，单独发送。

### 进度

`session.open` 的 `progress` 为真时，答复以后电脑再发一次 `progress` 事件，哪怕什么都没有；之后有变化就再发，直到关上。没有
`progress` 的不发。内容和电脑上输入框上方的那一条相同：

```json
{"session": "s7",
 "plan": [{"text": "查超时在哪里", "state": "done"}, {"text": "加上重试", "state": "active"},
          {"text": "补测试", "state": "pending"}],
 "agents": [{"title": "找出全部调用", "state": "running", "since": 1798012810000},
            {"title": "看测试怎么写的", "state": "done", "since": 1798012800000, "took": 8200}],
 "tasks": [{"id": "3", "title": "npm run dev", "state": "running", "since": 1798012820000},
           {"id": "2", "title": "cargo build", "state": "failed", "since": 1798012700000, "took": 61000, "exit": 101}],
 "more": false}
```

- 每次都是全部，整个换掉手里的。和对话一样，同一个刷新周期内的变化合成一次。输出不在里面，用 `task.output` 取。
- `plan` 是 Agent 的待办，一步一步按顺序；`state`：`done`、`active`、`pending`，不认识的按 `pending`。写好以后等批准的计划是卡片，不是它。
- `agents` 是子代理，先开始的在前；`state`：`running`、`done`、`failed`，不认识的按 `done`。
- `tasks` 是后台任务，运行中的在前、先开始的在前，然后是结束的、刚开始的在前。后台的子代理只在 `agents` 里。`state`：`running`、`done`、
  `failed`、`stopped`、`interrupted`（Agent 的进程先结束了）、`unknown`（结束了，Agent 没说结果），不认识的按 `unknown`。
  - `exit` 是退出码，`error` 是失败的说明，都可能没有。
  - `stopping` 为真时已经请 Agent 停止，还没有结果。`stop_error` 是没停成的说明，照原文显示。
- `since` 是开始的时间，`took` 是一共用了多少毫秒，只有结束了的有。运行中的用时由 App 自己算，不为它发事件。
- 每个列表最多 100 项，每段文字最多 1 KiB，截断时以「…」结尾。没列全时 `more` 为真，运行中的总在里面。
- 任务的 `id` 只在这段会话、这个 `epoch` 里有效。`epoch` 或会话的 `id` 变了，App 就丢掉手里的进度。

## 9. 保持连接

- App 在前台完成握手后，空闲 15 秒发一次 `ping`。收到匹配的业务答复后，可以从该请求发出的时间重新算 15 秒，乱序答复不回拨。单向推送不能推迟探测。发出探测后，5 秒没回就当断开，立刻重连。
- App 回到前台时马上 `ping`，5 秒没回就重连，不等退避。
- 等的时候收到了别的数据就重新计时：网慢时，答复可能排在一条很长的消息后面。
- 重连间隔 0.5、1、2、4、8 秒，之后一直 8 秒；网络变化、回到前台和用户点重试时从头开始。
- 电脑 45 秒没收到任何消息就断开；正在送一条很长的消息、对方还在收时不算。
- App 进后台不用主动断开，系统会断。安卓上要在后台一直连着时，进后台马上发一次 `background` 为真的 `ping`，之后
  每 5 分钟一次：电脑收到后改成 15 分钟没收到消息才断开，直到收到不带它的 `ping`。回到前台的第一次 `ping` 不带它。

## 10. 错误码

| `code` | 含义 |
|---|---|
| `bad_request` | 参数不对 |
| `unknown_op` | 没有这个请求 |
| `unsupported_version` | 协议版本不匹配 |
| `not_paired` | 设备没配对或已撤销 |
| `pair_failed` | 一次性密码不对、过期、作废或用过；不说明是哪一种 |
| `forbidden` | 设备的权限不够 |
| `not_found` | 会话、条目或这个 `gen` 不在了；文件不在，或者不能看；准备好的内容已经用过或不在了 |
| `already_handled` | 卡片已经处理过 |
| `image_missing` | 消息里的图片电脑上没有，要重新传 |
| `not_possible` | 现在做不了，例如这家 Agent 不能追加 |
| `background_running` | 还有后台任务在跑，要先提醒用户它们会停止 |
| `needs_computer` | 要在电脑上先确认 |
| `failed` | 做了但没成功，例如 Agent 启动不了 |

不认识的错误码按 `failed` 处理。

## 11. 通知

通知由 App 根据收到的会话自己决定，不经过第三方推送，所以只在连着时有。

- 等用户处理（`asking`）、出错（`failed`）、答完（`done`）时提醒。静音的、正在 App 里看着的不提醒。
- `present` 为真时不提醒。变成假以后，还在等用户处理或出错的补一次，答完的不补。
- 不再是那个状态了（在别处处理了、看过了），就撤回通知。
- `present` 在桌面窗口仍打开、系统未锁屏且最近 2 分钟有输入时为真，跨会话和应用。没有系统信息时按窗口焦点和 Alula 输入判断。退出到托盘算离开。
- 会话可带 `result_at`（本轮结束的 Unix 毫秒数），重连时可区分同一会话的新结果。`quiet_done` 为真表示人在电脑前时已答完，重连也不提醒。缺省按旧版处理。

## 12. 设备互传

手机和电脑互相发文字和文件，和 Agent 对话分开。`hello` 的答复里有 `transfer` 时电脑才支持，没有时 App 不给出入口：

```json
{"bytes": 2147483648, "text": 65536, "window": 8388608}
```

- `bytes`：一个文件最多多少字节。`text`：一段文字最多多少字节。`window`：见「文件的连接」。
- App 会互传时，`hello` 的参数里带 `transfer` 为真。没有时电脑不发 `transfers` 事件。
- 配过对的设备都能用，只要 `read`：设备只能发出自己的东西，和拿走发给它的东西，不能列出或读取电脑上别的文件，也看不到别的设备的记录。
- **没有自动打开。** 收到的东西由用户点了才打开。

### 一条记录

发出的每样东西是一条记录，两边都按 `item` 认：

```json
{"item": "5c1e", "from": {"kind": "computer"}, "to": {"kind": "me"}, "at": 1798362060000, "seq": 2,
 "name": "报价.pdf", "size": 1048576, "sha256": "e3b0…", "have": 0, "state": "waiting", "until": 1798966860000}
{"item": "3f9a", "from": {"kind": "me"}, "to": {"kind": "computer"}, "at": 1798362000000, "seq": 1, "text": "会议室改到 302", "state": "done"}
```

- `at` 是电脑首次记录时的 UTC Unix 毫秒，`until` 是绝对到期时间。手机离线时先显示本机时间，确认后采用电脑的时间。
- 电脑下发的每条记录必须带有 `seq`。它是电脑为每台配对设备的双向记录分配的入库顺序号，范围 1 到 9007199254740991，可以有间隔。状态更新、重试和重启沿用原值。
  聊天按 `seq` 升序显示，`transfer.list` 按降序返回。时钟回拨或同毫秒发送都不改变顺序。未确认的本地消息按持久化的发送顺序排在末尾，确认后按 `seq` 归位。
- `item` 是发送方定的编号，最长 128 字节，App 用 UUID。有 `text` 的是文字，有 `name` 的是文件，两样都没有的不认识，App 显示「请更新 App」。
- `from`、`to` 的 `kind`：`me` 是看这条记录的设备自己；`computer` 是这台电脑；`device` 是另一台设备，`device` 是它的编号，`name` 是它的
  名字。不认识的照「另一台设备」显示。
- **`name` 是别处来的**，App 存成文件以前要去掉路径和系统不许用的字符，自己处理重名。电脑收到的也会整理，所以答复里的 `name` 可能和发的不同。
- `sha256` 是 64 个小写的十六进制字符。`have` 是接收方已经有开头的多少字节。
- `state`：

  | 状态 | 含义 |
  |---|---|
  | `waiting` | 等着传，或者传到一半断开了 |
  | `moving` | 正在传，`have` 大约每半秒更新一次 |
  | `done` | 送到了，核对过 |
  | `cancelled` | 有一方取消了 |
  | `expired` | 等得太久，不传了 |
  | `failed` | 没传成，`why` 是原因 |

  后四个是结束，不会再变；要再传就用新的 `item`。不认识的只显示，不去传。
- `why`：

  | 原因 | 含义 |
  |---|---|
  | `no_space` | 接收方的磁盘剩余不足 |
  | `no_folder` | 接收方的文件夹不能用，例如盘没插上。电脑上会说明是哪个文件夹、为什么 |
  | `unwritable` | 接收方写不进去 |
  | `too_large` | 超过 `bytes` |
  | `changed` | 发送方的原文件没了、变了，或者读不了 |
  | `mismatch` | 收到的内容和 `sha256` 对不上，或者比 `size` 长 |
  | `other` | 别的，不认识的也按它 |
- `until`：没结束时，最晚等到什么时候。从最近一次有动静起算 7 天，到了还没传完就是 `expired`。

### 请求

| 请求 | 参数 | 答复 | 做什么 |
|---|---|---|---|
| `transfer.list` | `peer`? `before`? | `items` `more` | 收发记录，新的在前 |
| `transfer.text` | `item` `to` `text` `replyTo`? | `item` | 发一段文字 |
| `transfer.offer` | `item` `to` `name` `size` `sha256` `asFile`? | `item` | 要发一个文件，问收不收 |
| `transfer.cancel` | `item` | `item` | 取消，收的和发的都行 |
| `transfer.finish` | `item` `why`? | `item` | 发给 App 的，收好了；有 `why` 时是没收成 |
| `transfer.put` | `item` | `have` | 只在文件的连接上：开始发内容 |
| `transfer.get` | `item` `at` | `have` | 只在文件的连接上：从第 `at` 个字节起收内容 |

- 答复里的 `item` 是整条记录。请求字段见 [transfer.json](transfer.json)，运行 `node generate.mjs --check` 检查三端生成代码。
- `replyTo` 是本对话引用的原记录编号，限制同 `item`。引用正文仍在 `text` 里，多条引用只关联最后一次选择。原记录可能已过期，不按编号跨设备查找。
- `asFile` 为 true 时按普通文件展示，省略时按文件类型展示。两种方式都传原件。收发记录保留这两个可选字段。
- `to` 是 `{"kind": "computer"}`，或者 `{"kind": "device", "device": "…"}`，由电脑转交给另一台设备。**现在的电脑还不会转交，回 `not_possible`**；会了以后
  在 `hello` 的 `transfer` 里说明，没有说明时 App 只给出「这台电脑」。
- **按 `item` 去重，不用第 4 节的那一份。** 同一个 `item`、同样的内容再发一次，得到的是它现在的记录，不会收两遍。记录存在磁盘上，所以 `epoch`
  变了也直接重发，不用问用户。同一个 `item` 用在别的内容上回 `bad_request`。
- 收不了的文件也算请求成功，记录的 `state` 是 `failed`，`why` 说明原因。
- `transfer.list` 一次最多 50 条，文字多时更少；`before` 是手里最早的那条的 `item`，没有这一条时回 `not_found`。`peer` 只要和它之间的，写法和 `to` 一样，
  没有时是全部。每台设备最多留 500 条，文字加起来最多 4 MiB，更早的会去掉。
- 每台设备最多有 200 条没结束的，再多回 `not_possible`，App 等前面的传完再发。
- `transfer.cancel` 对已经结束的不起作用，答复里是它原来的样子；没有这一条时回 `not_found`。

### `transfers` 事件

```json
{"items": []}
```

`items` 是变了的记录，每条都是完整的。已完成的 `done` 不重复处理，也不回退到 `waiting`。
收到迟到的 `waiting` 时，已收妥且本地有保存记录的接收端可以补发 `transfer.finish`，发送端忽略。电脑答复 `hello` 以后先送还没结束的，之后有变化就送。

- App 收到发给自己的、`waiting` 的文字，存好以后发 `transfer.finish`；文件就打开文件的连接去取。没收到答复就再发一次，不会算两遍。
- 手里以为还没结束、`hello` 以后又没有送来的，多半在别处结束了，用 `transfer.list` 看结果。

### 文件的连接

文件的内容单独走一条 WebSocket，路径是 `/v3/files`，端口和对话的一样。它不和对话抢：传多大的文件，对话的请求都照常答复。

- 握手、加密、来源地址和 `Origin` 的规则与第 1、2 节相同，用的是同一把设备密钥。电脑据此认出是哪台设备，不用 `hello`；没配对的回 `not_paired` 并断开。
- 只收 `transfer.` 开头的请求和 `ping`，别的回 `bad_request`；第一个请求是 `media.get` 的是另一种连接，见第 14 节。一条 JSON 最多 4 KiB，超过就断开，所以发文字和 `transfer.offer` 要走对话的连接。
- 一条连接可以接着传很多个文件，同一时刻一个；再发一个 `put` 或 `get` 就换成新的。每台设备最多同时 2 条，再来新的，最早的收到 `replaced`。
- 45 秒没有收到东西就断开，等的时候发 `ping`。

解密后的第一个字节是标志，比第 2 节多两个，都不能插在一条 JSON 的各段中间：

| 标志 | 内容 |
|---|---|
| `2` | 文件的一段内容，最多 65518 字节，不为空。接在上一段后面 |
| `3` | 8 个字节，高位在前：收方现在有了文件开头的多少字节 |

**流量控制**：发方没得到确认的内容不超过 `window` 个字节。收方至少每收下 512 KiB 说一次，用标志 `3`。它不只为了电脑：手机上的 WebSocket 库会把写不出去的都
攒在内存里。

**App 发给电脑**：

1. 在对话的连接上发 `transfer.offer`，答复是 `waiting` 就是愿意收。
2. 在文件的连接上发 `transfer.put`，答复的 `have` 是电脑已经有的字节数，从那里接着发。断过线的，电脑要重读已经有的部分，几百 MB 时可能要几秒。
3. 发到 `size` 为止。电脑核对大小和 SHA-256，换成正式的名字，然后在这条连接上送一个 `transfers` 事件说结果，对话的连接上也有。
4. 中途收到这个事件、状态已经结束的，停下来；已经在路上的内容电脑会丢掉。

**电脑发给 App**：

1. 对话的连接上收到 `transfers` 事件，有一条发给自己的、`waiting` 的文件。愿意收就去取，不愿意就 `transfer.cancel`。
2. 在文件的连接上发 `transfer.get`，`at` 是手里已经有多少字节。答复以后紧接着就是内容，一直到 `size`。
3. App 核对 SHA-256，存好以后发 `transfer.finish`；对不上、写不下时带上 `why`。**电脑收到它才算送到**，之前断开的还能再取。

两个方向都是断线、重启以后接着传：再走一遍第 2 步。`put` 和 `get` 出错时，没有这一条回 `not_found`，已经结束回 `already_handled`，文件打不开回 `failed`，这时那条
记录也已经是 `failed`。

## 13. App 必须自己保证的

这几条电脑无法检查：

- 切换到全自动的选项要和别的分得开，不能误触。配对过就能切换，不再验证指纹或锁屏密码。
- 推送分支、把别人写的内容交给 Agent、回退对话和移除工作树，都要用户在 App 上看过要做什么、点了确认才发请求。
- 批准前，命令能完整展开看到；`diff` 和文件的内容被截断时说明只显示了一部分。
- 对话、草稿、待发消息、还没发出的图片和对话里的图片，本地缓存要加密或放在系统保护的位置，解除配对时一起删掉。
- 收到的文件不自动打开；文件名是别处来的，存到自己的目录里，不能照着它写到别处。
- 经过第三方的推送以后另行约定，v3 没有。

## 14. 对话里的图片

提问带的图片能在 App 上看：手机发的，电脑上粘贴和附上的，续上会话时读回来的。它们列在条目的 `images` 里：

```json
{"id": "e50", "at": 50, "rev": 121, "kind": "user", "text": "按这两张图改",
 "images": [{"image": "2cf24d…", "width": 1280, "height": 720, "bytes": 312000}, {"why": "gone"}]}
```

- `image` 是编号：原图内容的 SHA-256，64 个小写的十六进制字符。同一张图不管从哪里来、在哪段会话里都是同一个编号，App 可以按它缓存。手机随消息发出的，编号就是
  发出的那个 JPEG 的，所以 App 能认出是自己手里的那张。
- `width`、`height` 是看到的宽高（照片里记着的方向已经算进去），App 先按它留好位置。`bytes` 是原图的字节数。
- 没有 `image` 的取不到了，`why` 是原因：`gone` 是已经清理，或者原来的文件不在了；`broken` 是太大或者内容坏了，不认识的也按它。App 在那个位置说明原因。
- `image` 和 `why` 都没有的还没准备好，知道宽高时先带着 `width`、`height`；好了以后整条重发，通常不到一秒。
- 只有图片的提问，`text` 是空的。

### 取图

内容走 `/v3/files` 上**单独的一条**连接，不和对话抢，也不打断正在传的文件。握手、认设备、标志和第 12 节的「文件的连接」一样。第一个请求是 `media.get` 的
就是取图的连接，以后也只收 `media.get` 和 `ping`；互传的连接上不收 `media.get`，回 `bad_request`。每台设备最多同时 2 条取图的，和互传的分开数。

```json
{"session": "s7", "gen": "g3", "entry": "e50", "image": "2cf24d…", "size": "thumb"}
```

- `size`：`thumb` 是缩略图，长边最多 480 像素的 JPEG；`full` 是原图，原样送来，可能是 JPEG、PNG、WebP、GIF 或 BMP。先取缩略图，点开再取原图。
- 只能取 `entry` 的 `images` 里列着的编号，不收路径。要先在对话的连接上打开这段会话；`gen` 对不上、条目不在了或没有列着时回 `not_found`。
- 取得到时答复 `{"bytes": 48213, "type": "image/jpeg"}`，紧接着就是内容（标志 `2`），一共正好 `bytes` 个字节。
- 取不到时答复 `{"why": "gone"}` 或 `{"why": "broken"}`，后面没有内容。
- 可以不等前一张就发下一个请求，最多 64 个还没轮到的，再多回 `bad_request`。电脑按收到的顺序一张接一张地送：答复和内容不会和别的一张交错。
- App 用标志 `3` 说收到了多少，数的是**这条连接上一共**收到多少字节的内容，不是这一张的。没得到确认的不超过 8 MiB，所以至少每收下 512 KiB 说一次。
- 不想要正在送的那张时，断开这条连接。
- **内容不可信**：App 按 `bytes` 限制大小，解码前先看宽高；解不开只影响这一张。
- 图片在电脑上默认保留 30 天，由用户设置，总大小也有上限。清掉以后条目还在，再取时回 `gone`。App 缓存着的照样能看。
