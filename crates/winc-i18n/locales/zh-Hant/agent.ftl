# Agent 接入（Claude Code 的 IDE 協定）。

agent-start-failed = 無法啟動 Agent 接入：{ $error }
agent-diff-pending = { $agent } 提議修改 { $name }
agent-diff-pending-hint = 審查後點「接受」；關閉差異分頁即拒絕
agent-diff-accept = 接受
agent-diff-accepted = 已接受對 { $name } 的修改
agent-diff-rejected = 已拒絕對 { $name } 的修改
agent-diff-side-current = { $name }（目前）
agent-diff-side-proposed = { $name }（提議）
agent-diff-too-large = { $name } 太大，無法在差異中審查
agent-mention-none = 目前分頁沒有可以傳給 Agent 的檔案
agent-mention-no-client = 還沒有 Agent 連上本視窗：在內建終端機裡執行 claude
agent-mention-sent = 已把 { $name } 傳給 Agent

# Codex（App Server 接法）。

agent-chat-tab = Agent
agent-chat-disabled = 先在設定的「模組」裡開啟「Agent 接入」
agent-chat-not-busy = Agent 沒有在回答
agent-chat-start-failed = 無法啟動 { $agent }：{ $error }（需要裝好命令列並登入）
agent-chat-switched = 已切換到 { $agent }，開始新的對話
agent-chat-export-title = Agent 對話
agent-chat-you = 你
agent-chat-context = 選取的程式碼：{ $path } 第 { $first }–{ $last } 行
agent-chat-exit-code = 結束代碼 { $code }
agent-chat-failed = 失敗
agent-chat-ask-command = 想執行：{ $command }
agent-chat-ask-files = 想修改 { $count } 個檔案：{ $names }
agent-chat-ask-tool = 想使用：{ $tool }
agent-chat-allow = 允許
agent-chat-deny = 拒絕
agent-chat-allowed = 已允許
agent-chat-declined = 已拒絕
agent-chat-interrupted = 已中斷
agent-chat-turn-failed = 失敗：{ $error }
agent-chat-error = { $agent } 出錯：{ $error }
agent-chat-exited = { $agent } 已結束
agent-chat-exited-with = { $agent } 已結束：
    { $error }
