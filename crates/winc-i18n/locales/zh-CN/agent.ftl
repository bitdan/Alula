# Agent 接入（Claude Code 的 IDE 协议）。

agent-start-failed = 无法启动 Agent 接入：{ $error }
agent-diff-pending = { $agent } 提议修改 { $name }
agent-diff-pending-hint = 审查后点「接受」；关闭差异标签即拒绝
agent-diff-accept = 接受
agent-diff-accepted = 已接受对 { $name } 的修改
agent-diff-rejected = 已拒绝对 { $name } 的修改
agent-diff-side-current = { $name }（当前）
agent-diff-side-proposed = { $name }（提议）
agent-diff-too-large = { $name } 太大，无法在差异中审查
agent-mention-none = 当前标签没有可以发给 Agent 的文件
agent-mention-no-client = 还没有 Agent 连上本窗口：在内置终端里运行 claude
agent-mention-sent = 已把 { $name } 发给 Agent

# Codex（App Server 接法）。

agent-chat-tab = Agent
agent-chat-disabled = 先在设置的「模块」里打开「Agent 接入」
agent-chat-not-busy = Agent 没有在回答
agent-chat-start-failed = 无法启动 { $agent }：{ $error }（需要装好命令行并登录）
agent-chat-switched = 已切换到 { $agent }，开始新的对话
agent-chat-export-title = Agent 对话
agent-chat-you = 你
agent-chat-context = 选中的代码：{ $path } 第 { $first }–{ $last } 行
agent-chat-exit-code = 退出码 { $code }
agent-chat-failed = 失败
agent-chat-ask-command = 想运行：{ $command }
agent-chat-ask-files = 想修改 { $count } 个文件：{ $names }
agent-chat-ask-tool = 想使用：{ $tool }
agent-chat-allow = 允许
agent-chat-deny = 拒绝
agent-chat-allowed = 已允许
agent-chat-declined = 已拒绝
agent-chat-interrupted = 已中断
agent-chat-turn-failed = 失败：{ $error }
agent-chat-error = { $agent } 出错：{ $error }
agent-chat-exited = { $agent } 已退出
agent-chat-exited-with = { $agent } 已退出：
    { $error }
