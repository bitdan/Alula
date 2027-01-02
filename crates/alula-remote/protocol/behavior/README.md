# 行为用例

安卓（`mobile-android/`）和 iOS（`mobile-ios/`）的原生 App 各写一份逻辑，靠这些文件保证行为一致：同样的经过，两边必须得到
同样的结果。改规则时先改这里，再同时改两边。电脑端不用它们。

| 文件 | 内容 | 读它的测试 |
|---|---|---|
| `connection.json` | 配对、选地址、更新地址、心跳、重连、连接状态 | `BehaviorTest(s)` |
| `messages.json` | 发消息不丢不重、草稿、停止和放行 | 同上 |
| `sessions.json` | 会话列表、对话的增量和分页、本地缓存 | 同上 |
| `actions.json` | 答复卡片、换选项、新建对话、换 Agent | 同上 |
| `finish.json` | 开 PR、看检查结果并交给 Agent、回退对话、移除工作树 | 同上 |
| `images.json` | 引用和图片：分块传、断线续传、什么时候删 | 同上 |
| `notices.json` | 什么时候提醒、什么时候撤回 | 同上 |
| `setups.json` | 上面几个文件共用的开头 | 同上 |
| `choices.json` | 提问的答法、引用的写法、能选哪些模式、新建时先选什么、哪些字是在说一个 Issue | `ChoicesTest(s)` |
| `lists.json` | 「聊天」里怎么分组、「总览」列哪些、一行进展说什么、一段会话能做什么、搜索、行的顺序、一轮的回答、时间和数字的写法 | `ListsTest(s)` |
| `files.json` | 回答里哪些文字是文件、在第几行，内容和差异怎么分成一行一行 | `FilesTest(s)` |
| `progress.json` | 哪些链接是 PR 的网页，计划、子代理和后台任务各数出多少，用时怎么算 | `ProgressTest(s)` |
| `markdown.json` | Markdown 解析成什么 | `MarkdownTest(s)` |

## 一步一步的用例

`connection`、`messages`、`sessions`、`actions`、`finish`、`images`、`notices` 里，每条用例有 `name`、`after`（先做 `setups.json` 里的哪一段，可以没有）和 `steps`。App 是真的，外面的世界是假的：

- 网络没有延迟。每一步以后，已经发出的都送到，两边都处理完。
- 单调时钟只在 `pass` 时前进，系统时间还可以通过 `wall_shift` 调整。
- 加密是真的，电脑那一边由测试扮演。`ping` 自动回答，别的请求排着队，由用例逐个答复。

每一步是一个对象，第一个键说明做什么：

| 步骤 | 意思 |
|---|---|
| `{"app": "…"}` | 用户或系统对 App 做的事，见下 |
| `{"host": 地址, "is": "…"}` | 这个地址从现在起：`answering` 正常；`refusing` 马上拒绝；`silent` 什么都不回，也不断开；`stranger` 是另一台电脑，密钥不同。没说过的地址是 `silent` |
| `{"pass": 毫秒}` | 单调时钟和系统时间一起前进 |
| `{"wall_shift": 毫秒}` | 只调整系统时间（Unix 毫秒），负值表示回拨，不触发定时器 |
| `{"cut": true}` | 连接断开 |
| `{"batch": [{"t":"event","event":"…","data":{}}, …]}` | 电脑在同一容器中发出多个事件，按顺序处理 |
| `{"event": "…", "data": {}}` | 电脑发出事件 |
| `{"hello": {}}` | 下一个请求必须是 `hello`，成功。写出的字段换掉平时的：`epoch` 是 `one`，权限是 `operate`，电脑叫 `PC`，协商 eventBatch 为 32，没有会话 |
| `{"request": op, "args": {}, "id": "$名字", "data": {}}` | 下一个请求必须是它，`args` 里写出的都要对上。`data` 是成功的答复，`error` 是出错的答复，都没有就不答复 |
| `{"answer": "$名字", "data": {}}` | 现在才答复前面的请求，`error` 是出错的答复 |
| `{"no_requests": true}` | 没有还没处理的请求 |
| `{"different": ["$甲", "$乙"]}` | 两个请求的编号不同 |
| `{"ignore_pings": true}` | 从现在起不回答 `ping` |
| `{"expect": {}}` | App 现在应该是什么样，见下 |

`$名字` 第一次出现时记下那个请求的编号，以后表示同一个编号。

步骤 `{"disk_full": true}` 模拟手机存储无法写入，设为 `false` 恢复写入。重试和丢弃可以用 `index` 指定发件箱中从零开始的位置。