agent-chat-not-found = 找不到 { $agent } 的命令列程式 { $program }：沒有安裝，或者安裝 / 升級沒有完成。裝好後點「重試」，也可以在設定檔裡用 { $key } 指定程式路徑。
agent-chat-path-missing = 設定裡 { $key } 指定的 { $agent } 程式不存在：{ $path }
agent-chat-retrying = { $agent } 正在重試：{ $error }
agent-chat-export = 匯出
agent-chat-placeholder = 向 { $agent } 提問…（Enter 送出，Shift+Enter 換行，@ 引用檔案）
agent-chat-empty = 選取程式碼後在下面提問，選取的程式碼會一起傳給 { $agent }。
agent-chat-working = 正在回答…
agent-chat-tool-add = 新增
agent-chat-tool-delete = 刪除
agent-chat-tool-update = 修改
agent-chat-more-lines = …（還有 { $count } 行）
agent-chat-diff = 差異
agent-chat-no-original = 不知道 { $name } 改之前的內容
agent-chat-side-before = { $name }（改之前）
agent-chat-side-now = { $name }（現在）
agent-chat-diff-title = Agent 改動：{ $name }
agent-chat-changes = 改了 { $count } 個檔案
agent-chat-keep-all = 全部保留
agent-chat-discard-all = 全部捨棄
agent-chat-discard-confirm = 確認捨棄？
agent-chat-keep = 保留
agent-chat-discard = 捨棄
agent-chat-more-changes = 還有 { $count } 個檔案
agent-chat-discard-failed = 無法還原 { $name }：{ $error }
agent-chat-mentioned = 提到的檔案（相對於工作目錄，需要時自己讀取）：
agent-chat-image-paste-failed = 貼上的圖片沒能存下來：{ $error }
agent-chat-took-seconds = 用時 { $s } 秒
agent-chat-took-minutes = 用時 { $m } 分 { $s } 秒
agent-chat-turn-tokens = 輸入 { $input } · 輸出 { $output }
agent-chat-fold-commands = 執行 { $count } 條命令
agent-chat-fold-thoughts = 思考 { $count } 次
agent-chat-fold-steps = 其他 { $count } 步
agent-chat-fold-failed = { $count } 個失敗
agent-chat-copy-answer = 複製
agent-chat-answer-copied = 已複製這一輪的回答
agent-chat-tip-new = 新工作階段（原來的繼續執行）
agent-chat-tip-sessions = 尋找工作階段
agent-chat-add-file = 新增檔案或照片
agent-chat-add-folder = 新增資料夾
agent-chat-add-mention = 提及檔案
agent-chat-add-command = 斜線命令
agent-chat-tip-add = 新增檔案、資料夾或命令
agent-chat-tip-more = 更多
agent-chat-tip-send = 送出
agent-chat-tip-stop = 停止回答
agent-chat-tip-detach = 移除附件
agent-chat-tip-dismiss-live = 不再帶上編輯器裡的這處選取範圍
agent-chat-tip-copy-answer = 複製這一輪的回答（Markdown）
agent-chat-no-matching-sessions = 找不到工作階段
agent-sessions-search = 搜尋工作階段…
agent-session-pin = 置頂
agent-session-unpin = 取消置頂
agent-session-read = 標記為已讀
agent-session-unread = 標記為未讀
agent-session-archive = 封存
agent-session-unarchive = 取消封存
agent-sessions-pinned = 已置頂
agent-sessions-archived = 已封存 { $count }
agent-sessions-matches = 已封存裡還有 { $count } 個符合項目
agent-sessions-archive-title = 已封存
agent-sessions-archive-empty = 沒有已封存的工作階段
agent-sessions-cli = 接入命令列工作階段
agent-sessions-elsewhere = 在「{ $name }」的視窗裡開啟
agent-sessions-loading = 正在讀取…
agent-sessions-none = 沒有別的了
agent-sessions-missing = 找不到 { $program }
agent-sessions-login = 需要先登入
agent-sessions-failed = 沒讀出來
agent-sessions-dir-gone = 無法開啟這段工作階段：{ $name } 的目錄已經不在了
agent-session-menu-remove = 從清單移除
agent-chat-carry = 換到 { $agent } 繼續
agent-chat-carry-detail = 把這段工作階段轉成 { $agent } 的新工作階段並接上，歷史一起帶過去
agent-chat-copy-resume = 複製續聊命令
agent-chat-resume-copied = 已複製續聊命令，可以在終端機裡接著這個工作階段
agent-chat-carry-failed = 沒能換 Agent：{ $error }
agent-chat-carried = 已從 { $from } 換到 { $to } 繼續，之前的對話都帶過來了（思考過程除外）。在終端機裡接上：{ $command }
agent-chat-no-commands = 沒有符合的命令
agent-chat-no-files = 沒有符合的檔案
menu-attach-to-agent = 傳送到 Agent
menu-ask-agent = 問 Agent…
menu-comment-on-diff = 寫意見…
menu-quote-to-agent = 引用
agent-chat-nothing-to-attach = 目前分頁沒有可以傳送的內容
agent-chat-title-new = 新工作階段
agent-chat-model-default = 預設模型
agent-chat-models-loading = 正在讀取模型清單…
agent-chat-no-efforts = 這個模型不能選思考強度
agent-chat-export-detail = 在編輯器裡開啟整段對話，可以選取、複製
agent-mode-config = 依設定
agent-mode-config-detail = 用 Codex 自己的設定（~/.codex/config.toml）
agent-mode-default = 預設
agent-mode-default-detail = 要用工具又沒有現成的允許規則時，先問你
agent-mode-plan = 規劃
agent-mode-plan-detail = 只讀程式碼、出計畫，不改檔案、不跑命令
agent-mode-edits = 自動編輯
agent-mode-edits-detail = 改檔案不用審批，跑命令仍要審批
agent-mode-bypass = 全自動
agent-mode-bypass-detail = 什麼都不審批，直接動手
agent-mode-read-only = 唯讀
agent-mode-read-only-detail = 唯讀沙盒：能看不能改，越界時審批
agent-mode-auto = 自動
agent-mode-auto-detail = 可以改工作區裡的檔案，越界時審批
agent-mode-full = 全自動
agent-mode-full-detail = 不設沙盒、不審批，直接動手
agent-effort-minimal = 最低
agent-effort-low = 低
agent-effort-medium = 中
agent-effort-high = 高
agent-chat-effort = 思考強度
agent-strip-plan = 計畫 { $done }/{ $total }
agent-strip-agents = 子代理 { $count }
agent-strip-agents-running = 子代理 { $count } 個執行中
agent-strip-changes = 改動 { $count } +{ $added } −{ $deleted }
agent-chat-resumed = 已接上歷史工作階段，可以接著問
agent-time-hours-ago = { $count } 小時前
agent-time-days-ago = { $count } 天前
agent-chat-models-updating = 正在從 { $agent } 取得最新的模型清單…
agent-chat-allow-always = 一律允許
agent-chat-allow-session = 本次工作階段都允許
agent-chat-allowed-always = 已允許，以後不再問
agent-chat-allowed-session = 已允許，本次工作階段不再問