agent-chat-not-found = 找不到 { $agent } 的命令行程序 { $program }：没有安装，或者安装 / 升级没有完成。装好后点「重试」，也可以在设置文件里用 { $key } 指定程序路径。
agent-chat-path-missing = 设置里 { $key } 指定的 { $agent } 程序不存在：{ $path }
agent-chat-retrying = { $agent } 正在重试：{ $error }
agent-chat-export = 导出
agent-chat-placeholder = 向 { $agent } 提问…（Enter 发送，Shift+Enter 换行，@ 引用文件）
agent-chat-empty = 选中代码后在下面提问，选中的代码会一起发给 { $agent }。
agent-chat-working = 正在回答…
agent-chat-tool-add = 新建
agent-chat-tool-delete = 删除
agent-chat-tool-update = 修改
agent-chat-more-lines = …（还有 { $count } 行）
agent-chat-diff = 差异
agent-chat-no-original = 不知道 { $name } 改之前的内容
agent-chat-side-before = { $name }（改之前）
agent-chat-side-now = { $name }（现在）
agent-chat-diff-title = Agent 改动：{ $name }
agent-chat-changes = 改了 { $count } 个文件
agent-chat-keep-all = 全部保留
agent-chat-discard-all = 全部丢弃
agent-chat-discard-confirm = 确认丢弃？
agent-chat-keep = 保留
agent-chat-discard = 丢弃
agent-chat-more-changes = 还有 { $count } 个文件
agent-chat-discard-failed = 无法恢复 { $name }：{ $error }
agent-chat-mentioned = 提到的文件（相对于工作目录，需要时自己读取）：
agent-chat-image-paste-failed = 粘贴的图片没能存下来：{ $error }
agent-chat-took-seconds = 用时 { $s } 秒
agent-chat-took-minutes = 用时 { $m } 分 { $s } 秒
agent-chat-turn-tokens = 输入 { $input } · 输出 { $output }
agent-chat-fold-commands = 运行 { $count } 条命令
agent-chat-fold-thoughts = 思考 { $count } 次
agent-chat-fold-steps = 其他 { $count } 步
agent-chat-fold-failed = { $count } 个失败
agent-chat-copy-answer = 复制
agent-chat-answer-copied = 已复制这一轮的回答
agent-chat-tip-new = 新会话（原来的接着跑）
agent-chat-tip-sessions = 找会话
agent-chat-add-file = 添加文件或照片
agent-chat-add-folder = 添加文件夹
agent-chat-add-mention = 提及文件
agent-chat-add-command = 斜杠命令
agent-chat-tip-add = 添加文件、文件夹或命令
agent-chat-tip-more = 更多
agent-chat-tip-send = 发送
agent-chat-tip-stop = 停止回答
agent-chat-tip-detach = 移除附件
agent-chat-tip-dismiss-live = 不再带上编辑器里的这处选区
agent-chat-tip-copy-answer = 复制这一轮的回答（Markdown）
agent-chat-no-matching-sessions = 没有找到会话
agent-sessions-search = 搜索会话…
agent-session-pin = 置顶
agent-session-unpin = 取消置顶
agent-session-read = 标记为已读
agent-session-unread = 标记为未读
agent-session-archive = 归档
agent-session-unarchive = 取消归档
agent-sessions-pinned = 已置顶
agent-sessions-archived = 已归档 { $count }
agent-sessions-matches = 已归档里还有 { $count } 个匹配
agent-sessions-archive-title = 已归档
agent-sessions-archive-empty = 没有已归档的会话
agent-sessions-cli = 接入命令行会话
agent-sessions-elsewhere = 在「{ $name }」的窗口里打开
agent-sessions-loading = 正在读取…
agent-sessions-none = 没有别的了
agent-sessions-missing = 没找到 { $program }
agent-sessions-login = 需要先登录
agent-sessions-failed = 没读出来
agent-sessions-dir-gone = 打不开这段会话：{ $name } 的目录已经不在了
agent-session-menu-remove = 从列表移除
agent-chat-carry = 换到 { $agent } 继续
agent-chat-carry-detail = 把这段会话转成 { $agent } 的新会话并续上，历史一起带过去
agent-chat-copy-resume = 复制续聊命令
agent-chat-resume-copied = 已复制续聊命令，可以在终端里接着这个会话
agent-chat-carry-failed = 没能换 Agent：{ $error }
agent-chat-carried = 已从 { $from } 换到 { $to } 继续，之前的对话都带过来了（思考过程除外）。在终端里续上：{ $command }
agent-chat-no-commands = 没有匹配的命令
agent-chat-no-files = 没有匹配的文件
menu-attach-to-agent = 发送到 Agent
menu-ask-agent = 问 Agent…
menu-comment-on-diff = 写意见…
menu-quote-to-agent = 引用
agent-chat-nothing-to-attach = 当前标签没有可以发送的内容
agent-chat-title-new = 新会话
agent-chat-model-default = 默认模型
agent-chat-models-loading = 正在读取模型列表…
agent-chat-no-efforts = 这个模型不能选思考强度
agent-chat-export-detail = 在编辑器里打开整段对话，可以选中、复制
agent-mode-config = 按配置
agent-mode-config-detail = 用 Codex 自己的配置（~/.codex/config.toml）
agent-mode-default = 默认
agent-mode-default-detail = 要用工具又没有现成的允许规则时，先问你
agent-mode-plan = 规划
agent-mode-plan-detail = 只读代码、出计划，不改文件、不跑命令
agent-mode-edits = 自动编辑
agent-mode-edits-detail = 改文件不用审批，跑命令仍要审批
agent-mode-bypass = 全自动
agent-mode-bypass-detail = 什么都不审批，直接动手
agent-mode-read-only = 只读
agent-mode-read-only-detail = 只读沙箱：能看不能改，越界时审批
agent-mode-auto = 自动
agent-mode-auto-detail = 可以改工作区里的文件，越界时审批
agent-mode-full = 全自动
agent-mode-full-detail = 不设沙箱、不审批，直接动手
agent-effort-minimal = 最低
agent-effort-low = 低
agent-effort-medium = 中
agent-effort-high = 高
agent-chat-effort = 思考强度
agent-strip-plan = 计划 { $done }/{ $total }
agent-strip-agents = 子代理 { $count }
agent-strip-agents-running = 子代理 { $count } 个运行中
agent-strip-changes = 改动 { $count } +{ $added } −{ $deleted }
agent-chat-resumed = 已续上历史会话，可以接着问
agent-time-hours-ago = { $count } 小时前
agent-time-days-ago = { $count } 天前
agent-chat-models-updating = 正在从 { $agent } 获取最新的模型列表…
agent-chat-allow-always = 总是允许
agent-chat-allow-session = 本次会话都允许
agent-chat-allowed-always = 已允许，以后不再问
agent-chat-allowed-session = 已允许，本次会话不再问