**`app` 能做的事**：`pair`（`addresses`）、`cancel_pairing`、`restart`（系统直接结束 App，用户再打开）、`foreground`、
`background`（`kept`：系统允许留在后台）、`network`（`on`）、`retry`、`open`、`close`、`earlier`（往前翻）、`fetch`
（取全文）、`draft`、`send`（`when`，`times` 是把文字重复几遍）、`retry_message`、`discard_message`、`stop_turn`、
`next_queued`、`seen`、`answer_card`（`card`，`answer` 和约定里的写法一样）、`mode`、`model`（`model` 或 `effort`）、`mute`、
`model_options`、`start_options`、`folders`（`path`）、`issues`（`project`、`repo`、`search`）、`issue`（`project`、`repo`、`issue`）、`start`（可以带 `issue`）、`carry`、`fork`（`entry`）、`fork_all`、
`pin`（`pinned`）、`unread`（`unread`）、`rename`（`name`）、`archive`（`warned`）、`delete`（`forever`、`warned`）、`archive_list`、`archive_preview`（`record`，结果为消息正文数组）、`restore`（`record`）、
`delete_archived`（`record`、`forever`）、`changes`、`diff`（`path`）、`file`（`path`）、`task_output`（`task`，
`known` 是哪个结果里的，当作手里的）、`stop_task`（`task`）、`pulls`、`prepare_pull`、`write_pull`（`mark`）、
`create_pull`（`mark`、`title`、`body`、`base`、`draft`）、`pull_checks`（`url`）、`prepare_hand`（`mark`，`what` 是 `checks` 或
`opinions`）、`send_hand`（`hand`）、`revert`（`entry`）、`check_tree`、`remove_tree`（`mark`、`delete_branch`）、`quote`、`remove_quote`（`index`）、`add_images`
（`sizes` 是各张的字节数，`ids` 依次给留下的起名）、`remove_image`、`delete_draft`、`send_draft`（`for_images`：只有图片时的文字）、
`look_at`（眼前只有这一段会话；不写 `session` 是会话列表，什么都看得到）、`open_notice`（点了那段会话的提醒）、`opened`
（那段会话已经到眼前）、`settings`（`stays_connected`、`notifies_done`）、`forget`（解除配对）。
`discard_message` 也可以用 `index` 说第几条。图片的第 n 个字节是 n 除以 251 的余数，`image.put` 的内容由测试核对。

**`expect` 能看的**：对象里只比较写出的字段，列表要一样长。

| 名字 | 内容 |
|---|---|
| `status` | `connecting` `online` `reconnecting` `no_network` `unreachable` `quit` `disabled` `replaced` `revoked` `update_app` `update_computer` |
| `computers` `removed_by` | 配对过的电脑的名字；刚把这台设备撤销的那台 |
| `addresses` `in_use` | 存着的这台电脑的地址，按存着的次序；现在连着用的是哪个，没连着时为空 |
| `name` `access` `present` `drafts` `outbox` `sessions` | 这台电脑的状态。`sessions` 里 `key` 是 App 自己的编号，`gone` 是已经不在电脑上 |
| `limits` `archive` `sees_files` `sees_progress` `can_finish` `upload` `answered` | 能带多少图片；能不能看已归档的；能不能看改动和文件；能不能看进度和 PR；能不能收尾；正在传的消息和进度；已经答过、还没消失的卡片 |
| `views` `entries` `more` | 各段对话：手里的是 `cached`、`opening`、`current` 还是 `missing`；各条的文字；前面还有没有 |
| `progress` | 各段会话的进度：计划和子代理是各项的 `state`，后台任务是各项的 `id`。还没收到的是空的 |
| `results` | 有答复的操作的结果，按 `result` 里起的名字。配对的叫 `pair`；问选项的是各项的 `id` 或 `path`；已归档的是各段的 `record`；改动是各个文件的 `path`；差异和文件是内容，没有时是 `why`；后台任务的输出是文字；PR 是各个的 `url`；能不能开 PR 和移除工作树是 `branch`，写好的是标题，开好的 PR 是 `url`，检查结果是各项的「名字: 状态」，要交给 Agent 的是全文，这几样没做成时是 `why`；列出的 Issue 是各项的「仓库#编号」，没列出来时只有「仓库: `why`」；一个 Issue 是它的标题；新建的是新会话的 `key`，没开始时是 `why` |
| `pings` | 上次看过以后收到的 `ping` 的参数 |
| `attempts` `connections` | 一共打开过几次网络连接；现在握过手的有几个 |
| `notices` `told` | 现在显示着的提醒；上次看过以后一共响了几次 |
| `busy` | 有 Agent 在做事，值得不让设备睡着 |
| `selected` `opening` | 选着的会话；是不是刚从提醒点进来、还没到眼前 |
| `settings` | 提醒的选择 |
| `files` | 这台电脑在手机上存了几个文件，不算对话里图片的缓存 |

## `lists.json`

- `groups`：收藏的会话和各个项目。`asking` 是等你处理的个数，`top` 是一行里说的那一段，`at` 是排序用的时刻。
- `overview`：「总览」的前三节，`waiting` 的个数也是图标上的数字。
- `briefs`：一行进展该怎么写：`asking` 是等着答复什么，`step` 和 `steps` 是计划第几步，`said` 是最后一段回答或出错的开头，`"state"`
  是只写状态。

## `files.json`

- `links`：Markdown 链接的地址、它指的文件和行号，都为空的不是文件。`code`：同样，是行内代码里的文字，写法要更像路径才算。
- `lines`：`text` 分成的各行和行号。长于 `limit` 的一行分成几段，后面几段没有行号。
- `marks`：差异里的一行是什么：`place`（`@@` 开头，在哪一处）、`added`、`deleted`、`same`。

## `progress.json`

- `pages`：`pull.list` 给的 `url` 能不能打开，只有真的是 PR 的网页才行。
- `strips`：输入框上方那一条上的数字，没有内容的一项是空的。`plan` 是做完几步、一共几步，`agents` 和 `tasks` 是在运行几个、一共几个。
- `took`：一项用了多少秒：结束了的按 `took`，还在运行的从 `since` 算到 `now`。舍去不满一秒的，至少是 1。

## `markdown.json`

`text` 解析后应该是 `blocks`，复制出来的文字应该是 `plain`（没写就不比较）。

- 段落是一个列表；标题 `{"heading": 级别, "text": […]}`；代码 `{"code": 文字, "language": …}`；引用 `{"quote": [块]}`；
  列表 `{"items": [[块]], "start": 第一个编号, "done": [真、假或空]}`；表格 `{"table": [[[…]]]}`；分隔线 `"rule"`。
- 文字没有样式时是字符串，有样式时是 `{"文字": "bold italic struck code link=网址"}`。