agent-chat-thinking = 思考中…
agent-chat-thought = 思考了 { $secs } 秒
agent-chat-asks = { $agent } 問你
agent-chat-question-hint = 也可以在下面的輸入框裡寫答案，按 Enter 送出
agent-chat-question-confirm = 確定
agent-chat-question-skip = 略過
agent-chat-answered = 已回答：{ $answers }
agent-chat-question-skipped = 沒有回答 Agent 的問題
agent-chat-discard-changed = 已略過 { $name }，檔案在 AI 修改後又有變化
agent-chat-discard-unsaved = 已略過 { $name }，編輯器中有未儲存的修改
agent-chat-discard-unverified = 已略過 { $name }，無法核實 AI 修改後的檔案內容
agent-chat-running = 執行中…
agent-chat-web-search = 網頁搜尋
agent-chat-ask-permissions = 請求以下權限（僅本輪）{ $permissions }
agent-chat-permission-network = 存取網路
agent-chat-permission-read = 讀取 { $path }
agent-chat-permission-write = 寫入 { $path }
agent-chat-secret-skipped = 已略過需要保密輸入的問題，聊天框不會隱藏輸入
agent-chat-approval-unsupported = 無法完整顯示請求的權限或審批選項，未授權
agent-chat-cancel-turn = 取消本輪
agent-chat-turn-cancelled = 已取消本輪
agent-chat-proposal = 實施計畫
agent-chat-revise = 修改計畫
agent-chat-execute = 開始執行（自動）
agent-chat-execute-prompt = 請按照剛才確認的計畫開始實施，完成後驗證並回報結果。
agent-chat-revise-hint = 輸入修改意見，按 Enter 更新計畫
agent-chat-queued = 待傳送 { $count } · { $text }
agent-chat-remove-next = 移除
agent-chat-send-next = 傳送下一則
agent-chat-steer = 立即追加
agent-chat-queue = 排隊
agent-chat-queue-hint-plain = Enter 排隊，回答完自動送出；Shift+Enter 換行
agent-chat-queue-hint = Enter 排隊，Ctrl+Enter 立即追加，Shift+Enter 換行
agent-chat-not-steerable = 本輪尚未開始或已經結束，輸入已保留
agent-chat-open-failed = 無法建立工作階段，待傳送內容已保留。可以重試或新增對話。{ $error }
agent-chat-retry = 重試
agent-chat-start-new = 新工作階段
agent-chat-send-failed = 訊息未送出，已放回佇列。{ $error }
agent-chat-rerouted = 本輪實際使用的模型：{ $model }
agent-chat-mcp-failed = MCP 啟動失敗：{ $server }
agent-chat-review = 審查變更
agent-chat-review-detail = 在目前對話中審查未提交的變更
agent-chat-review-started = 開始審查
agent-chat-review-ended = 審查完成
agent-chat-compact = 壓縮上下文
agent-chat-compact-detail = 摘要較早的訊息，釋放上下文空間
agent-chat-compacting = 正在壓縮上下文…
agent-chat-compacted = 上下文已壓縮
agent-chat-image-view = 檢視圖片
agent-chat-image-generation = 產生圖片
agent-chat-hook-prompt = Hook 提示
agent-chat-dynamic-tool = 動態工具
agent-chat-sleep = 等待 { $ms } 毫秒
agent-chat-elicitation-unsupported = 已拒絕不支援的 MCP 輸入請求

# 沒有視窗在看的工作階段。
agent-chat-left = { $count } 個 Agent 仍在背景執行，再開啟它的目錄就能看到
agent-chat-parked-asks = 「{ $name }」裡的 { $agent } 在等你答覆
agent-chat-parked-done = 「{ $name }」裡的 { $agent } 這一輪結束了
agent-chat-quit-confirm = 要結束並中斷 { $count } 個沒做完的 Agent 嗎？
agent-chat-quit-confirm-detail = 對話會留著，下次開啟後可以接著問。