agent-chat-thinking = 思考中…
agent-chat-thought = 思考了 { $secs } 秒
agent-chat-asks = { $agent } 问你
agent-chat-question-hint = 也可以在下面的输入框里写答案，按 Enter 提交
agent-chat-question-confirm = 确定
agent-chat-question-skip = 跳过
agent-chat-answered = 已回答：{ $answers }
agent-chat-question-skipped = 没有回答 Agent 的问题
agent-chat-discard-changed = 已跳过 { $name }，文件在 AI 修改后又有变化
agent-chat-discard-unsaved = 已跳过 { $name }，编辑器中有未保存的修改
agent-chat-discard-unverified = 已跳过 { $name }，无法核实 AI 修改后的文件内容
agent-chat-running = 运行中…
agent-chat-web-search = 网页搜索
agent-chat-ask-permissions = 请求以下权限（仅本轮）{ $permissions }
agent-chat-permission-network = 访问网络
agent-chat-permission-read = 读取 { $path }
agent-chat-permission-write = 写入 { $path }
agent-chat-secret-skipped = 已跳过需要保密输入的问题，聊天框不会隐藏输入
agent-chat-approval-unsupported = 无法完整显示请求的权限或审批选项，未授权
agent-chat-cancel-turn = 取消本轮
agent-chat-turn-cancelled = 已取消本轮
agent-chat-proposal = 实施计划
agent-chat-revise = 修改计划
agent-chat-execute = 开始执行（自动）
agent-chat-execute-prompt = 请按照刚才确认的计划开始实施，完成后验证并汇报结果。
agent-chat-revise-hint = 输入修改意见，按 Enter 更新计划
agent-chat-queued = 待发送 { $count } · { $text }
agent-chat-remove-next = 移除
agent-chat-send-next = 发送下一条
agent-chat-steer = 立即追加
agent-chat-queue = 排队
agent-chat-queue-hint-plain = Enter 排队，回答完自动发出；Shift+Enter 换行
agent-chat-queue-hint = Enter 排队，Ctrl+Enter 立即追加，Shift+Enter 换行
agent-chat-not-steerable = 本轮尚未开始或已经结束，输入已保留
agent-chat-open-failed = 无法建立会话，待发送内容已保留。可以重试或新建对话。{ $error }
agent-chat-retry = 重试
agent-chat-start-new = 新会话
agent-chat-send-failed = 消息未发送，已放回队列。{ $error }
agent-chat-rerouted = 本轮实际使用的模型：{ $model }
agent-chat-mcp-failed = MCP 启动失败：{ $server }
agent-chat-review = 审查更改
agent-chat-review-detail = 在当前对话中审查未提交的更改
agent-chat-review-started = 开始审查
agent-chat-review-ended = 审查完成
agent-chat-compact = 压缩上下文
agent-chat-compact-detail = 总结较早的消息，释放上下文空间
agent-chat-compacting = 正在压缩上下文…
agent-chat-compacted = 上下文已压缩
agent-chat-image-view = 查看图片
agent-chat-image-generation = 生成图片
agent-chat-hook-prompt = 钩子提示
agent-chat-dynamic-tool = 动态工具
agent-chat-sleep = 等待 { $ms } 毫秒
agent-chat-elicitation-unsupported = 已拒绝不支持的 MCP 输入请求

# 没有窗口在看的会话。
agent-chat-left = { $count } 个 Agent 仍在后台运行，再打开它的目录就能看到
agent-chat-parked-asks = 「{ $name }」里的 { $agent } 在等你答复
agent-chat-parked-done = 「{ $name }」里的 { $agent } 这一轮结束了
agent-chat-quit-confirm = 要退出并中断 { $count } 个没做完的 Agent 吗？
agent-chat-quit-confirm-detail = 对话会留着，下次打开后可以接着问。

