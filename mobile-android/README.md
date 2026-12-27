# Alula Android

[Alula](../README.md) 的安卓原生 App，Kotlin + Jetpack Compose。它和 iOS 的 [`mobile-ios/`](../mobile-ios/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

**现状：能用，已经替换了旧的 Expo App。** 真机上还在试，见[功能](#功能)。正式版在 [Releases](https://github.com/bitdan/Alula/releases) 里名为「Alula Android」的那几项；装上以后，新版在 App 里更新。

## 功能

已调试：在模拟器里和假电脑走过；已写：只编译和测过逻辑，还没在屏幕上试；真机还没有全部确认。

| 功能 | 状态 | 说明 |
| --- | --- | --- |
| 配对 | 已调试 | 扫码（还没用真相机试）、粘贴链接、确认地址 |
| 连接 | 已调试 | 多个地址同时试、多台电脑、断线重连 |
| 聊天列表 | 已调试 | 收藏的会话在最上面，接着是项目和电脑，最近用过的在前，几台电脑的合在一起。项目点开是它的会话，每段一行进度；有会话在等你时项目上显示几段。能搜索。右上角的「＋」选项目、电脑，或从 Issue 新建、打开别的文件夹、连接另一台电脑 |
| 总览 | 已调试 | 等你处理的当场回答；正在进行的会话和文件；刚做完的；Claude 和 Codex 剩余的额度，开着时每分钟问一次。底栏图标上的数字是等你处理的段数。只读的设备只能看 |
| 和电脑互传 | 已调试 | 每台电脑是一个聊天，发文字、文件和照片，不会触发 Agent。离线时排队，断了接着传。收到的在「下载/Alula」里 |
| 设置 | 已调试 | 电脑、通知、外观（颜色和字号）、数据与存储（图片自动加载、清理缓存）、关于 |
| 管理会话 | 已调试 | 长按一行，或在会话选项里：收藏、标为未读、重命名、分叉整段、静音、归档、删除。能做哪些由电脑按会话的状态说，只读的设备只有静音；删除前先确认，说明哪些留着。列表最下面进「已归档」，点一段取消归档或删除 |
| 对话 | 已调试 | 流式回答、工具、差异、长输出点开再取 |
| 改动和文件 | 已调试 | 标题右边的「改动」列出这段会话改过的文件，点一个看差异，再点「打开文件」看内容。改文件的步骤和回答里的文件名也能点开。只能看，只有会话文件夹里的；太长的只显示开头，二进制的不显示。只读的设备能看改动，不能打开文件；电脑版本旧时没有入口 |
| 会话的进度 | 已调试 | 输入框上面一条列出计划、子代理、后台任务和开过的 PR，有哪样才显示哪样，点开看详细的。计划看做到哪一步；子代理和后台任务看状态和用时；后台任务点开看命令、结果和输出的末尾，运行中的每 2 秒更新一次，能停止这一个。PR 在聊天列表里也有图标和数量，点开看标题和状态。只读的设备能看，不能停止；电脑版本旧时没有入口 |
| 从 Issue 新建 | 已调试 | 「新聊天」里多一行「Issue」：选仓库，列出开着的，可以搜，也可以写编号或粘贴链接。选好后填上要求和分支，内容能看全文，会一起发给 Agent，一定在新工作树里做。电脑上已经没有看过的那一份时不开始，重新读一遍。电脑版本旧时没有这一行 |
| 收尾 | 已调试 | 长按一行，或在会话选项里：「开 PR」先列出要推的分支、仓库、提交和没提交的文件，可以让 Agent 写标题和说明，确认后才推送；「移除工作树」先列出会丢什么，再选留不留分支，最后再问一次。点开一个 PR 看检查结果和评审意见，看过要发的内容再交给 Agent。长按一条提问可以退回到它之前，提问放回输入框，文件不变；只有支持的 Agent 才有。没做成时说明原因和做到了哪一步。只读的设备只能看检查结果；电脑版本旧时没有入口 |
| 输入和发消息 | 已调试 | 草稿、排队、马上追加、停止、不丢不重 |
| 卡片 | 已调试 | 审批、计划、多题提问。命令完整显示、自动换行，不折叠；答过的变淡，别处答了就消失。新工作树的准备命令也在这里同意，拒绝后会话撤掉，回到列表 |
| 选项 | 已调试 | 模型、思考强度、权限模式、静音。电脑上允许过全自动的设备，点一下就切，不再验证；只对那段会话生效，标题和输入框上写着「全自动」 |
| 新建和换 Agent | 已调试 | 项目、文件夹、新工作树、Agent、模型、权限；换 Agent 时带上历史 |
| 图片 | 已调试 | 选图、拍照，每张重新画一遍再压缩，不带位置、时间和相机信息；断线后接着传。还没试过拍照 |
| 选字 | 已调试 | 长按后可以跨段、跨消息拖动选择，菜单里有复制和引用 |
| 通知 | 已调试 | 见[通知和后台连接](#通知和后台连接)。锁屏后长时间连接、耗电和 vivo 的限制要在真机上试 |
| 更新 | 已调试 | 见[应用内更新](#应用内更新)。用本机的假清单试过，还没从正式的清单更新过 |
| 布局 | 已调试 | 单栏、两栏、旋转、深浅色、大字体；分屏还没试 |

## 结构

| 位置 | 内容 | 对应 iOS 的 |
| --- | --- | --- |
| `protocol/` | 消息类型和解析、请求、分段、配对链接、Noise 加密。纯 Kotlin，不能引用 `android.*`，不开模拟器就能测 | `Logic/Sources/AlulaProtocol` |
| `connection/` | 选地址、配对、握手、心跳、重连；`Link` 让一台电脑一直连着 | `Logic/Sources/AlulaConnection` |
| `sync/` | 会话和对话的副本、草稿、待发消息和图片、卡片和选项、多台电脑、列表的顺序 | `Logic/Sources/AlulaSync` |
| `notify/` | 什么时候提醒、什么时候撤回 | `Logic/Sources/AlulaNotify` |
| `update/` | 应用内更新：核对清单、下载和安装的各个状态 | 没有 |
| `markdown/` | Markdown 解析和流式更新 | `Logic/Sources/AlulaMarkdown` |
| `app/` | 应用本身，最低 Android 10。`platform/` 接系统（网络、加密存储、线程、图片、后台服务和通知、安装更新），`ui/` 是界面 | `App/` |
| `app/src/sharedTest` | 和假电脑握手的测试代码，电脑上和设备上的测试都用它 | |
| `gradle/libs.versions.toml` | 所有依赖的版本 | |

除了 `app` 都是纯 Kotlin 模块，不能引用 `android.*`，不开模拟器就能测。网络、存储、时钟都由外面传进去（`ConnectionTools`、`Storage`）。

逻辑只在一个线程上跑：不加锁，也没有挂起函数，进来一件事就处理完一件。`app` 负责把界面的操作和网络的回调都送到这个线程；状态用 `StateFlow` 给界面看。这样写，同样的经过在测试里总是得到同样的结果。

两端的逻辑靠[行为用例](../crates/alula-remote/protocol/behavior/README.md)保持一致：断线、重连、重发这些规则写成一步一步的经过，两端的测试读同一份。

正式版的包名是 `io.github.bitdan.alula`，开发版（debug）是 `io.github.bitdan.alula.dev`，名字叫 Alula Dev，可以同时装，配对各算各的。

## 界面

Compose + Material 3。宽度到 600dp 分两栏。

- 一段回答按 Markdown 的块拆成很多项，列表只排屏幕上的；流式回答时只有最后一块在变。解析在后台线程。
- 正在写的时候停在底部；用户往上滚就不再跟着走，回到底部又跟上。
- 选字用一个 `SelectionContainer` 包住整个列表，选到屏幕外的内容也能完整复制。App 自己的文字（用时、状态、按钮）用 `DisableSelection` 排除。
- 实体键盘的回车发送，Shift + 回车换行；输入法还在选字时回车不会发出去。屏幕键盘的回车是换行。

## 通知和后台连接

等你处理、出错、答完时提醒，答完的可以关掉。规则在 `notify/`，和 iOS 共用 [`notices.json`](../crates/alula-remote/protocol/behavior/notices.json) 里的用例：

- 你正在电脑前用 Alula、会话静音、或者正看着那段会话时不提醒；人离开电脑后还没处理的才提醒。App 开着时，别的会话照样提醒。
- 在电脑、别的设备或 App 里处理完就撤回，断线重连不重复响。
- 点通知直达那段会话。通知上没有允许、拒绝和回复按钮。
- 系统设成锁屏上隐藏敏感内容时，锁屏上只有「Claude 在等你处理」这样一句。准备命令可能带密钥，内容从不写进通知。

切到后台后由前台服务（`ConnectionService`）保持连接，可以在设置里关掉；划掉 App 就停。5 分钟一次的心跳和较长的重连间隔用系统闹钟（`Timers`），设备睡着也会醒；有 Agent 在干活时不让处理器睡，停下就放开。设置里会说明通知被关、系统限制电池的影响，并带用户去改。

## 应用内更新

清单是 `mobile-latest` 这个 Release 里的 `mobile-update.json`。规则在 `update/`：每天最多查一次，下载和安装都要用户点。

1. 先用写在 App 里的公钥核对清单的 Ed25519 签名，版本号必须比装着的高。
2. 下载后核对大小、SHA-256、包名、版本号和签名证书，有一样不对就删掉，不安装。
3. 安装前再核对一次文件，存好草稿，然后交给系统；系统每次都会问用户。

公钥来自构建时的环境变量 `ALULA_UPDATE_PUBLIC_KEY`（base64）。没有它就不检查更新，平时的开发版都没有。在本机试更新时，用 `ALULA_UPDATE_URL` 换一个清单地址。

## 存在手机上的内容

都在 `noBackupFilesDir` 里，不进备份。每台电脑一把随机密钥（AES-256-GCM），密钥再用 Android Keystore 里取不出来的那把封住；解除配对先删密钥。日志不写密钥、配对码和对话内容。

要发的图片也这样加密，发到或删掉后马上删除。拍照时相机写的原图在缓存里，压缩完就删。

允许 `ws://` 明文连接：家里的地址没有人签发证书，而里面的内容已经用 Noise 加密，电脑的公钥在配对时就知道了。

## 用到的库

Release 包一共约 4 MB，四种架构都在里面。

| 库 | 用在哪 | 授权 |
| --- | --- | --- |
| Jetpack Compose、Material 3、Activity | 界面 | Apache 2.0 |
| OkHttp | WebSocket，系统没有自带的 | Apache 2.0 |
| CameraX、ZXing core（原文件 0.6 MB，只留下读二维码的部分） | 扫码。不用 ML Kit：它要带模型，或者依赖 Google 服务 | Apache 2.0 |
| kotlinx.serialization、kotlinx.coroutines | JSON、`StateFlow` | Apache 2.0 |
| Bouncy Castle | 见下面 | 类似 MIT |

`res/drawable` 里 `ic_` 开头的图标照 [Lucide](https://lucide.dev/license) 画（ISC）。

## 应用图标

和 iOS、桌面版是同一个图形：[`icon.svg`](../crates/winc-app/assets/icon.svg) 里的三片羽毛。它是 Alula 自己画的，这里按 MIT 授权。

`launcher_foreground.xml` 是前景，`launcher_background.xml` 是背景，`launcher_monochrome.xml` 给 Android 13 的主题图标用，颜色在 `res/color`。羽毛要留在中间直径 66dp 的圆里，桌面才不会切到。最低 Android 10，不需要各种密度的旧图标。改图形时，这里的前景、单色图和 [iOS 的](../mobile-ios/README.md#应用图标)一起改。

## 加密

只实现 `Noise_IK_25519_ChaChaPoly_SHA256` 的发起方。SHA-256 和 HMAC 用系统的；安卓从 13 起才自带 X25519，最低要支持 10，所以 X25519 和 ChaCha20-Poly1305 用 [Bouncy Castle](https://www.bouncycastle.org/) 的底层接口，不注册它的 Provider。用到密码学库的只有 `Primitives.kt`，还有核对更新清单的 `Release.kt`（Ed25519）。

选它之前比过（2026-12，R8 之后 `classes.dex` 比两样都不带库时多多少）：

| 做法 | 增加 | 授权 | 没选的原因 |
| --- | --- | --- | --- |
| **Bouncy Castle 1.87，两样都用它** | 33 KB | 类似 MIT | 选它：一直在更新，没有别的依赖 |
| Bouncy Castle 的 X25519，系统的 ChaCha20-Poly1305 | 13 KB | 类似 MIT | 系统的那个在安卓和电脑的 Java 上名字不同，电脑上的测试测不到手机上真正跑的代码 |
| Tink 1.24 的 X25519，系统的 ChaCha20-Poly1305 | 6 KB | Apache 2.0 | 同上；Tink 自己的 ChaCha20-Poly1305 不公开自定 nonce 的接口，Noise 用不了 |
| lazysodium、Conscrypt | 没有量 | MPL 2.0、Apache 2.0 | 带原生库，每种架构都要一份，安装包原文件就有 0.8 MB、5 MB |
| curve25519-java | 没有量 | GPL 3 | 授权不合适，2019 年后没有更新 |

## 编译和检查

需要 JDK 17 和 Android SDK 37。`JAVA_HOME`、`ANDROID_HOME` 指向它们，然后在这个目录里运行：

```powershell
.\gradlew.bat :protocol:test :sync:test :update:test :markdown:test :app:testDebugUnitTest :app:lintDebug
```

```powershell
.\gradlew.bat :app:assembleDebug
```

APK 在 `app/build/outputs/apk/debug`，用 `adb install -r` 装上。电脑内存紧时加上 `--max-workers=3`，编译和模拟器不要同时跑。

### 边改边看

```powershell
.\gradlew.bat -t :app:dev
```

让它一直开着。每次保存代码，它就编译、装上、重新打开，停在原来的页面和滚动位置，2026-12-25 在 MuMu 上每次约 8 秒；第一次要几十秒。按 Ctrl+C 结束。接着几台设备时，用环境变量 `ANDROID_SERIAL` 选一台。

App 每次都会重启，页面靠 `DevActivity` 存下来再还原，只有开发版有。从桌面图标打开的不会存，所以要用这个命令打开的那个窗口。编译出错时 App 不变，改好再保存就行。

### 和假电脑握手

`HandshakeTest` 用真的网络连 [`mobile-tools/fakeComputer`](../mobile-tools/README.md#假电脑)：配对、加密握手、收到第一份状态。没有给链接时它会跳过。先在 `mobile-tools/` 里运行 `pnpm fake`，再把打印出的链接交给测试（链接用一次就失效，重跑要重启假电脑）：

```powershell
$env:ALULA_FAKE_LINK = '<链接>'; .\gradlew.bat :app:testDebugUnitTest
```

在模拟器或手机上跑同一个测试：先 `adb reverse tcp:27866 tcp:27866`，再运行：

```powershell
.\gradlew.bat :app:connectedDebugAndroidTest "-Pandroid.testInstrumentationRunnerArguments.link=<链接>"
```

CI 见 [Mobile Android](../.github/workflows/mobile-android.yml)，握手测试也在里面。

## 发布

### 第一次：准备密钥

密钥库在自己的电脑上生成，密码不会显示出来。`-Backup` 选离线的地方，比如 U 盘。**密钥库丢了，已经装好的 App 就再也不能覆盖更新**，所以再多备份一份。在仓库根目录运行：

```powershell
.\mobile-tools\release\new-keystore.ps1 -Backup E:\alula-android-key
```

它会设好 `ALULA_ANDROID_KEYSTORE`、`ALULA_ANDROID_KEYSTORE_PASSWORD` 两个 Secret，和证书指纹 `ALULA_ANDROID_CERT_SHA256` 这个 Variable。需要 JDK 和登录过的 `gh`。

更新清单用电脑端的更新密钥签名，也就是 `WINC_UPDATE_PRIVATE_KEY` 这个 Secret。换掉它，已经装好的 App 就不再认新的清单。

### 每次

1. 提高 [`version.txt`](version.txt) 里的版本。只改这一处：versionCode 由它算出，`1.2.3` 是 `1002003`，所以后两段都要小于 1000。
2. 在 [`release-notes.json`](release-notes.json) 里给这个版本写中英文说明，App 里会显示。
3. 合入 `main` 后，在 `main` 上手动运行 Mobile release 并勾选 release；或推送 `mobile-v<版本>` 标签：

```powershell
gh workflow run mobile-release.yml -R bitdan/Alula --ref main -f release=true
```

不勾选 release 就只打包，APK 在那次运行的 Artifacts 里。

[流程](../.github/workflows/mobile-release.yml)核对包名、版本和签名证书，先传 APK，确认能下载后再换清单。中途失败可以重新运行；清单已经换了就要提高版本号再发。这些 Release 都不设为 latest，因为电脑端从 latest 检查更新。

正式包要设 `ALULA_UPDATE_PUBLIC_KEY`、`ALULA_KEYSTORE_FILE`、`ALULA_KEYSTORE_PASSWORD`；只设公钥不设密钥库时构建报错。都不设时，`assembleRelease` 打出没有签名的包。

## 约定改了的时候

约定里每条示例消息都要在测试里写明应该得到什么，多一条、少一条都会失败。先改 `crates/alula-remote/protocol/`，再同时改这里和 `mobile-ios/`。改连接、重发这些规则时，先改旁边的 `behavior/`。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile-ios/` 和 `mobile-tools/` 也是 MIT，可以参照。
