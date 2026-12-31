# Alula iOS

[Alula](../README.md) 的 iOS、iPadOS 原生 App，Swift + SwiftUI。它和安卓的 [`mobile-android/`](../mobile-android/README.md) 同步写，结构和命名一一对应；两端只共用[通信约定和示例](../crates/alula-remote/protocol/README.md)，不共用代码。

**尚未发布，真机未验证。** 检查清单见[真机上要试的](#真机上要试的)。

共用功能和权限见[在手机上继续](../README.zh-CN.md#在手机上继续)。收到的文件保存在「文件」App 的「Alula」。长按消息可复制、引用或选择文字。离开 App 后连接会中断，后台没有推送。更新走 TestFlight。

任务提醒与[安卓](../mobile-android/README.md#通知和后台连接)共用规则。「设置 → 通知 → 通知诊断」可查看每台电脑的连接和提醒状态。重新连接后会检查未读结果，使用电脑期间已答完的不会补提醒。

## 结构

| 位置 | 内容 | 对应安卓的 |
| --- | --- | --- |
| `Logic/` | Swift 包，放不依赖界面和系统的模块。不能引用 UIKit、SwiftUI，要能在 Linux 上编译和测试 | |
| `Logic/Sources/AlulaProtocol` | 消息类型和解析、请求、分段、配对链接、Noise 加密 | `protocol/` |
| `Logic/Sources/AlulaConnection` | 选地址、配对、握手、心跳、重连；`Link` 让一台电脑一直连着 | `connection/` |
| `Logic/Sources/AlulaSync` | 会话和对话的副本、草稿、待发消息和图片、卡片和选项、多台电脑、列表的顺序 | `sync/` |
| `Logic/Sources/AlulaNotify` | 什么时候提醒、什么时候撤回 | `notify/` |
| `Logic/Sources/AlulaMarkdown` | Markdown 解析和流式更新 | `markdown/` |
| `Logic/Tests/AlulaTestSupport` | 几个模块的测试共用的：电脑那一边的握手、读行为用例 | `protocol/src/testFixtures` |
| `App/` | 应用本身，最低 iOS 17。`Platform/` 接系统（网络、钥匙串、加密存储、图片、通知），`UI/` 是界面 | `app/` |
| `UITests/` | 在模拟器里和假电脑走一遍：配对、打开会话、发消息、断线重连 | |
| `project.yml` | 工程的描述，由 [XcodeGen](https://github.com/yonaskolb/XcodeGen) 生成 `Alula.xcodeproj`，生成的不进 Git | `app/build.gradle.kts` |
| `tools/screenshots.sh` | 在模拟器里启动并截图，CI 用 | |
| `tools/icon/` | 应用图标的源文件和出图脚本 | `app/src/main/res/drawable/launcher_*.xml` |

模块名前面加了 `Alula`：Objective-C 里已经有一个叫 `Protocol` 的类，同名以后没法写 `Protocol.Entry` 这样的全名。以后的模块也这样起名。

`AlulaProtocol` 里的文件和安卓的一一对应，只有两处名字不同：`JSONValue.swift` 对应 `Json.kt`，因为 Swift 没有现成的 JSON 树，要自己定义；`ProtocolError.swift` 对应 `ProtocolException.kt`。

逻辑只在一个线程上跑：不加锁，也没有 `async` 函数，进来一件事就处理完一件。这里用 `LogicActor` 让编译器检查，安卓由 `app` 保证。给界面看的是主线程上的副本 `ObservedComputer` 和 `ObservedPairing`（`@Observable`），对应安卓的 `StateFlow`。网络、存储、时钟都由外面传进去（`ConnectionTools`、`Storage`）。

两端的逻辑靠[行为用例](../crates/alula-remote/protocol/behavior/README.md)保持一致：断线、重连、重发这些规则写成一步一步的经过，两端的测试读同一份。

## 存在手机上的内容

密钥在钥匙串里（`AfterFirstUnlockThisDeviceOnly`，不进备份，也不会到别的设备上），会话、草稿和待发消息用它们加密后写成文件。解除配对先删密钥。钥匙串在卸载 App 后还在，所以重装后第一次启动会清掉旧的。日志不写密钥、配对码和对话内容。

要发的图片也这样加密，发到或删掉后马上删除。

允许 `ws://` 明文连接：家里的地址没有人签发证书，而里面的内容已经用 Noise 加密，电脑的公钥在配对时就知道了。地址没法事先列出来，所以用的是 `NSAllowsArbitraryLoads`；上架时要向苹果说明这个理由。

App 没有用第三方库。

## 应用图标

和安卓、桌面版是同一个图形：[`icon.svg`](../crates/winc-app/assets/icon.svg) 里的三片羽毛。它是 Alula 自己画的，这里按 MIT 授权。

`App/Assets.xcassets` 里有默认、深色、着色三张 1024 的图，由 `tools/icon/` 里的 SVG 生成。圆角由系统切，不要画进去；默认的不能带透明通道，深色的背景透明，由系统垫底色。改图形时先改 SVG，再运行下面的命令，并同时改[安卓的](../mobile-android/README.md#应用图标)：

```sh
tools/icon/render.sh "<Chrome 的路径>"
```

## 真机上要试的

- **已知问题**：回答很长、键盘开着时，列表没有停在最底部（2026-12-24 在模拟器里看到，还没确认修好）。
- 对话：流式回答时停在底部，往上滚以后不动，加载更早的内容时位置不变；靠的是 `scrollPosition(id:anchor:)`，各版本系统可能不同。
- 输入：中文输入法选字时按回车不发送（`MessageField`，要接实体键盘）；键盘出来和收起时，输入框和各页的按钮不被挡住。
- 连接：允许访问本地网络之后能自己连上；关闭前没发出去的内容会不会丢；半小时没有消息时会不会断开。
- 相机和图片：扫深色背景上的二维码；竖拍、横拍的方向，HEIC 和实况照片，一次选 6 张大图时的内存。
- 弹窗：从会话选项换成新对话、从 PR 列表打开开 PR 的页面时，前后两个弹窗接得上。
- 会话没了以后（拒绝准备命令、停止、移除工作树）回到列表；iPad 上右边变成「选一段会话」。
- 手势：长按菜单和链接、进度条的左右滑动、列表里 PR 的图标、Issue 卡片上的「×」，会不会误触别的。
- 很长的内容：卡片里的改动展开后还能点到按钮；很长的文件和 Issue 滑得动；带行号的链接停在那一行。
- 看得清：标题栏放两个按钮时的标题，选项变淡时说明原因的字，不能回退的原因。
- 通知：第一次询问权限；App 开着时的横幅；没启动时点通知中心里剩下的那条。
- 聊天列表和总览：项目页从左边缘右滑能不能返回，会不会和系统的手势抢；底栏和搜索框的位置；在总览里打字回答时键盘挡不挡；从新聊天的弹窗接着打开下一个弹窗；设置里换颜色和字号后已打开的弹窗跟不跟着变；「查看」能不能打开「文件」App。
- iPad 两栏和台前调度，VoiceOver，最大字号，深色和着色的应用图标。

## 加密

只实现 `Noise_IK_25519_ChaChaPoly_SHA256` 的发起方。X25519、ChaCha20-Poly1305、SHA-256 和 HMAC 都用系统的 CryptoKit；Linux 上没有它，测试时换成苹果的 [swift-crypto](https://github.com/apple/swift-crypto)（Apache 2.0），接口相同，不会进 App。用到密码学库的只有 `Primitives.swift`。

## 编译和检查

逻辑包在 Mac 和 Linux 上都能测，不需要 Xcode：

```sh
swift test --package-path Logic
```

整个工程要 Mac、Xcode 和 XcodeGen：

```sh
xcodegen generate
open Alula.xcodeproj
```

界面测试 `testPairsAndChats` 在模拟器里连假电脑。先在 `mobile-tools/` 里运行 `pnpm fake`，再把打印出的链接交给测试。链接用一次就失效：重跑要重启假电脑，并先卸载模拟器里的 App。没有给链接时它会跳过。

```sh
TEST_RUNNER_ALULA_FAKE_LINK='<链接>' xcodebuild test -project Alula.xcodeproj -scheme Alula -destination 'id=<模拟器 id>'
```

没有 Mac 时看 CI 的 [Mobile iOS](../.github/workflows/mobile-ios.yml)：它在 Linux 上测逻辑包，在 macOS 上再测一遍，然后编译工程、在模拟器里启动。截图在 Artifacts 的 `mobile-ios-screenshots` 里。

## 许可证

这个目录里的代码用 [MIT](LICENSE)，仓库的其他部分用 [GPL](../LICENSE)。不要把其他部分的代码复制进来；`mobile-android/` 和 `mobile-tools/` 也是 MIT，可以参照。