## 任务总览
agent-chat-parked-failed = 「{ $name }」里的 { $agent } 出错了
agent-tasks-title = 会话
agent-tasks-asking = 等你处理
agent-tasks-failed = 出错
agent-tasks-running = 运行中
agent-tasks-done = 已完成
agent-tasks-idle = 空闲
agent-tasks-show = 查看
agent-tasks-terminal = 终端
agent-tasks-empty = 这个项目还没有会话

agent-tasks-preparing = 准备中
agent-task-new = 新会话
agent-task-place-here = 当前目录
agent-task-place-here-detail = 直接在打开的目录里改
agent-task-place-worktree = 新工作树
agent-task-place-worktree-detail = 从当前分支建一个 agent/… 分支的工作树，在那里改，主目录不受影响。
agent-task-place-dirty = 主目录里没提交的改动不会带过去。
agent-task-creating = 正在从 { $base } 建工作树，分支 { $branch }……
agent-task-ready = 工作树建好了：{ $dir }
agent-task-failed = 建工作树失败：{ $error }
    问题已放回输入框，可以改了再发。
agent-task-lost = 后台任务意外结束
agent-task-menu-open = 打开
agent-session-open-in = 打开方式
agent-session-fork = 分叉
agent-session-copy-id = 复制会话 ID
agent-session-id-copied = 已复制会话 ID
agent-fork-suffix = （分叉）
agent-fork-title = { $title }（分叉）
agent-fork-failed = 会话分叉失败。{ $error }
agent-fork-no-id = 会话分叉失败，Agent 没有返回新的会话 ID。
agent-task-menu-stop = 停止回答
agent-task-menu-remove = 移除会话和工作树…
agent-task-stop-first = Agent 还在回答或等你处理，先停止它再移除
agent-task-remove-elsewhere = 「{ $name }」不在本窗口的仓库里，在它所在仓库的窗口里移除
agent-chat-resume-lost = 上次的会话续不上（Agent 那边没有它的记录），已另起一段，问题照常发出。
agent-chat-ask-plan = 计划写好了，见上面的对话。开始执行吗？
agent-chat-plan-auto = 批准，自动改文件
agent-chat-plan-ask = 批准，逐个审批
agent-chat-plan-revise = 继续规划
agent-chat-plan-approved = 已批准计划，改文件时仍会询问
agent-chat-plan-approved-auto = 已批准计划，改文件不再询问
agent-chat-plan-declined = 没有批准计划
agent-limit-auto = 重置后自动继续
agent-limit-auto-armed = 约 { $when }后自动继续
agent-limit-continue-prompt = 继续
agent-limit-left-minutes = { $count } 分钟
agent-limit-left-hours = { $count } 小时
agent-limit-left-days = { $count } 天
agent-quota-window = { $window } { $percent }%
agent-quota-five-hour = 5 小时
agent-quota-week = 每周
agent-limit-five-hour = 5 小时额度
agent-limit-week = 每周额度
agent-limit-other = 用量额度
agent-limit-used = { $window }已用 { $percent }%
agent-limit-near = { $window }快用完了
agent-limit-reached = { $window }已用完
agent-limit-resets-minutes = ，{ $count } 分钟后重置
agent-limit-resets-hours = ，{ $count } 小时后重置
agent-limit-resets-days = ，{ $count } 天后重置
agent-task-menu-rename = 重命名…
agent-task-menu-compare = 与基准分支比较
agent-task-compare-dirty = 只比较了已提交的内容，没提交的改动在提交视图里看
agent-task-rename-title = 重命名会话
agent-task-rename-placeholder = 留空以使用第一个问题
agent-task-setup-confirm = 要在新工作树里运行准备命令吗？
agent-task-setup-confirm-detail = 此命令来自项目的 .winc/run.json（agent-setup），每次建好新工作树后运行，然后才启动 Agent。它将以当前用户的权限执行，请仅在信任此项目时运行。
agent-task-setup-skip = 跳过
agent-task-setup-running = 正在运行准备命令……
agent-task-setup-failed = 准备命令失败了，Agent 还没启动。可以修好后重试，或者跳过它直接开始。
agent-acp-auth = Antigravity 还没登录。请在终端运行 agy login，或在 Alula 外配置自己的模型接口。使用 Gemini 接口时，若 ~/.gemini/antigravity-cli/settings.json 缺少 modelProvider，请添加 "modelProvider": "gemini"。完成后点“重试”。
agent-acp-login = 打开终端登录
agent-acp-stopped = 已停止
agent-acp-incompatible = Antigravity 的协议版本不兼容，或无法加载此会话。
agent-acp-too-large = Antigravity 的消息过长，连接已关闭。

