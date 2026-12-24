# Alula Android

[Alula](../README.md) 的安卓原生 App，Kotlin + Jetpack Compose。它和 iOS 的 [`mobile-ios/`](../mobile-ios/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

**现状：能连、能聊、能干活，还不能替换旧的。** 功能都写了，还没在真机上试，见[功能对照](#功能对照)。平时用的还是 [`mobile/`](../mobile/README.md)，等原生版够用再替换它。

## 功能对照

以现在的 [`mobile/`](../mobile/README.md) 为准。已调试：在模拟器里和假电脑走过；已写：只编译和测过逻辑，还没在屏幕上试；真机都还没确认。

| 功能 | 状态 | 说明 |
| --- | --- | --- |
| 配对 | 已调试 | 扫码（还没用真相机试）、粘贴链接、确认地址 |
| 连接 | 已调试 | 多个地址同时试、多台电脑、断线重连 |
| 会话列表 | 已调试 | 按项目分组、搜索、等你处理的在前 |
| 对话 | 已调试 | 流式回答、工具、差异、长输出点开再取 |
| 输入和发消息 | 已调试 | 草稿、排队、马上追加、停止、不丢不重 |
| 卡片 | 已调试 | 审批、计划、多题提问。命令完整显示、自动换行，不折叠；答过的变淡，别处答了就消失。新工作树的准备命令也在这里同意，拒绝后会话撤掉，回到列表 |
| 选项 | 已调试 | 模型、思考强度、权限模式、静音。切到全自动要用指纹、面容或锁屏密码确认，没有锁屏就不能切；只对那段会话生效，标题和输入框上写着「全自动」。模拟器没有锁屏，确认这一步还没试过 |
| 新建和换 Agent | 已调试 | 项目、文件夹、新工作树、Agent、模型、权限；换 Agent 时带上历史 |
| 图片 | 已调试 | 选图、拍照，每张重新画一遍再压缩，不带位置、时间和相机信息；断线后接着传。还没试过拍照 |
| 选字 | 已调试 | 长按后可以跨段、跨消息拖动选择，菜单里有复制和引用 |
| 通知 | 已调试 | 见[通知和后台连接](#通知和后台连接)。锁屏后长时间连接、耗电和 vivo 的限制要在真机上试 |
| 更新 | 已调试 | 见[应用内更新](#应用内更新)。用本机的假清单试过；正式的清单还在发旧 App |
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
| `app/` | 应用本身，最低 Android 10。`platform/` 接系统（网络、加密存储、线程、图片、指纹和锁屏密码、后台服务和通知、安装更新），`ui/` 是界面 | `App/` |
| `app/src/sharedTest` | 和假电脑握手的测试代码，电脑上和设备上的测试都用它 | |
| `gradle/libs.versions.toml` | 所有依赖的版本 | |

除了 `app` 都是纯 Kotlin 模块，不能引用 `android.*`，不开模拟器就能测。网络、存储、时钟都由外面传进去（`ConnectionTools`、`Storage`）。

逻辑只在一个线程上跑：不加锁，也没有挂起函数，进来一件事就处理完一件。`app` 负责把界面的操作和网络的回调都送到这个线程；状态用 `StateFlow` 给界面看。这样写，同样的经过在测试里总是得到同样的结果。

两端的逻辑靠[行为用例](../crates/alula-remote/protocol/behavior/README.md)保持一致：断线、重连、重发这些规则写成一步一步的经过，两端的测试读同一份。

包名是 `io.github.bitdan.alula.dev2`，能和正式版、现在的开发版同时装。换成正式包名是替换旧 App 那一步的事。

## 界面

Compose + Material 3，颜色和布局照现在的 App。宽度到 600dp 分两栏。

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

沿用旧 App 的更新清单（`mobile-latest` 里的 `mobile-update.json`）和签名。规则在 `update/`：每天最多查一次，下载和安装都要用户点。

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

`res/drawable` 里的图标照 [Lucide](https://lucide.dev/license) 画（ISC）。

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

### 和假电脑握手

`HandshakeTest` 用真的网络连 [`mobile/tools/fakeComputer`](../mobile/README.md#没有桌面端时假电脑端)：配对、加密握手、收到第一份状态。没有给链接时它会跳过。先在 `mobile/` 里运行 `pnpm fake`，再把打印出的链接交给测试（链接用一次就失效，重跑要重启假电脑）：

```powershell
$env:ALULA_FAKE_LINK = '<链接>'; .\gradlew.bat :app:testDebugUnitTest
```

在模拟器或手机上跑同一个测试：先 `adb reverse tcp:27866 tcp:27866`，再运行：

```powershell
.\gradlew.bat :app:connectedDebugAndroidTest "-Pandroid.testInstrumentationRunnerArguments.link=<链接>"
```

CI 见 [Mobile Android](../.github/workflows/mobile-android.yml)，握手测试也在里面。

## 约定改了的时候

约定里每条示例消息都要在测试里写明应该得到什么，多一条、少一条都会失败。先改 `crates/alula-remote/protocol/`，再同时改这里和 `mobile-ios/`。改连接、重发这些规则时，先改旁边的 `behavior/`。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile/` 和 `mobile-ios/` 也是 MIT，可以参照。