## 任務總覽
agent-chat-parked-failed = 「{ $name }」裡的 { $agent } 出錯了
agent-tasks-title = 工作階段
agent-tasks-asking = 等你處理
agent-tasks-failed = 出錯
agent-tasks-running = 執行中
agent-tasks-done = 已完成
agent-tasks-idle = 閒置
agent-tasks-show = 檢視
agent-tasks-terminal = 終端機
agent-tasks-empty = 這個專案還沒有工作階段

agent-tasks-preparing = 準備中
agent-task-new = 新工作階段
agent-task-place-here = 目前目錄
agent-task-place-here-detail = 直接在開啟的目錄裡改
agent-task-place-worktree = 新工作樹
agent-task-place-worktree-detail = 從目前分支建一個 agent/… 分支的工作樹，在那裡改，主目錄不受影響。
agent-task-place-dirty = 主目錄裡沒提交的改動不會帶過去。
agent-task-creating = 正在從 { $base } 建立工作樹，分支 { $branch }……
agent-task-ready = 工作樹建好了：{ $dir }
agent-task-failed = 建立工作樹失敗：{ $error }
    問題已放回輸入框，可以改了再送出。
agent-task-lost = 背景工作意外結束
agent-task-menu-open = 開啟
agent-session-open-in = 開啟方式
agent-session-fork = 分叉
agent-session-copy-id = 複製工作階段 ID
agent-session-id-copied = 已複製工作階段 ID
agent-fork-suffix = （分叉）
agent-fork-title = { $title }（分叉）
agent-fork-failed = 工作階段分叉失敗。{ $error }
agent-fork-no-id = 工作階段分叉失敗，Agent 沒有傳回新的工作階段 ID。
agent-task-menu-stop = 停止回答
agent-task-menu-remove = 移除工作階段和工作樹…
agent-task-stop-first = Agent 還在回答或等你處理，先停止它再移除
agent-task-remove-elsewhere = 「{ $name }」不在本視窗的存放庫裡，請在它所在存放庫的視窗裡移除
agent-chat-resume-lost = 上次的工作階段接不上（Agent 那邊沒有它的紀錄），已另起一段，問題照常送出。
agent-chat-ask-plan = 計畫寫好了，見上面的對話。開始執行嗎？
agent-chat-plan-auto = 核准，自動改檔案
agent-chat-plan-ask = 核准，逐一審批
agent-chat-plan-revise = 繼續規劃
agent-chat-plan-approved = 已核准計畫，改檔案時仍會詢問
agent-chat-plan-approved-auto = 已核准計畫，改檔案不再詢問
agent-chat-plan-declined = 沒有核准計畫
agent-limit-auto = 重設後自動繼續
agent-limit-auto-armed = 約 { $when }後自動繼續
agent-limit-continue-prompt = 繼續
agent-limit-left-minutes = { $count } 分鐘
agent-limit-left-hours = { $count } 小時
agent-limit-left-days = { $count } 天
agent-quota-window = { $window } { $percent }%
agent-quota-five-hour = 5 小時
agent-quota-week = 每週
agent-limit-five-hour = 5 小時額度
agent-limit-week = 每週額度
agent-limit-other = 用量額度
agent-limit-used = { $window }已用 { $percent }%
agent-limit-near = { $window }快用完了
agent-limit-reached = { $window }已用完
agent-limit-resets-minutes = ，{ $count } 分鐘後重設
agent-limit-resets-hours = ，{ $count } 小時後重設
agent-limit-resets-days = ，{ $count } 天後重設
agent-task-menu-rename = 重新命名…
agent-task-menu-compare = 與基準分支比較
agent-task-compare-dirty = 只比較了已提交的內容，沒提交的變更在提交檢視裡看
agent-task-rename-title = 重新命名工作階段
agent-task-rename-placeholder = 留空以使用第一個問題
agent-task-setup-confirm = 要在新工作樹裡執行準備命令嗎？
agent-task-setup-confirm-detail = 此命令來自專案的 .winc/run.json（agent-setup），每次建好新工作樹後執行，然後才啟動 Agent。它將以目前使用者的權限執行，請僅在信任此專案時執行。
agent-task-setup-skip = 略過
agent-task-setup-running = 正在執行準備命令……
agent-task-setup-failed = 準備命令失敗了，Agent 還沒啟動。可以修好後重試，或者略過它直接開始。
agent-acp-auth = Antigravity 尚未登入。請在終端機執行 agy login，或在 Alula 外設定自己的模型介面。使用 Gemini 介面時，若 ~/.gemini/antigravity-cli/settings.json 缺少 modelProvider，請加入 "modelProvider": "gemini"。完成後點選「重試」。
agent-acp-login = 開啟終端機登入
agent-acp-stopped = 已停止
agent-acp-incompatible = Antigravity 的通訊協定版本不相容，或無法載入此工作階段。
agent-acp-too-large = Antigravity 的訊息過長，連線已關閉。