## 对着差异追问
agent-side-title = 追问
agent-side-note = 只读，不影响主会话
agent-side-back = 返回差异
agent-side-use = 用到主会话
agent-side-windows-sandbox = Codex 尚未配置 Windows 沙箱，无法保证追问只读。请在 Codex 中配置 Windows 沙箱，或改用 Claude 追问。
agent-side-unsupported = 当前平台不支持使用 { $agent } 进行只读追问
agent-side-refused = 追问是只读的，已自动拒绝：{ $what }
agent-side-refused-reason = 这是只读的追问，不能执行这个操作。请只根据已有的代码回答。
agent-side-restarted = 追问闲置后重新开始，前面的问答它已经不记得了
agent-side-answer-label = 追问：{ $question }
agent-side-answer-context =
    关于改动的一次追问
    问：{ $question }
    答：{ $answer }
agent-side-prompt =
    用户正在审查一处代码改动，对其中选中的部分有疑问。请直接回答问题；你只能读文件和查找，不能修改任何东西。

    文件：{ $path }
    位置：{ $side }，第 { $first }–{ $last } 行
    ```
    { $code }
    ```

    问题：{ $question }
agent-review-side-old = 改动前（{ $title }）
agent-review-side-new = 改动后（{ $title }）
agent-review-nothing = 先在差异里选中要说的代码
agent-review-ask = 提问
agent-review-ask-hint = 问 Agent 关于这段代码…

## 差异批注
agent-comments-count = { $count } 条意见
agent-comments-send = 发给 Agent
agent-comments-clear = 清空
agent-comments-save = 保存
agent-comments-delete = 删除
agent-comments-hint = 写一条意见，写完一起发给 Agent…
agent-comments-clear-confirm = 要清空 { $count } 条没发的意见吗？
agent-comments-close-confirm = 还有 { $count } 条意见没发给 Agent
agent-comments-close-detail = 意见不会保存，关闭后就没有了。
agent-comments-discard = 丢弃并关闭
agent-comments-prompt = 我看过改动后写了 { $count } 条意见，请逐条处理：
agent-comments-moved = （位置可能变了，以原文为准）
agent-comments-item =
    { $index }. { $path }，{ $side }，第 { $first }–{ $last } 行{ $moved }
    ```
    { $code }
    ```
    意见：{ $note }

## 本轮改动
agent-turn-title = Agent 本轮的改动
agent-turn-open = 本轮差异
agent-turn-side-before = 本轮之前
agent-turn-side-now = 现在
agent-turn-file-title = { $name }（本轮改动）
agent-turn-none = Agent 这一轮还没有改文件
agent-turn-no-next = 后面没有 Agent 的改动了
agent-turn-no-previous = 前面没有 Agent 的改动了

## 上下文
agent-context-title = 上下文
agent-context-used = 已使用 { $percent }%
agent-context-count = 已使用
agent-context-prompt = 系统提示
agent-context-tools = 系统工具
agent-context-mcp = MCP 工具
agent-context-instructions = MCP 服务器说明
agent-context-agents = 自定义智能体
agent-context-memory = 记忆文件
agent-context-skills = Skills
agent-context-messages = 消息
agent-context-buffer = 自动压缩预留
agent-context-free = 可用空间
agent-context-deferred = { $name }（延迟加载）
agent-context-remaining = 距自动压缩还剩 { $tokens }
agent-context-compact = 压缩会话
agent-oneshot-timeout = { $agent } 没有及时回答
agent-oneshot-sign-in = { $agent } 还没登录，请先在终端里登录
agent-oneshot-empty = { $agent } 没有给出回答