## 對著差異追問
agent-side-title = 追問
agent-side-note = 唯讀，不影響主工作階段
agent-side-back = 返回差異
agent-side-use = 用到主工作階段
agent-side-windows-sandbox = Codex 尚未設定 Windows 沙箱，無法保證追問為唯讀。請在 Codex 中設定 Windows 沙箱，或改用 Claude 追問。
agent-side-unsupported = 目前平台不支援使用 { $agent } 進行唯讀追問
agent-side-refused = 追問是唯讀的，已自動拒絕：{ $what }
agent-side-refused-reason = 這是唯讀的追問，不能執行這個操作。請只根據現有的程式碼回答。
agent-side-restarted = 追問閒置後重新開始，前面的問答它已經不記得了
agent-side-answer-label = 追問：{ $question }
agent-side-answer-context =
    關於改動的一次追問
    問：{ $question }
    答：{ $answer }
agent-side-prompt =
    使用者正在審查一處程式碼改動，對其中選取的部分有疑問。請直接回答問題；你只能讀取檔案和搜尋，不能修改任何東西。

    檔案：{ $path }
    位置：{ $side }，第 { $first }–{ $last } 行
    ```
    { $code }
    ```

    問題：{ $question }
agent-review-side-old = 改動前（{ $title }）
agent-review-side-new = 改動後（{ $title }）
agent-review-nothing = 先在差異裡選取要說的程式碼
agent-review-ask = 提問
agent-review-ask-hint = 問 Agent 關於這段程式碼…

## 差異批註
agent-comments-count = { $count } 條意見
agent-comments-send = 傳給 Agent
agent-comments-clear = 清空
agent-comments-save = 儲存
agent-comments-delete = 刪除
agent-comments-hint = 寫一條意見，寫完一起傳給 Agent…
agent-comments-clear-confirm = 要清空 { $count } 條沒傳送的意見嗎？
agent-comments-close-confirm = 還有 { $count } 條意見沒傳給 Agent
agent-comments-close-detail = 意見不會儲存，關閉後就沒有了。
agent-comments-discard = 捨棄並關閉
agent-comments-prompt = 我看過改動後寫了 { $count } 條意見，請逐條處理：
agent-comments-moved = （位置可能變了，以原文為準）
agent-comments-item =
    { $index }. { $path }，{ $side }，第 { $first }–{ $last } 行{ $moved }
    ```
    { $code }
    ```
    意見：{ $note }

## 本輪改動
agent-turn-title = Agent 本輪的改動
agent-turn-open = 本輪差異
agent-turn-side-before = 本輪之前
agent-turn-side-now = 現在
agent-turn-file-title = { $name }（本輪改動）
agent-turn-none = Agent 這一輪還沒有改檔案
agent-turn-no-next = 後面沒有 Agent 的改動了
agent-turn-no-previous = 前面沒有 Agent 的改動了

## 上下文
agent-context-title = 上下文
agent-context-used = 已使用 { $percent }%
agent-context-count = 已使用
agent-context-prompt = 系統提示
agent-context-tools = 系統工具
agent-context-mcp = MCP 工具
agent-context-instructions = MCP 伺服器說明
agent-context-agents = 自訂智慧體
agent-context-memory = 記憶檔案
agent-context-skills = Skills
agent-context-messages = 訊息
agent-context-buffer = 自動壓縮預留
agent-context-free = 可用空間
agent-context-deferred = { $name }（延遲載入）
agent-context-remaining = 距自動壓縮還剩 { $tokens }
agent-context-compact = 壓縮對話
agent-oneshot-timeout = { $agent } 沒有及時回答
agent-oneshot-sign-in = { $agent } 尚未登入，請先在終端機裡登入
agent-oneshot-empty = { $agent } 沒有給出回答
